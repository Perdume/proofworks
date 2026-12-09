//! Raw DEFLATE encoder (RFC 1951): LZ77 with hash chains and lazy matching,
//! then per block the smallest of stored, fixed-Huffman and dynamic-Huffman
//! coding. Output is deterministic for a given input and level, and is
//! checked in the gate by decoding it with zlib.

use alloc::vec;
use alloc::vec::Vec;

const WSIZE: usize = 32768;
const WMASK: usize = WSIZE - 1;
const HBITS: u32 = 15;
const NONE: usize = usize::MAX;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
/// Symbols buffered per block before it is coded.
const BLOCK_SYMS: usize = 16384;

struct Params {
    good: usize,
    lazy: usize,
    nice: usize,
    chain: usize,
}

fn params(level: u8) -> Params {
    let (good, lazy, nice, chain) = match level {
        1 => (4, 0, 8, 4),
        2 => (4, 0, 16, 8),
        3 => (4, 0, 32, 32),
        4 => (4, 4, 16, 16),
        5 => (8, 16, 32, 32),
        6 => (8, 16, 128, 128),
        7 => (8, 32, 128, 256),
        8 => (32, 128, 258, 1024),
        _ => (32, 258, 258, 4096),
    };
    Params {
        good,
        lazy,
        nice,
        chain,
    }
}

// ---- bit writer --------------------------------------------------------------

struct BitOut {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitOut {
    #[inline]
    fn put(&mut self, v: u32, k: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += k;
        if self.n >= 32 {
            self.out.extend_from_slice(&(self.acc as u32).to_le_bytes());
            self.acc >>= 32;
            self.n -= 32;
        }
    }
    fn align(&mut self) {
        while self.n > 0 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n = self.n.saturating_sub(8);
        }
        self.acc = 0;
    }
    fn bit_len(&self) -> u64 {
        self.out.len() as u64 * 8 + self.n as u64
    }
}

// ---- static tables -------------------------------------------------------------

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CLORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Length (3..=258) -> length code index 0..29.
const fn len_code_table() -> [u8; 259] {
    let mut t = [0u8; 259];
    let mut c = 0;
    while c < 29 {
        let lo = LBASE[c] as usize;
        let hi = if c == 28 {
            258
        } else if c == 27 {
            257
        } else {
            LBASE[c + 1] as usize - 1
        };
        let mut l = lo;
        while l <= hi {
            t[l] = c as u8;
            l += 1;
        }
        c += 1;
    }
    t
}
static LCODE: [u8; 259] = len_code_table();

#[inline]
fn dist_code(d: usize) -> usize {
    // largest c with DBASE[c] <= d
    let mut lo = 0usize;
    let mut hi = 29usize;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if DBASE[mid] as usize <= d {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

// ---- Huffman code construction ---------------------------------------------------

/// Code lengths for `freq`, at most `max` bits, with at least two codes (zlib
/// rejects a code-length code with fewer, and a single code otherwise needs
/// special casing in some decoders).
fn code_lengths(freq: &[u32], max: u32) -> Vec<u8> {
    let n = freq.len();
    let mut lens = vec![0u8; n];
    let mut syms: Vec<(u32, u16)> = (0..n)
        .filter(|&i| freq[i] > 0)
        .map(|i| (freq[i], i as u16))
        .collect();
    // force two codes
    let mut i = 0;
    while syms.len() < 2 {
        if freq[i] == 0 {
            syms.push((0, i as u16));
        }
        i += 1;
    }
    syms.sort_unstable();
    let m = syms.len();
    // two-queue Huffman over sorted leaves; nodes 0..m are leaves
    let mut weight: Vec<u64> = syms.iter().map(|s| s.0 as u64).collect();
    let mut parent: Vec<usize> = vec![0; 2 * m - 1];
    weight.reserve(m - 1);
    let (mut li, mut qi) = (0usize, m);
    for _ in 0..m - 1 {
        let mut pick = || {
            if li < m && (qi >= weight.len() || weight[li] <= weight[qi]) {
                li += 1;
                li - 1
            } else {
                qi += 1;
                qi - 1
            }
        };
        let a = pick();
        let b = pick();
        let id = weight.len();
        weight.push(weight[a] + weight[b]);
        parent[a] = id;
        parent[b] = id;
    }
    let root = 2 * m - 2;
    let mut depth = vec![0u32; 2 * m - 1];
    for node in (0..root).rev() {
        depth[node] = depth[parent[node]] + 1;
    }
    // limit lengths (miniz's Kraft repair), then hand out lengths by frequency
    let mut count = [0u32; 33];
    for leaf in 0..m {
        count[depth[leaf].min(max) as usize] += 1;
    }
    let mut total: u64 = (1..=max)
        .map(|l| (count[l as usize] as u64) << (max - l))
        .sum();
    while total > 1u64 << max {
        count[max as usize] -= 1;
        for l in (1..max).rev() {
            if count[l as usize] != 0 {
                count[l as usize] -= 1;
                count[l as usize + 1] += 2;
                break;
            }
        }
        total -= 1;
    }
    let mut k = 0;
    for l in (1..=max).rev() {
        for _ in 0..count[l as usize] {
            lens[syms[k].1 as usize] = l as u8;
            k += 1;
        }
    }
    lens
}

/// Canonical codes for `lens`, bit-reversed for LSB-first output.
fn codes(lens: &[u8]) -> Vec<u16> {
    let mut bl = [0u16; 16];
    for &l in lens {
        bl[l as usize] += 1;
    }
    bl[0] = 0;
    let mut next = [0u16; 16];
    let mut code = 0u16;
    for b in 1..16 {
        code = (code + bl[b - 1]) << 1;
        next[b] = code;
    }
    lens.iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            let mut r = 0u16;
            for i in 0..l {
                r |= ((c >> i) & 1) << (l - 1 - i);
            }
            r
        })
        .collect()
}

