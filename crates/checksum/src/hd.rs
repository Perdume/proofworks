//! Hamming-distance (HD) profiles of CRC polynomials (needs the `std` feature).
//!
//! A CRC with generator `G(x) = x^width + poly` misses an error pattern `E(x)`
//! exactly when `G` divides `E`. Shifting a pattern does not change that, so
//! every undetected pattern of weight `w` is a shift of a multiple of `G` whose
//! lowest term is `x^0`. Write `L_w` for the smallest degree of such a multiple.
//! For data words of `k` bits the codeword has `k + width` bits, and the CRC
//! detects every error of fewer than `h` flipped bits exactly when
//! `k <= min(L_2, ..., L_{h-1}) - width`. That bound is the entry for `HD = h`
//! in Koopman's CRC tables (the "dataword length" lists such as
//! `{4294967263, 91607, 2974, ...}` for CRC-32).
//!
//! [`shortest_multiple`] finds `L_w` exhaustively for one weight, growing the
//! degree bound one step at a time so that the first hit is the minimum; the
//! search is a meet in the middle (`{0} + X` against `Y + {D}`) held in memory,
//! so it is meant for short lengths and small widths. [`profile`] chains the
//! weights into the Koopman list. Every multiple found can be re-checked in
//! microseconds with [`crate::poly_mod_exps`].
//!
//! ```
//! use checksum::hd::{profile, Limits};
//! // CRC-32 (IEEE 802.3) for data words up to 300 bits: Koopman lists
//! // {4294967263, 91607, 2974, 268, 171, 91, 57, 34, 21, 12, 10, 10, 10}.
//! let p = profile(0x04C1_1DB7, 32, 300, Limits::default());
//! let lens: Vec<_> = p.entries.iter().map(|e| e.max_len).collect();
//! assert_eq!(&lens[3..], &[Some(268), Some(171), Some(91), Some(57), Some(34),
//!                          Some(21), Some(12), Some(10), Some(10), Some(10), Some(0)]);
//! ```

use std::vec;
use std::vec::Vec;

/// Work limits for one search. The defaults keep a call under about a
/// second and a few hundred MB.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most stored half-subsets (`{0} + X` values), each 8 bytes plus positions.
    pub max_table: u64,
    /// Most lookups (`Y + {D}` values) in total.
    pub max_lookups: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_table: 20_000_000, max_lookups: 400_000_000 }
    }
}

/// Outcome of [`shortest_multiple`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Search {
    /// The minimum-degree multiple of this weight: sorted exponents, first 0.
    Found(Vec<u64>),
    /// No multiple of this weight has degree below `bound` (the bound asked
    /// for was reached, or the work limit stopped the search there).
    None { bound: u64, limited: bool },
}

fn mask(width: u32) -> u64 {
    if width >= 64 { u64::MAX } else { (1u64 << width) - 1 }
}

/// Open-addressing multimap from 64-bit values to subset ids (chains for
/// equal values), with a cheap multiplicative hash.
struct Table {
    keys: Vec<u64>,
    ids: Vec<u32>,
    used: Vec<bool>,
    next: Vec<u32>, // next id with the same value, u32::MAX ends the chain
    len: usize,
}

