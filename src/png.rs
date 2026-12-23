//! A streaming PNG encoder for flat, mostly empty pictures.
//!
//! A picture is made of bands, which know nothing of each other and so can be encoded at the
//! same time. `join` makes one ordinary PNG file of them.
//!
//! Rows arrive one at a time. Each names its filter, and the caller says which parts are the
//! same as in the row above, so most of the picture is neither read nor compared: it becomes a
//! run of zeros directly. For the rest, the matcher tries a run, the row above, and the row
//! above moved by one pixel (which is where a 45 degree gradient repeats) before its hash table.

const WINDOW: usize = 32768;
const BATCH: usize = 32768;
const MAX_TOKENS: usize = 16384;
const HASH_BITS: u32 = 13;
const MATCH: u32 = 0x8000_0000;
const HIGH: u64 = 0x8080_8080_8080_8080;

fn load64(b: &[u8], i: usize) -> u64 {
    let s = &b[i..i + 8];
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

fn load32(b: &[u8], i: usize) -> u32 {
    let s = &b[i..i + 4];
    u32::from_le_bytes([s[0], s[1], s[2], s[3]])
}

/// How many bytes agree at `a` and `b`, up to `max`. `a < b`, and `b + max` is in bounds.
fn agree(buf: &[u8], a: usize, b: usize, max: usize) -> usize {
    let mut n = 0;
    while n + 8 <= max {
        let x = load64(buf, a + n) ^ load64(buf, b + n);
        if x != 0 {
            return n + (x.trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    while n < max && buf[a + n] == buf[b + n] {
        n += 1;
    }
    n
}

/// `out[i] = x[i] - y[i]`, eight bytes at a time.
fn difference(x: &[u8], y: &[u8], out: &mut [u8]) {
    let n = x.len();
    let mut i = 0;
    while i + 8 <= n {
        let a = load64(x, i);
        let b = load64(y, i);
        if a != b {
            let d = ((a | HIGH) - (b & !HIGH)) ^ ((a ^ !b) & HIGH);
            out[i..i + 8].copy_from_slice(&d.to_le_bytes());
        }
        i += 8;
    }
    while i < n {
        out[i] = x[i].wrapping_sub(y[i]);
        i += 1;
    }
}

/// The sum of eight bytes, and their sum with weights from 8 down to 1.
fn sums(x: u64) -> (u64, u64) {
    // Bytes 0, 2, 4, 6 and 1, 3, 5, 7 in lanes of 16 bits. The top lane of each product is
    // a sum of the bytes, plain or weighted.
    let even = x & 0x00ff_00ff_00ff_00ff;
    let odd = x >> 8 & 0x00ff_00ff_00ff_00ff;
    let plain = (even + odd).wrapping_mul(0x0001_0001_0001_0001) >> 48;
    let weighted = (even.wrapping_mul(0x0008_0006_0004_0002) >> 48) + (odd.wrapping_mul(0x0007_0005_0003_0001) >> 48);
    (plain, weighted)
}

fn log2(v: u32) -> u32 {
    31 - v.leading_zeros()
}

/// Symbol, number of extra bits, and their value.
fn length_code(len: u32) -> (usize, u32, u32) {
    if len == 258 {
        return (285, 0, 0);
    }
    let l = len - 3;
    if l < 8 {
        return ((257 + l) as usize, 0, 0);
    }
    let n = log2(l);
    let extra = n - 2;
    ((257 + 4 * (n - 1) + ((l >> extra) & 3)) as usize, extra, l & ((1 << extra) - 1))
}

fn distance_code(d: u32) -> (usize, u32, u32) {
    if d < 4 {
        return (d as usize, 0, 0);
    }
    let n = log2(d);
    let extra = n - 1;
    ((2 * n + ((d >> extra) & 1)) as usize, extra, d & ((1 << extra) - 1))
}

struct Bits {
    out: Vec<u8>,
    /// Whole bytes written. `out` is longer, so that eight bytes can always be stored.
    at: usize,
    acc: u64,
    count: u32,
}

impl Bits {
    /// Adds up to 56 bits.
    fn put(&mut self, value: u64, n: u32) {
        self.acc |= value << self.count;
        self.count += n;
        let at = self.at;
        if at + 8 > self.out.len() {
            self.out.resize(2 * self.out.len(), 0);
        }
        self.out[at..at + 8].copy_from_slice(&self.acc.to_le_bytes());
        self.at = at + (self.count >> 3) as usize;
        self.acc >>= self.count & 56;
        self.count &= 7;
    }

    /// Ends the last byte.
    fn finish(&mut self) {
        if self.count > 0 {
            self.at += 1;
        }
        self.out.truncate(self.at);
        self.acc = 0;
        self.count = 0;
    }
}

/// Code lengths of at most `limit` for the symbols with a frequency.
fn code_lengths(freq: &[u32], limit: usize) -> Vec<u8> {
    let mut lengths = vec![0u8; freq.len()];
    let mut leaves: Vec<u64> = Vec::new();
    for i in 0..freq.len() {
        if freq[i] > 0 {
            leaves.push((freq[i] as u64) << 16 | i as u64);
        }
    }
    let n = leaves.len();
    if n == 0 {
        return lengths;
    }
    if n == 1 {
        lengths[(leaves[0] & 0xffff) as usize] = 1;
        return lengths;
    }
    leaves.sort();
    // Two queues: the sorted leaves, and the inner nodes in the order they are made.
    let total = 2 * n - 1;
    let mut weight = vec![0u64; total];
    let mut parent = vec![0usize; total];
    for i in 0..n {
        weight[i] = leaves[i] >> 16;
    }
    let mut leaf = 0;
    let mut inner = n;
    for next in n..total {
        let mut sum = 0;
        for _ in 0..2 {
            let take_leaf = leaf < n && (inner >= next || weight[leaf] <= weight[inner]);
            let pick = if take_leaf { leaf } else { inner };
            if take_leaf {
                leaf += 1;
            } else {
                inner += 1;
            }
            sum += weight[pick];
            parent[pick] = next;
        }
        weight[next] = sum;
    }
    let mut depth = vec![0usize; total];
    let mut counts = vec![0u32; limit + 1];
    let mut i = total - 1;
    while i > 0 {
        i -= 1;
        depth[i] = depth[parent[i]] + 1;
        if i < n {
            let d = if depth[i] > limit { limit } else { depth[i] };
            counts[d] += 1;
        }
    }
    // Shorten codes that were too long until the code is exactly full.
    let mut kraft: u32 = 0;
    for l in 1..limit + 1 {
        kraft += counts[l] << (limit - l);
    }
    while kraft > 1 << limit {
        counts[limit] -= 1;
        let mut l = limit - 1;
        while counts[l] == 0 {
            l -= 1;
        }
        counts[l] -= 1;
        counts[l + 1] += 2;
        kraft -= 1;
    }
    // The rarest symbols get the longest codes.
    let mut l = limit;
    for i in 0..n {
        while counts[l] == 0 {
            l -= 1;
        }
        counts[l] -= 1;
        lengths[(leaves[i] & 0xffff) as usize] = l as u8;
    }
    lengths
}

/// Canonical codes, with their bits reversed for deflate.
fn codes(lengths: &[u8]) -> Vec<u32> {
    let mut counts = [0u32; 16];
    for i in 0..lengths.len() {
        counts[lengths[i] as usize] += 1;
    }
    counts[0] = 0;
    let mut next = [0u32; 16];
    let mut code = 0;
    for l in 1..16 {
        code = (code + counts[l - 1]) << 1;
        next[l] = code;
    }
    let mut result = vec![0u32; lengths.len()];
    for i in 0..lengths.len() {
        let l = lengths[i] as usize;
        if l > 0 {
            result[i] = next[l].reverse_bits() >> (32 - l as u32);
            next[l] += 1;
        }
    }
    result
}

const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Encodes one band.
pub struct Encoder {
    bits: Bits,
    buf: Vec<u8>,
    above: Vec<u8>,
    table: Vec<u32>,
    tokens: Vec<u32>,
    lit_freq: Vec<u32>,
    /// By length of match.
    len_freq: Vec<u32>,
    dist_freq: Vec<u32>,
    stride: usize,
    adler_a: u64,
    adler_b: u64,
    /// Bytes before compression.
    length: u64,
    /// Whether to look at the row above.
    slanted: bool,
}

/// A band's part of the compressed stream, and the checksum and number of the bytes in it.
pub struct Band {
    data: Vec<u8>,
    adler_a: u64,
    adler_b: u64,
    length: u64,
}

fn chunk(out: &mut Vec<u8>, table: &[u32], kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let from = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(table, &out[from..out.len()]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc_tables() -> Vec<u32> {
    let mut t = vec![0u32; 2048];
    for i in 0..256 {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        t[i] = c;
    }
    for i in 256..2048 {
        let c = t[i - 256];
        t[i] = t[(c & 255) as usize] ^ (c >> 8);
    }
    t
}

fn crc32(t: &[u32], data: &[u8]) -> u32 {
    let mut c: u32 = 0xffff_ffff;
    let mut i = 0;
    while i + 8 <= data.len() {
        let x = load64(data, i) ^ c as u64;
        c = t[1792 + (x & 255) as usize]
            ^ t[1536 + (x >> 8 & 255) as usize]
            ^ t[1280 + (x >> 16 & 255) as usize]
            ^ t[1024 + (x >> 24 & 255) as usize]
            ^ t[768 + (x >> 32 & 255) as usize]
            ^ t[512 + (x >> 40 & 255) as usize]
            ^ t[256 + (x >> 48 & 255) as usize]
            ^ t[(x >> 56) as usize];
        i += 8;
    }
    while i < data.len() {
        c = t[((c ^ data[i] as u32) & 255) as usize] ^ (c >> 8);
        i += 1;
    }
    !c
}

impl Encoder {
    pub fn new(width: usize) -> Encoder {
        Encoder {
            bits: Bits { out: vec![0u8; 1 << 15], at: 0, acc: 0, count: 0 },
            buf: Vec::with_capacity(WINDOW + BATCH + 3 * width + 1),
            above: vec![0u8; 3 * width],
            table: vec![0u32; 1 << HASH_BITS],
            tokens: Vec::with_capacity(MAX_TOKENS + 8),
            lit_freq: vec![0u32; 286],
            len_freq: vec![0u32; 259],
            dist_freq: vec![0u32; 30],
            stride: 3 * width + 1,
            adler_a: 1,
            adler_b: 0,
            length: 0,
            slanted: true,
        }
    }

    /// Adds a row that differs from the one above everywhere, with the Sub filter.
    pub fn row(&mut self, px: &[u8]) {
        self.begin(1);
        let at = self.buf.len();
        self.buf.extend_from_slice(&px[0..3]);
        self.buf.resize(at + px.len(), 0);
        difference(&px[3..px.len()], &px[0..px.len() - 3], &mut self.buf[at + 3..at + px.len()]);
        self.above.copy_from_slice(px);
        self.sum(at);
        self.tokenize(at - 1);
    }

    /// Adds a row that is the same as the one above but in `parts`, which are ranges of
    /// bytes, in order. It gets the Up filter.
    pub fn row_like_above(&mut self, px: &[u8], parts: &[(usize, usize)]) {
        self.begin(2);
        let mut from = self.buf.len() - 1;
        let mut done = 0;
        for k in 0..parts.len() {
            let (a, b) = parts[k];
            if a >= b {
                continue;
            }
            if a > done {
                self.tokenize(from);
                self.zeros(a - done);
                from = self.buf.len();
            }
            self.change(&px[a..b], a);
            done = b;
        }
        self.tokenize(from);
        if done < px.len() {
            self.zeros(px.len() - done);
        }
    }

    /// Adds the difference to the row above, whose bytes start at `from` there, and updates that
    /// row and the checksum. Where nothing changed there is nothing to do.
    fn change(&mut self, px: &[u8], from: usize) {
        let n = px.len();
        let at = self.buf.len();
        self.buf.resize(at + n, 0);
        let out = &mut self.buf[at..at + n];
        let above = &mut self.above[from..from + n];
        let mut a = self.adler_a;
        let mut b = self.adler_b;
        let mut i = 0;
        while i + 8 <= n {
            let x = load64(px, i);
            let y = load64(above, i);
            b += 8 * a;
            if x != y {
                let d = ((x | HIGH) - (y & !HIGH)) ^ ((x ^ !y) & HIGH);
                out[i..i + 8].copy_from_slice(&d.to_le_bytes());
                above[i..i + 8].copy_from_slice(&x.to_le_bytes());
                let (plain, weighted) = sums(d);
                a += plain;
                b += weighted;
            }
            i += 8;
        }
        while i < n {
            let d = px[i].wrapping_sub(above[i]);
            out[i] = d;
            above[i] = px[i];
            a += d as u64;
            b += a;
            i += 1;
        }
        self.adler_a = a % 65521;
        self.adler_b = b % 65521;
    }

    fn begin(&mut self, filter: u8) {
        // Keep one window of history at the front of the buffer.
        let end = self.buf.len();
        if end >= WINDOW + BATCH {
            let cut = end - WINDOW;
            self.buf.copy_within(cut..end, 0);
            self.buf.truncate(WINDOW);
            for k in 0..self.table.len() {
                let v = self.table[k] as usize;
                self.table[k] = if v > cut { (v - cut) as u32 } else { 0 };
            }
        }
        self.buf.push(filter);
        self.length += self.stride as u64;
        self.slanted = filter == 1;
        self.adler_a = (self.adler_a + filter as u64) % 65521;
        self.adler_b = (self.adler_b + self.adler_a) % 65521;
    }

    /// Adds what follows `at` in the buffer to the checksum.
    fn sum(&mut self, at: usize) {
        let bytes = &self.buf[at..self.buf.len()];
        let n = bytes.len();
        let mut a = self.adler_a;
        let mut b = self.adler_b;
        let mut i = 0;
        while i + 8 <= n {
            let x = load64(bytes, i);
            b += 8 * a;
            if x != 0 {
                let (plain, weighted) = sums(x);
                a += plain;
                b += weighted;
            }
            i += 8;
        }
        while i < n {
            a += bytes[i] as u64;
            b += a;
            i += 1;
        }
        self.adler_a = a % 65521;
        self.adler_b = b % 65521;
    }

    /// Adds `n` zeros, without looking at any.
    fn zeros(&mut self, n: usize) {
        let at = self.buf.len();
        self.buf.resize(at + n, 0);
        self.adler_b = (self.adler_b + n as u64 * self.adler_a) % 65521;
        let mut left = n;
        if self.buf[at - 1] != 0 {
            self.literal(0);
            left -= 1;
        }
        while left >= 3 {
            let take = if left > 258 { 258 } else { left };
            self.pair(take, 1);
            left -= take;
        }
        for _ in 0..left {
            self.literal(0);
        }
    }

    fn literal(&mut self, byte: u8) {
        self.tokens.push(byte as u32);
        self.lit_freq[byte as usize] += 1;
        if self.tokens.len() >= MAX_TOKENS {
            self.block(false);
        }
    }

    fn pair(&mut self, len: usize, dist: usize) {
        self.tokens.push(MATCH | (len as u32) << 15 | (dist as u32 - 1));
        self.len_freq[len] += 1;
        self.dist_freq[distance_code(dist as u32 - 1).0] += 1;
        if self.tokens.len() >= MAX_TOKENS {
            self.block(false);
        }
    }

    /// Turns what follows `from` in the buffer into tokens.
    fn tokenize(&mut self, from: usize) {
        // Taken out while in use, so that the loop works on plain local slices.
        let whole = std::mem::take(&mut self.buf);
        let mut table = std::mem::take(&mut self.table);
        let stride = self.stride;
        let slanted = self.slanted && whole.len() > stride && stride <= WINDOW;
        let buf = &whole[0..whole.len()];
        let end = buf.len();
        let mut i = from;
        while i < end {
            let max = if end - i < 258 { end - i } else { 258 };
            let mut best = 0;
            let mut dist = 0;
            if max >= 4 {
                // Four equal bytes are the least that pays, so test those before counting.
                let here = load32(buf, i);
                if i >= 1 && load32(buf, i - 1) == here {
                    best = agree(buf, i - 1, i, max);
                    dist = 1;
                }
                if slanted && best < 32 && i >= stride {
                    if load32(buf, i - stride) == here {
                        let above = agree(buf, i - stride, i, max);
                        if above > best {
                            best = above;
                            dist = stride;
                        }
                    }
                    if best < 32 && load32(buf, i + 3 - stride) == here {
                        let shifted = agree(buf, i + 3 - stride, i, max);
                        if shifted > best {
                            best = shifted;
                            dist = stride - 3;
                        }
                    }
                }
                if best < 16 {
                    let h = (here.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize;
                    let seen = table[h] as usize;
                    table[h] = i as u32 + 1;
                    if seen > 0 && i + 1 - seen <= WINDOW && load32(buf, seen - 1) == here {
                        let found = agree(buf, seen - 1, i, max);
                        if found > best {
                            best = found;
                            dist = i + 1 - seen;
                        }
                    }
                }
            }
            if best >= 4 {
                self.pair(best, dist);
                i += best;
            } else {
                self.literal(buf[i]);
                i += 1;
            }
        }
        self.buf = whole;
        self.table = table;
    }

    fn block(&mut self, last: bool) {
        self.lit_freq[256] = 1;
        for len in 3..259 {
            self.lit_freq[length_code(len as u32).0] += self.len_freq[len];
            self.len_freq[len] = 0;
        }
        let lit = code_lengths(&self.lit_freq, 15);
        let mut dist = code_lengths(&self.dist_freq, 15);
        let mut lits = 286;
        while lits > 257 && lit[lits - 1] == 0 {
            lits -= 1;
        }
        let mut dists = 30;
        while dists > 1 && dist[dists - 1] == 0 {
            dists -= 1;
        }
        if dists == 1 && dist[0] == 0 {
            dist[0] = 1;
        }
        // The two tables of lengths, run-length coded as one.
        let mut all: Vec<u8> = Vec::with_capacity(316);
        all.extend_from_slice(&lit[0..lits]);
        all.extend_from_slice(&dist[0..dists]);
        let mut packed: Vec<(usize, u32, u32)> = Vec::new();
        let mut cl_freq = [0u32; 19];
        let mut i = 0;
        while i < all.len() {
            let v = all[i];
            let mut run = 1;
            while i + run < all.len() && all[i + run] == v {
                run += 1;
            }
            i += run;
            if v == 0 {
                while run >= 3 {
                    let take = if run > 138 { 138 } else { run };
                    packed.push(if take > 10 { (18, take as u32 - 11, 7) } else { (17, take as u32 - 3, 3) });
                    run -= take;
                }
            } else {
                packed.push((v as usize, 0, 0));
                run -= 1;
                while run >= 3 {
                    let take = if run > 6 { 6 } else { run };
                    packed.push((16, take as u32 - 3, 2));
                    run -= take;
                }
            }
            for _ in 0..run {
                packed.push((v as usize, 0, 0));
            }
        }
        for k in 0..packed.len() {
            cl_freq[packed[k].0] += 1;
        }
        let cl = code_lengths(&cl_freq, 7);
        let cl_codes = codes(&cl);
        let mut cls = 19;
        while cls > 4 && cl[ORDER[cls - 1]] == 0 {
            cls -= 1;
        }
        self.bits.put(if last { 1 } else { 0 }, 1);
        self.bits.put(2, 2);
        self.bits.put(lits as u64 - 257, 5);
        self.bits.put(dists as u64 - 1, 5);
        self.bits.put(cls as u64 - 4, 4);
        for k in 0..cls {
            self.bits.put(cl[ORDER[k]] as u64, 3);
        }
        for k in 0..packed.len() {
            let (symbol, value, n) = packed[k];
            self.bits.put(cl_codes[symbol] as u64, cl[symbol] as u32);
            if n > 0 {
                self.bits.put(value as u64, n);
            }
        }
        let lit_codes = codes(&lit);
        let dist_codes = codes(&dist);
        // Every length's code and extra bits as one value, and its number of bits.
        let mut lens = [(0u64, 0u32); 259];
        for len in 3..259 {
            let (s, n, v) = length_code(len as u32);
            lens[len] = ((lit_codes[s] | v << lit[s] as u32) as u64, lit[s] as u32 + n);
        }
        for k in 0..self.tokens.len() {
            let t = self.tokens[k];
            if t & MATCH == 0 {
                let s = (t & 255) as usize;
                self.bits.put(lit_codes[s] as u64, lit[s] as u32);
            } else {
                let (len, bits) = lens[(t >> 15 & 0x1ff) as usize];
                let (s, n, v) = distance_code(t & 0x7fff);
                let far = (dist_codes[s] | v << dist[s] as u32) as u64;
                self.bits.put(len | far << bits, bits + dist[s] as u32 + n);
            }
        }
        self.bits.put(lit_codes[256] as u64, lit[256] as u32);
        self.tokens.clear();
        for k in 0..self.lit_freq.len() {
            self.lit_freq[k] = 0;
        }
        for k in 0..self.dist_freq.len() {
            self.dist_freq[k] = 0;
        }
    }

    pub fn finish(mut self, last: bool) -> Band {
        self.block(last);
        if !last {
            // An empty stored block, so that the next band starts at a whole byte.
            self.bits.put(0, 3);
        }
        self.bits.finish();
        if !last {
            self.bits.out.extend_from_slice(&[0, 0, 0xff, 0xff]);
        }
        Band { data: self.bits.out, adler_a: self.adler_a, adler_b: self.adler_b, length: self.length }
    }
}

/// The file for a picture whose bands are these, from top to bottom.
pub fn join(width: usize, height: usize, bands: &[Band]) -> Vec<u8> {
    let table = crc_tables();
    let mut size = 128;
    for k in 0..bands.len() {
        size += bands[k].data.len();
    }
    let mut out: Vec<u8> = Vec::with_capacity(size);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut head: Vec<u8> = Vec::new();
    head.extend_from_slice(&(width as u32).to_be_bytes());
    head.extend_from_slice(&(height as u32).to_be_bytes());
    head.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, &table, b"IHDR", &head);
    // 144 dpi: the picture is drawn at 2x.
    chunk(&mut out, &table, b"pHYs", &[0, 0, 22, 38, 0, 0, 22, 38, 1]);
    let at = out.len();
    out.extend_from_slice(&[0, 0, 0, 0, 73, 68, 65, 84, 0x78, 0x01]);
    let mut a: u64 = 1;
    let mut b: u64 = 0;
    for k in 0..bands.len() {
        let band = &bands[k];
        out.extend_from_slice(&band.data);
        // Each band's sum started from 1. Had it started from `a`, each byte would add `a - 1`.
        b = (b + band.adler_b + band.length % 65521 * ((a + 65520) % 65521)) % 65521;
        a = (a + band.adler_a + 65520) % 65521;
    }
    out.extend_from_slice(&((b << 16 | a) as u32).to_be_bytes());
    let len = (out.len() - at - 8) as u32;
    out[at..at + 4].copy_from_slice(&len.to_be_bytes());
    let crc = crc32(&table, &out[at + 4..out.len()]);
    out.extend_from_slice(&crc.to_be_bytes());
    chunk(&mut out, &table, b"IEND", &[]);
    out
}
