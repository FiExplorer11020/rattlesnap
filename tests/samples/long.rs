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