impl Table {
    fn new() -> Table {
        Table { keys: vec![0; 1024], ids: vec![0; 1024], used: vec![false; 1024], next: Vec::new(), len: 0 }
    }
    fn slot(&self, v: u64) -> usize {
        let bits = self.keys.len().trailing_zeros();
        (v.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - bits)) as usize
    }
    fn insert(&mut self, v: u64, id: u32) {
        if (self.len + 1) * 2 > self.keys.len() {
            self.grow();
        }
        let m = self.keys.len() - 1;
        let mut h = self.slot(v);
        while self.used[h] {
            if self.keys[h] == v {
                // chain: newest first
                self.next[id as usize] = self.ids[h];
                self.ids[h] = id;
                return;
            }
            h = (h + 1) & m;
        }
        self.used[h] = true;
        self.keys[h] = v;
        self.ids[h] = id;
        self.len += 1;
    }
    fn get(&self, v: u64) -> Option<u32> {
        let m = self.keys.len() - 1;
        let mut h = self.slot(v);
        while self.used[h] {
            if self.keys[h] == v {
                return Some(self.ids[h]);
            }
            h = (h + 1) & m;
        }
        None
    }
    fn grow(&mut self) {
        let old_keys = std::mem::take(&mut self.keys);
        let old_ids = std::mem::take(&mut self.ids);
        let old_used = std::mem::take(&mut self.used);
        let n = old_keys.len() * 2;
        self.keys = vec![0; n];
        self.ids = vec![0; n];
        self.used = vec![false; n];
        self.len = 0;
        let m = n - 1;
        for i in 0..old_keys.len() {
            if old_used[i] {
                let mut h = self.slot(old_keys[i]);
                while self.used[h] {
                    h = (h + 1) & m;
                }
                self.used[h] = true;
                self.keys[h] = old_keys[i];
                self.ids[h] = old_ids[i];
                self.len += 1;
            }
        }
    }
}

/// Calls `f(positions, xor)` for every `m`-subset of `[1, hi)` (ascending).
fn subsets(s: &[u64], hi: usize, m: usize, f: &mut dyn FnMut(&[u32], u64) -> bool) -> bool {
    fn rec(s: &[u64], start: usize, hi: usize, left: usize, acc: u64, pos: &mut Vec<u32>, f: &mut dyn FnMut(&[u32], u64) -> bool) -> bool {
        if left == 0 {
            return f(pos, acc);
        }
        let mut i = start;
        while i + left <= hi {
            pos.push(i as u32);
            let go = rec(s, i + 1, hi, left - 1, acc ^ s[i], pos, f);
            pos.pop();
            if !go {
                return false;
            }
            i += 1;
        }
        true
    }
    let mut pos = Vec::with_capacity(m);
    rec(s, 1, hi, m, 0, &mut pos, f)
}

/// The smallest degree `D < bound` of a multiple of `x^width + poly` with
/// exactly `weight` terms, the lowest being `x^0`, or [`Search::None`] when
/// there is none below `bound` (or the limits stopped the search earlier; the
/// reported bound is then how far it got).
///
/// Degrees are tried in increasing order: at degree `D` every set
/// `{0} + X + Y + {D}` with `|X| = (weight-1)/2` is checked through a table of
/// all `{0} + X` with `X` inside `[1, D)`, so the first hit is the minimum.
pub fn shortest_multiple(poly: u64, width: u32, weight: usize, bound: u64, limits: Limits) -> Search {
    assert!((1..=64).contains(&width), "width must be 1..=64");
    assert!(poly & 1 == 1, "a CRC polynomial has a +1 term");
    assert!(weight >= 2, "weight must be at least 2");
    let m = mask(width);
    let poly = poly & m;
    // (x + 1) divides G exactly when G has an even number of terms; then every
    // multiple has even weight.
    if weight % 2 == 1 && (poly.count_ones() + 1) % 2 == 0 {
        return Search::None { bound: u64::MAX, limited: false };
    }
    if let Some(r) = known_lookup(poly, width, weight, bound) {
        return r;
    }
    let top = 1u64 << (width - 1);
    let a = (weight - 1) / 2; // |X|
    let b = weight - 1 - a; // |Y| + 1 (Y plus the top term D)
    let mut s: Vec<u64> = vec![1];
    let mut table = Table::new();
    let mut arena: Vec<u32> = Vec::new(); // a positions per stored subset
    let mut stored: u64 = 0;
    let mut lookups: u64 = 0;
    if a == 0 {
        table.next.push(u32::MAX);
        table.insert(1, 0);
    }
    let mut d: u64 = 1;
    while d < bound {
        // x^d is kept for every d: count it against the table limit too.
        stored += 1;
        if stored > limits.max_table {
            return Search::None { bound: d, limited: true };
        }
        // s[d] = x^d mod G
        let prev = s[(d - 1) as usize];
        let nx = ((prev << 1) & m) ^ if prev & top != 0 { poly } else { 0 };
        s.push(nx);
        let du = d as usize;
        // Look up x^d + sum(Y), Y a (b-1)-subset of [1, d).
        let mut hit: Option<Vec<u64>> = None;
        let mut over = false;
        subsets(&s, du, b - 1, &mut |ypos, yv| {
            lookups += 1;
            if lookups > limits.max_lookups {
                over = true;
                return false;
            }
            let v = nx ^ yv;
            let mut id = table.get(v);
            while let Some(i) = id {
                let xpos = &arena[i as usize * a..i as usize * a + a];
                if xpos.iter().all(|p| !ypos.contains(p)) {
                    let mut ex: Vec<u64> = Vec::with_capacity(weight);
                    ex.push(0);
                    ex.extend(xpos.iter().map(|&p| p as u64));
                    ex.extend(ypos.iter().map(|&p| p as u64));
                    ex.push(d);
                    ex.sort_unstable();
                    hit = Some(ex);
                    return false;
                }
                let n = table.next[i as usize];
                id = if n == u32::MAX { None } else { Some(n) };
            }
            true
        });
        if let Some(ex) = hit {
            return Search::Found(ex);
        }
        if over {
            return Search::None { bound: d, limited: true };
        }
        // Store {0} + X for every a-subset X of [1, d] that contains d.
        if a >= 1 {
            subsets(&s, du, a - 1, &mut |xpos, xv| {
                stored += 1;
                if stored > limits.max_table {
                    over = true;
                    return false;
                }
                let id = (arena.len() / a) as u32;
                arena.extend_from_slice(xpos);
                arena.push(d as u32);
                table.next.push(u32::MAX);
                table.insert(1 ^ xv ^ nx, id);
                true
            });
            if over {
                return Search::None { bound: d + 1, limited: true };
            }
        }
        d += 1;
    }
    Search::None { bound, limited: false }
}

