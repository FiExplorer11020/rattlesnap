//! A streaming PNG encoder for flat, mostly empty pictures.
//!
//! Rows arrive one at a time and are Sub-filtered, so flat areas become zeros. The matcher
//! knows the picture's shape: it tries a run, the row above, and the row above moved by one
//! pixel (which is where a 45 degree gradient repeats) before it asks its hash table.

const WINDOW: usize = 32768;
const BATCH: usize = 98304;
const MAX_TOKENS: usize = 32768;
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

/// Whether the 64 bytes at `i` equal those three before them.
fn flat(px: &[u8], i: usize) -> bool {
    px[i..i + 64] == px[i - 3..i + 61]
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
    acc: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, value: u32, n: u32) {
        self.acc |= (value as u64) << self.count;
        self.count += n;
        if self.count >= 32 {
            self.out.extend_from_slice(&(self.acc as u32).to_le_bytes());
            self.acc >>= 32;
            self.count -= 32;
        }
    }

    fn finish(&mut self) {
        while self.count > 0 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.count = if self.count > 8 { self.count - 8 } else { 0 };
        }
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

pub struct Encoder {
    bits: Bits,
    buf: Vec<u8>,
    start: usize,
    table: Vec<u32>,
    tokens: Vec<u32>,
    lit_freq: Vec<u32>,
    dist_freq: Vec<u32>,
    stride: usize,
    adler_a: u64,
    adler_b: u64,
    length_at: usize,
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
    pub fn new(width: usize, height: usize) -> Encoder {
        let table = crc_tables();
        let mut out: Vec<u8> = Vec::with_capacity(1 << 18);
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut head: Vec<u8> = Vec::new();
        head.extend_from_slice(&(width as u32).to_be_bytes());
        head.extend_from_slice(&(height as u32).to_be_bytes());
        head.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut out, &table, b"IHDR", &head);
        // 144 dpi: the picture is drawn at 2x.
        chunk(&mut out, &table, b"pHYs", &[0, 0, 22, 38, 0, 0, 22, 38, 1]);
        let length_at = out.len();
        out.extend_from_slice(&[0, 0, 0, 0, 73, 68, 65, 84, 0x78, 0x01]);
        Encoder {
            bits: Bits { out, acc: 0, count: 0 },
            buf: Vec::with_capacity(WINDOW + BATCH + 3 * width + 1),
            start: 0,
            table: vec![0u32; 1 << HASH_BITS],
            tokens: Vec::with_capacity(MAX_TOKENS + 8),
            lit_freq: vec![0u32; 286],
            dist_freq: vec![0u32; 30],
            stride: 3 * width + 1,
            adler_a: 1,
            adler_b: 0,
            length_at,
        }
    }

    /// Adds a row of RGB pixels.
    pub fn row(&mut self, px: &[u8]) {
        let at = self.buf.len();
        self.buf.push(1);
        self.buf.extend_from_slice(px);
        let n = px.len();
        let mut a = self.adler_a + 1;
        let mut b = self.adler_b + a;
        {
            let out = &mut self.buf[at + 1..at + 1 + n];
            let mut i = 3;
            for k in 0..3 {
                a += px[k] as u64;
                b += a;
            }
            while i + 8 <= n {
                // Flat areas, 64 bytes at a time. Zeros add nothing to `a`.
                while i + 64 <= n && flat(px, i) {
                    out[i..i + 64].copy_from_slice(&[0; 64]);
                    b += 64 * a;
                    i += 64;
                }
                if i + 8 > n {
                    break;
                }
                let x = load64(px, i);
                let y = load64(px, i - 3);
                if x == y {
                    out[i..i + 8].copy_from_slice(&[0; 8]);
                    b += 8 * a;
                } else {
                    let d = ((x | HIGH) - (y & !HIGH)) ^ ((x ^ !y) & HIGH);
                    let bytes = d.to_le_bytes();
                    out[i..i + 8].copy_from_slice(&bytes);
                    for k in 0..8 {
                        a += bytes[k] as u64;
                        b += a;
                    }
                }
                i += 8;
            }
            while i < n {
                let d = px[i].wrapping_sub(px[i - 3]);
                out[i] = d;
                a += d as u64;
                b += a;
                i += 1;
            }
        }
        self.adler_a = a % 65521;
        self.adler_b = b % 65521;
        if self.buf.len() - self.start >= BATCH {
            self.compress();
        }
    }

    fn compress(&mut self) {
        let end = self.buf.len();
        let mut i = self.start;
        while i < end {
            let max = if end - i < 258 { end - i } else { 258 };
            let mut best = 0;
            let mut dist = 0;
            if max >= 4 {
                // Four equal bytes are the least that pays, so test those before counting.
                let here = load32(&self.buf, i);
                if i >= 1 && load32(&self.buf, i - 1) == here {
                    best = agree(&self.buf, i - 1, i, max);
                    dist = 1;
                }
                if best < 32 && i >= self.stride && self.stride <= WINDOW {
                    if load32(&self.buf, i - self.stride) == here {
                        let above = agree(&self.buf, i - self.stride, i, max);
                        if above > best {
                            best = above;
                            dist = self.stride;
                        }
                    }
                    if best < 32 && load32(&self.buf, i + 3 - self.stride) == here {
                        let shifted = agree(&self.buf, i + 3 - self.stride, i, max);
                        if shifted > best {
                            best = shifted;
                            dist = self.stride - 3;
                        }
                    }
                }
                if best < 16 {
                    let h = (here.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize;
                    let seen = self.table[h] as usize;
                    self.table[h] = i as u32 + 1;
                    if seen > 0 && i + 1 - seen <= WINDOW && load32(&self.buf, seen - 1) == here {
                        let found = agree(&self.buf, seen - 1, i, max);
                        if found > best {
                            best = found;
                            dist = i + 1 - seen;
                        }
                    }
                }
            }
            if best >= 4 {
                self.tokens.push(MATCH | (best as u32) << 15 | (dist as u32 - 1));
                self.lit_freq[length_code(best as u32).0] += 1;
                self.dist_freq[distance_code(dist as u32 - 1).0] += 1;
                i += best;
            } else {
                let byte = self.buf[i];
                self.tokens.push(byte as u32);
                self.lit_freq[byte as usize] += 1;
                i += 1;
            }
            if self.tokens.len() >= MAX_TOKENS {
                self.block(false);
            }
        }
        // Keep one window of history at the front of the buffer.
        if end > WINDOW {
            let cut = end - WINDOW;
            self.buf.copy_within(cut..end, 0);
            self.buf.truncate(WINDOW);
            for k in 0..self.table.len() {
                let v = self.table[k] as usize;
                self.table[k] = if v > cut { (v - cut) as u32 } else { 0 };
            }
        }
        self.start = self.buf.len();
    }

    fn block(&mut self, last: bool) {
        self.lit_freq[256] = 1;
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
        self.bits.put(lits as u32 - 257, 5);
        self.bits.put(dists as u32 - 1, 5);
        self.bits.put(cls as u32 - 4, 4);
        for k in 0..cls {
            self.bits.put(cl[ORDER[k]] as u32, 3);
        }
        for k in 0..packed.len() {
            let (symbol, value, n) = packed[k];
            self.bits.put(cl_codes[symbol], cl[symbol] as u32);
            if n > 0 {
                self.bits.put(value, n);
            }
        }
        let lit_codes = codes(&lit);
        let dist_codes = codes(&dist);
        for k in 0..self.tokens.len() {
            let t = self.tokens[k];
            if t & MATCH == 0 {
                let s = t as usize;
                self.bits.put(lit_codes[s], lit[s] as u32);
            } else {
                let (s, n, v) = length_code(t >> 15 & 0x1ff);
                self.bits.put(lit_codes[s] | v << lit[s] as u32, lit[s] as u32 + n);
                let (s, n, v) = distance_code(t & 0x7fff);
                self.bits.put(dist_codes[s] | v << dist[s] as u32, dist[s] as u32 + n);
            }
        }
        self.bits.put(lit_codes[256], lit[256] as u32);
        self.tokens.clear();
        for k in 0..self.lit_freq.len() {
            self.lit_freq[k] = 0;
        }
        for k in 0..self.dist_freq.len() {
            self.dist_freq[k] = 0;
        }
    }

    /// Ends the picture and returns the file.
    pub fn finish(mut self) -> Vec<u8> {
        self.compress();
        self.block(true);
        self.bits.finish();
        let table = crc_tables();
        let adler = (self.adler_b << 16 | self.adler_a) as u32;
        let mut out = self.bits.out;
        out.extend_from_slice(&adler.to_be_bytes());
        let at = self.length_at;
        let len = (out.len() - at - 8) as u32;
        out[at..at + 4].copy_from_slice(&len.to_be_bytes());
        let crc = crc32(&table, &out[at + 4..out.len()]);
        out.extend_from_slice(&crc.to_be_bytes());
        chunk(&mut out, &table, b"IEND", &[]);
        out
    }
}