// ---- block coding -----------------------------------------------------------------

#[derive(Clone, Copy)]
struct Sym {
    /// literal byte, or match length
    v: u16,
    /// 0 for a literal, else the match distance
    d: u16,
}

fn fixed_lens() -> ([u8; 288], [u8; 30]) {
    let mut l = [0u8; 288];
    for (i, v) in l.iter_mut().enumerate() {
        *v = match i {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    (l, [5u8; 30])
}

/// Run-length code the concatenated code lengths with symbols 16/17/18.
fn rle_lengths(lens: &[u8]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lens.len() {
        let v = lens[i];
        let mut run = 1;
        while i + run < lens.len() && lens[i + run] == v {
            run += 1;
        }
        let mut left = run;
        if v == 0 {
            while left >= 11 {
                let r = left.min(138);
                out.push((18, (r - 11) as u8));
                left -= r;
            }
            if left >= 3 {
                out.push((17, (left - 3) as u8));
                left = 0;
            }
            for _ in 0..left {
                out.push((0, 0));
            }
        } else {
            out.push((v, 0));
            left -= 1;
            while left >= 3 {
                let r = left.min(6);
                out.push((16, (r - 3) as u8));
                left -= r;
            }
            for _ in 0..left {
                out.push((v, 0));
            }
        }
        i += run;
    }
    out
}

fn write_block(w: &mut BitOut, syms: &[Sym], raw: &[u8], last: bool) {
    let mut lf = [0u32; 286];
    let mut df = [0u32; 30];
    let mut extra_bits: u64 = 0;
    for s in syms {
        if s.d == 0 {
            lf[s.v as usize] += 1;
        } else {
            let lc = LCODE[s.v as usize] as usize;
            lf[257 + lc] += 1;
            let dc = dist_code(s.d as usize);
            df[dc] += 1;
            extra_bits += LEXT[lc] as u64 + DEXT[dc] as u64;
        }
    }
    lf[256] = 1;
    // dynamic
    let ll = code_lengths(&lf, 15);
    let dl = code_lengths(&df, 15);
    let hlit = (257..=286)
        .rev()
        .find(|&n| ll[n - 1] != 0)
        .unwrap_or(257)
        .max(257);
    let hdist = (1..=30).rev().find(|&n| dl[n - 1] != 0).unwrap_or(1).max(1);
    let mut all = Vec::with_capacity(hlit + hdist);
    all.extend_from_slice(&ll[..hlit]);
    all.extend_from_slice(&dl[..hdist]);
    let rle = rle_lengths(&all);
    let mut cf = [0u32; 19];
    for &(s, _) in &rle {
        cf[s as usize] += 1;
    }
    let cl = code_lengths(&cf, 7);
    let hclen = (4..=19)
        .rev()
        .find(|&n| cl[CLORDER[n - 1]] != 0)
        .unwrap_or(4)
        .max(4);
    let mut dyn_bits: u64 = 3 + 5 + 5 + 4 + 3 * hclen as u64;
    for &(s, _) in &rle {
        dyn_bits += cl[s as usize] as u64
            + [2, 3, 7][(s as usize).saturating_sub(16).min(2)] * (s >= 16) as u64;
    }
    let data_bits = |l: &[u8], d: &[u8]| -> u64 {
        let mut t = extra_bits;
        for i in 0..286 {
            t += lf[i] as u64 * l[i] as u64;
        }
        for i in 0..30 {
            t += df[i] as u64 * d[i] as u64;
        }
        t
    };
    dyn_bits += data_bits(&ll, &dl);
    let (fl, fd) = fixed_lens();
    let fixed_bits = 3 + data_bits(&fl[..286], &fd);
    // stored: header, padding to a byte, then LEN/NLEN + bytes per 65535 chunk
    let chunks = raw.len().div_ceil(65535).max(1) as u64;
    let pad = (8 - (w.bit_len() + 3) % 8) % 8;
    let stored_bits = pad + chunks * (3 + 32) + 8 * raw.len() as u64 + (chunks - 1) * 7;

    if stored_bits <= fixed_bits.min(dyn_bits) {
        let mut rest = raw;
        loop {
            let take = rest.len().min(65535);
            let fin = last && take == rest.len();
            w.put(fin as u32, 1);
            w.put(0, 2);
            w.align();
            w.out.extend_from_slice(&(take as u16).to_le_bytes());
            w.out.extend_from_slice(&(!(take as u16)).to_le_bytes());
            w.out.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if rest.is_empty() {
                break;
            }
        }
        return;
    }
    let (lcodes, dcodes, llens, dlens): (Vec<u16>, Vec<u16>, &[u8], &[u8]);
    w.put(last as u32, 1);
    if fixed_bits <= dyn_bits {
        w.put(1, 2);
        lcodes = codes(&fl);
        dcodes = codes(&fd);
        llens = &fl;
        dlens = &fd;
    } else {
        w.put(2, 2);
        w.put((hlit - 257) as u32, 5);
        w.put((hdist - 1) as u32, 5);
        w.put((hclen - 4) as u32, 4);
        for &k in CLORDER.iter().take(hclen) {
            w.put(cl[k] as u32, 3);
        }
        let cc = codes(&cl);
        for &(s, x) in &rle {
            w.put(cc[s as usize] as u32, cl[s as usize] as u32);
            match s {
                16 => w.put(x as u32, 2),
                17 => w.put(x as u32, 3),
                18 => w.put(x as u32, 7),
                _ => {}
            }
        }
        lcodes = codes(&ll);
        dcodes = codes(&dl);
        llens = &ll;
        dlens = &dl;
    }
    for s in syms {
        if s.d == 0 {
            w.put(lcodes[s.v as usize] as u32, llens[s.v as usize] as u32);
        } else {
            let lc = LCODE[s.v as usize] as usize;
            w.put(lcodes[257 + lc] as u32, llens[257 + lc] as u32);
            w.put((s.v - LBASE[lc]) as u32, LEXT[lc] as u32);
            let dc = dist_code(s.d as usize);
            w.put(dcodes[dc] as u32, dlens[dc] as u32);
            w.put((s.d - DBASE[dc]) as u32, DEXT[dc] as u32);
        }
    }
    w.put(lcodes[256] as u32, llens[256] as u32);
}

// ---- LZ77 ---------------------------------------------------------------------------

struct Matcher {
    head: Vec<usize>,
    prev: Vec<usize>,
}

impl Matcher {
    #[inline]
    fn hash(d: &[u8], p: usize) -> usize {
        let v = (d[p] as u32) << 16 | (d[p + 1] as u32) << 8 | d[p + 2] as u32;
        (v.wrapping_mul(0x9E37_79B1) >> (32 - HBITS)) as usize
    }

    #[inline]
    fn insert(&mut self, d: &[u8], p: usize) {
        if p + MIN_MATCH <= d.len() {
            let h = Self::hash(d, p);
            self.prev[p & WMASK] = self.head[h];
            self.head[h] = p;
        }
    }

    /// Longest match at `p` better than `prev_len`, as (len, dist).
    #[inline]
    fn find(&self, d: &[u8], p: usize, prev_len: usize, pr: &Params) -> (usize, usize) {
        let max = (d.len() - p).min(MAX_MATCH);
        if max < MIN_MATCH || prev_len >= max {
            return (0, 0);
        }
        let mut chain = if prev_len >= pr.good {
            pr.chain / 4
        } else {
            pr.chain
        };
        let mut best = prev_len.max(MIN_MATCH - 1);
        let mut best_d = 0;
        let mut cur = self.head[Self::hash(d, p)];
        while cur != NONE && chain > 0 && p - cur <= WSIZE {
            if d[cur + best] == d[p + best] && d[cur] == d[p] {
                let mut l = 0;
                while l < max && d[cur + l] == d[p + l] {
                    l += 1;
                }
                if l > best {
                    best = l;
                    best_d = p - cur;
                    if l >= pr.nice || l == max {
                        break;
                    }
                }
            }
            let nx = self.prev[cur & WMASK];
            if nx == NONE || nx >= cur {
                break;
            }
            cur = nx;
            chain -= 1;
        }
        if best_d == 0 { (0, 0) } else { (best, best_d) }
    }
}

/// Compress `data` into a raw DEFLATE stream. `level` 0 stores only; 1..=9
/// trade speed for size like zlib's levels (6 is zlib's default).
pub fn deflate(data: &[u8], level: u8) -> Vec<u8> {
    let mut w = BitOut {
        out: Vec::with_capacity(data.len() / 2 + 64),
        acc: 0,
        n: 0,
    };
    if level == 0 || data.is_empty() {
        // stored blocks only (an empty input is one empty stored block)
        let mut rest = data;
        loop {
            let take = rest.len().min(65535);
            let fin = take == rest.len();
            w.put(fin as u32, 1);
            w.put(0, 2);
            w.align();
            w.out.extend_from_slice(&(take as u16).to_le_bytes());
            w.out.extend_from_slice(&(!(take as u16)).to_le_bytes());
            w.out.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if fin {
                break;
            }
        }
        return w.out;
    }
    let pr = params(level.min(9));
    let mut m = Matcher {
        head: vec![NONE; 1 << HBITS],
        prev: vec![NONE; WSIZE],
    };
    let mut syms: Vec<Sym> = Vec::with_capacity(BLOCK_SYMS + 2);
    let mut block_start = 0usize;
    let mut p = 0usize;
    let n = data.len();
    // lazy state: a match found at p-1 waiting to see whether p does better
    let mut pend: Option<(usize, usize)> = None;
    while p < n {
        let (len, dist) = m.find(data, p, pend.map_or(0, |x| x.0), &pr);
        if pr.lazy == 0 {
            if len >= MIN_MATCH {
                syms.push(Sym {
                    v: len as u16,
                    d: dist as u16,
                });
                for q in p..p + len {
                    m.insert(data, q);
                }
                p += len;
            } else {
                syms.push(Sym {
                    v: data[p] as u16,
                    d: 0,
                });
                m.insert(data, p);
                p += 1;
            }
        } else {
            match pend {
                Some((pl, pd)) if len <= pl => {
                    // the previous position's match wins; it covers p-1..p-1+pl
                    syms.push(Sym {
                        v: pl as u16,
                        d: pd as u16,
                    });
                    for q in p..p - 1 + pl {
                        m.insert(data, q);
                    }
                    p = p - 1 + pl;
                    pend = None;
                }
                Some(_) => {
                    // p does better: emit p-1 as a literal, keep p's match pending
                    syms.push(Sym {
                        v: data[p - 1] as u16,
                        d: 0,
                    });
                    m.insert(data, p);
                    pend = Some((len, dist));
                    p += 1;
                }
                None => {
                    m.insert(data, p);
                    if len >= MIN_MATCH && len < pr.lazy && p + 1 < n {
                        pend = Some((len, dist));
                        p += 1;
                    } else if len >= MIN_MATCH {
                        syms.push(Sym {
                            v: len as u16,
                            d: dist as u16,
                        });
                        for q in p + 1..p + len {
                            m.insert(data, q);
                        }
                        p += len;
                    } else {
                        syms.push(Sym {
                            v: data[p] as u16,
                            d: 0,
                        });
                        p += 1;
                    }
                }
            }
        }
        if syms.len() >= BLOCK_SYMS && pend.is_none() {
            write_block(&mut w, &syms, &data[block_start..p], false);
            syms.clear();
            block_start = p;
        }
    }
    // a pending match always ends inside the input, so the loop resolved it
    debug_assert!(pend.is_none());
    write_block(&mut w, &syms, &data[block_start..], true);
    w.align();
    w.out
}