/// What the exhaustive searches of `research/checksum-hd` established for one
/// weight of one generator.
#[derive(Clone, Copy, Debug)]
pub enum Known {
    /// The shortest multiple of this weight (exponents, first 0, last = degree).
    Exact(&'static [u64]),
    /// No multiple of this weight has degree below this bound.
    AtLeast(u64),
}

/// A generator with research results: `(weight, result)` pairs.
#[derive(Clone, Copy, Debug)]
pub struct KnownPoly {
    pub name: &'static str,
    pub poly: u64,
    pub width: u32,
    pub weights: &'static [(usize, Known)],
}

#[path = "known.rs"]
mod known_data;

/// The research table: CRC-64 generators (ECMA-182, ISO, Jones, NVMe, and
/// Koopman's FOP-64 and 6sub8x) with the shortest multiple of each weight that
/// the exhaustive searches settled, and lower bounds where they stopped.
/// Generated from `research/checksum-hd/witnesses/` by `gen_known.py`.
pub fn known_polys() -> &'static [KnownPoly] {
    known_data::KNOWN
}

/// Uses the research table when it settles the question below `bound`; every
/// exact entry is re-checked against the generator before it is trusted.
fn known_lookup(poly: u64, width: u32, weight: usize, bound: u64) -> Option<Search> {
    let kp = known_data::KNOWN.iter().find(|k| k.poly == poly && k.width == width)?;
    let (_, k) = kp.weights.iter().find(|(w, _)| *w == weight)?;
    match *k {
        Known::Exact(ex) => {
            assert_eq!(crate::poly_mod_exps(poly, width, ex), 0, "research table entry is not a multiple");
            let d = *ex.last()?;
            if d < bound {
                Some(Search::Found(ex.to_vec()))
            } else {
                Some(Search::None { bound, limited: false })
            }
        }
        Known::AtLeast(lb) => Some(Search::None { bound: lb.min(bound), limited: lb < bound }),
    }
}

