//! Coverage verifiers.
//!
//! [`verify_uniform`] recounts every `t`-subset of columns from scratch with
//! no shared state with the search code; it is the reference checker behind
//! the catalog gate (an independent Python checker lives in
//! `tools/verify_ca.py`). [`verify_space`] checks an arbitrary interaction
//! space and can skip tuples that constraints make impossible.

use alloc::vec;
use alloc::vec::Vec;

use crate::array::{Array, Sym};
use crate::space::{Space, for_each_combination};

/// Result of a coverage check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Number of required tuples that no row shows.
    pub missing: u64,
    /// Number of required tuples.
    pub required: u64,
    /// One missing interaction (columns, symbols), if any.
    pub example: Option<(Vec<usize>, Vec<Sym>)>,
}

impl Report {
    /// True when nothing is missing.
    pub fn ok(&self) -> bool {
        self.missing == 0
    }
}

/// Checks that every `t`-subset of columns shows every symbol combination.
pub fn verify_uniform(a: &Array, t: usize) -> Report {
    let k = a.cols();
    let levels = a.levels();
    let mut missing = 0u64;
    let mut required = 0u64;
    let mut example = None;
    let mut seen: Vec<u64> = Vec::new();
    for_each_combination(k, t.min(k), |cols| {
        let mut size = 1usize;
        for &c in cols {
            size *= levels[c] as usize;
        }
        required += size as u64;
        seen.clear();
        seen.resize(size.div_ceil(64), 0);
        for r in 0..a.rows() {
            let row = a.row(r);
            let mut x = 0usize;
            for &c in cols {
                x = x * levels[c] as usize + row[c] as usize;
            }
            seen[x >> 6] |= 1u64 << (x & 63);
        }
        let mut got = 0u64;
        for w in &seen {
            got += w.count_ones() as u64;
        }
        let miss = size as u64 - got;
        if miss > 0 {
            missing += miss;
            if example.is_none() {
                let x = (0..size).find(|&x| seen[x >> 6] & (1u64 << (x & 63)) == 0).unwrap();
                let mut syms = vec![0 as Sym; cols.len()];
                let mut y = x;
                for j in (0..cols.len()).rev() {
                    let v = levels[cols[j]] as usize;
                    syms[j] = (y % v) as Sym;
                    y /= v;
                }
                example = Some((cols.to_vec(), syms));
            }
        }
    });
    Report { missing, required, example }
}

/// Checks coverage of an interaction space. `required(g)` tells whether
/// global tuple `g` must be covered (constraints may make some impossible).
pub fn verify_space(a: &Array, sp: &Space, required: impl Fn(u32) -> bool) -> Report {
    assert_eq!(a.levels(), sp.levels());
    let mut seen = vec![0u64; sp.total().div_ceil(64)];
    for r in 0..a.rows() {
        let row = a.row(r);
        for s in 0..sp.num_sets() {
            let g = sp.index_of(s, row) as usize;
            seen[g >> 6] |= 1u64 << (g & 63);
        }
    }
    let mut missing = 0;
    let mut req = 0;
    let mut example = None;
    let mut buf = Vec::new();
    for g in 0..sp.total() as u32 {
        if !required(g) {
            continue;
        }
        req += 1;
        if seen[g as usize >> 6] & (1u64 << (g & 63)) == 0 {
            missing += 1;
            if example.is_none() {
                let s = sp.decode(g, &mut buf);
                example = Some((sp.set_cols(s).iter().map(|&c| c as usize).collect(), buf.clone()));
            }
        }
    }
    Report { missing, required: req, example }
}

/// Lists up to `limit` tuples of `sp` that `required` keeps and no row of
/// `a` shows, in tuple-index order (interaction set by interaction set), as
/// (columns, symbols). `limit = 0` lists them all. The count agrees with
/// [`verify_space`]'s `missing`.
pub fn missing_tuples(a: &Array, sp: &Space, required: impl Fn(u32) -> bool, limit: usize) -> Vec<(Vec<usize>, Vec<Sym>)> {
    assert_eq!(a.levels(), sp.levels());
    let mut seen = vec![0u64; sp.total().div_ceil(64)];
    for r in 0..a.rows() {
        let row = a.row(r);
        for s in 0..sp.num_sets() {
            let g = sp.index_of(s, row) as usize;
            seen[g >> 6] |= 1u64 << (g & 63);
        }
    }
    let mut out = Vec::new();
    let mut buf = Vec::new();
    for g in 0..sp.total() as u32 {
        if limit != 0 && out.len() == limit {
            break;
        }
        if !required(g) || seen[g as usize >> 6] & (1u64 << (g & 63)) != 0 {
            continue;
        }
        let s = sp.decode(g, &mut buf);
        out.push((sp.set_cols(s).iter().map(|&c| c as usize).collect(), buf.clone()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_missing() {
        // Full factorial 2x2x2 covers strength 3.
        let mut a = Array::uniform(3, 2);
        for x in 0..8u16 {
            a.push_row(&[x >> 2 & 1, x >> 1 & 1, x & 1]);
        }
        assert!(verify_uniform(&a, 3).ok());
        a.remove_row(5);
        let r = verify_uniform(&a, 3);
        assert_eq!(r.missing, 1);
        assert_eq!(r.example, Some((vec![0, 1, 2], vec![1, 0, 1])));
        assert!(verify_uniform(&a, 2).ok());
        let sp = Space::uniform(a.levels(), 3).unwrap();
        assert_eq!(verify_space(&a, &sp, |_| true).missing, 1);
        assert_eq!(verify_space(&a, &sp, |g| g != 5).missing, 0);
        assert_eq!(missing_tuples(&a, &sp, |_| true, 0), vec![(vec![0, 1, 2], vec![1, 0, 1])]);
        assert!(missing_tuples(&a, &sp, |g| g != 5, 0).is_empty());
    }

    #[test]
    fn lists_missing_in_order() {
        // One row of a 2x2x2 space at strength 2 leaves 3 of 4 pairs missing
        // in each of the 3 column pairs.
        let mut a = Array::uniform(3, 2);
        a.push_row(&[0, 0, 0]);
        let sp = Space::uniform(a.levels(), 2).unwrap();
        let all = missing_tuples(&a, &sp, |_| true, 0);
        assert_eq!(all.len() as u64, verify_space(&a, &sp, |_| true).missing);
        assert_eq!(all.len(), 9);
        assert_eq!(all[0], (vec![0, 1], vec![0, 1]));
        assert_eq!(all[3], (vec![0, 2], vec![0, 1]));
        assert_eq!(missing_tuples(&a, &sp, |_| true, 2), all[..2].to_vec());
    }
}