/// One entry of a Koopman list: the longest data word (bits) with HD >= `hd`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The Hamming distance `h` this entry is about.
    pub hd: usize,
    /// `Some(k)`: HD >= h holds exactly for data words of 1..=k bits (k = 0:
    /// not even one bit). `None`: HD >= h holds at least up to `at_least`.
    pub max_len: Option<u64>,
    /// When `max_len` is `None`, the longest data word checked.
    pub at_least: u64,
    /// The undetected `h-1`-or-fewer-bit pattern that ends the range (exponents).
    pub witness: Option<Vec<u64>>,
}

/// An HD profile: entries for HD = 3, 4, ... in order, Koopman style.
#[derive(Clone, Debug)]
pub struct Profile {
    pub poly: u64,
    pub width: u32,
    /// Data word lengths examined: 1..=max_len bits.
    pub max_len: u64,
    pub entries: Vec<Entry>,
}

/// Data words up to this many bits are enumerated outright (2^20 words).
const SHORT_BITS: u64 = 20;

/// For data lengths k = 1..=kmax: the lightest nonzero codeword of the code with
/// k data bits, as (k, weight, exponents shifted to start at 0). Only lengths
/// where the minimum drops are listed, so the list is in increasing k and
/// decreasing weight. Every data word is visited once in Gray-code order.
fn short_codes(poly: u64, width: u32, kmax: u64) -> Vec<(u64, usize, Vec<u64>)> {
    let k = kmax as usize;
    if k == 0 {
        return Vec::new();
    }
    // parity of data bit i is x^(width + i) mod G
    let par: Vec<u64> = (0..k).map(|i| crate::xpow_mod(poly, width, width as u64 + i as u64)).collect();
    // lightest codeword per highest data bit
    let mut best: Vec<(u32, u64, u64)> = vec![(u32::MAX, 0, 0); k]; // (weight, data, parity)
    let (mut data, mut p) = (0u64, 0u64);
    for step in 1u64..(1u64 << k) {
        let bit = step.trailing_zeros() as usize;
        data ^= 1 << bit;
        p ^= par[bit];
        let wt = data.count_ones() + p.count_ones();
        let hb = 63 - data.leading_zeros() as usize;
        if wt < best[hb].0 {
            best[hb] = (wt, data, p);
        }
    }
    let mut out = Vec::new();
    let mut cur = u32::MAX;
    for (hb, &(wt, d, p)) in best.iter().enumerate() {
        if wt < cur {
            cur = wt;
            let mut ex: Vec<u64> = Vec::new();
            for j in 0..width as u64 {
                if p >> j & 1 == 1 {
                    ex.push(j);
                }
            }
            for i in 0..64u64 {
                if d >> i & 1 == 1 {
                    ex.push(width as u64 + i);
                }
            }
            let lo = ex[0];
            out.push((hb as u64 + 1, wt as usize, ex.iter().map(|e| e - lo).collect()));
        }
    }
    out
}

/// HD profile of `x^width + poly` for data words of 1..=`max_len` bits.
///
/// The list stops after the first entry that is below 1 bit (the polynomial
/// itself is a low-weight multiple) or that the limits left open.
pub fn profile(poly: u64, width: u32, max_len: u64, limits: Limits) -> Profile {
    let bound = max_len + width as u64 + 1; // degrees < bound matter
    let mut entries = Vec::new();
    let short = short_codes(poly, width, max_len.min(SHORT_BITS));
    // best: smallest degree of a multiple of weight <= w seen so far
    let mut best: Option<(u64, Vec<u64>)> = None;
    let mut w = 2usize;
    loop {
        let cap = best.as_ref().map_or(bound, |(d, _)| (*d).min(bound));
        // Data words of at most SHORT_BITS bits are settled by enumerating
        // every one of them, which is how the high weights are reached.
        // When every data length is that short, the table is the whole answer.
        let r = match short.iter().find(|(_, wt, _)| *wt <= w) {
            Some((_, _, ex)) => Search::Found(ex.clone()),
            None if max_len <= SHORT_BITS => Search::None { bound: cap, limited: false },
            None => shortest_multiple(poly, width, w, cap, limits),
        };
        let mut open = false;
        match r {
            Search::Found(ex) => {
                let d = *ex.last().unwrap();
                if best.as_ref().map_or(true, |(bd, _)| d < *bd) {
                    best = Some((d, ex));
                }
            }
            Search::None { bound: reached, limited } => {
                if limited && best.as_ref().map_or(true, |(bd, _)| reached < *bd) {
                    open = true;
                    entries.push(Entry { hd: w + 1, max_len: None, at_least: reached.saturating_sub(width as u64 + 1).min(max_len), witness: None });
                }
            }
        }
        if open {
            break;
        }
        if w >= 2 {
            let e = match &best {
                Some((d, ex)) if *d < bound => {
                    let k = d.saturating_sub(width as u64);
                    Entry { hd: w + 1, max_len: Some(k), at_least: k, witness: Some(ex.clone()) }
                }
                _ => Entry { hd: w + 1, max_len: None, at_least: max_len, witness: None },
            };
            let stop = matches!(e.max_len, Some(0));
            entries.push(e);
            if stop {
                break;
            }
        }
        w += 1;
    }
    Profile { poly, width, max_len, entries }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_koopman() {
        // Koopman, CRC Zoo, 0x82608edb = IEEE 802.3:
        // {4294967263,91607,2974,268,171,91,57,34,21,12,10,10,10}
        let p = profile(0x04C1_1DB7, 32, 3000, Limits::default());
        let got: Vec<Option<u64>> = p.entries.iter().map(|e| e.max_len).collect();
        assert_eq!(got[0], None); // HD=3 beyond 3000 bits
        assert_eq!(got[1], None);
        assert_eq!(&got[2..], &[Some(2974), Some(268), Some(171), Some(91), Some(57), Some(34), Some(21), Some(12), Some(10), Some(10), Some(10), Some(0)]);
        for e in &p.entries {
            if let Some(w) = &e.witness {
                assert_eq!(crate::poly_mod_exps(0x04C1_1DB7, 32, w), 0);
                assert!(w.len() < e.hd);
            }
        }
    }

    #[test]
    fn crc32c_matches_koopman() {
        // 0x8f6e37a0 = CRC-32C: {2147483615,2147483615,5243,5243,177,177,47,47,20,20,8,8,6,6,1,1}
        let p = profile(0x1EDC_6F41, 32, 6000, Limits::default());
        let got: Vec<Option<u64>> = p.entries.iter().map(|e| e.max_len).collect();
        assert_eq!(&got[2..], &[Some(5243), Some(5243), Some(177), Some(177), Some(47), Some(47), Some(20), Some(20), Some(8), Some(8), Some(6), Some(6), Some(1), Some(1), Some(0)]);
    }

    #[test]
    fn small_crc_against_brute_force() {
        // CRC-8 0x07 (x^8+x^2+x+1) and a few others: compare L_w with plain
        // enumeration of every subset up to degree 40.
        for &(poly, width) in &[(0x07u64, 8u32), (0x1D, 8), (0x8005, 16), (0x1021, 16), (0x9B, 8)] {
            for w in 2..=5usize {
                let fast = shortest_multiple(poly, width, w, 41, Limits::default());
                let mut best: Option<u64> = None;
                let s: Vec<u64> = (0..41).map(|e| crate::xpow_mod(poly, width, e)).collect();
                // enumerate {0} + (w-2)-subset of (0, D) + {D}
                for d in 1..41u64 {
                    let mut found = false;
                    subsets(&s, d as usize, w - 2, &mut |_, v| {
                        if v ^ s[d as usize] ^ 1 == 0 {
                            found = true;
                            return false;
                        }
                        true
                    });
                    if found {
                        best = Some(d);
                        break;
                    }
                }
                match (fast, best) {
                    (Search::Found(ex), Some(d)) => {
                        assert_eq!(*ex.last().unwrap(), d, "poly {poly:#x} w={w}");
                        assert_eq!(ex.len(), w);
                        assert_eq!(crate::poly_mod_exps(poly, width, &ex), 0);
                    }
                    (Search::None { .. }, None) => {}
                    (f, b) => panic!("poly {poly:#x} w={w}: {f:?} vs {b:?}"),
                }
            }
        }
    }
}
