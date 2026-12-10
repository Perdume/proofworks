//! Lower bounds on the number of rows of a `(1̄, t)`- or `(1, t)`-locating array.
//!
//! **Counting bound.** Each row covers exactly one interaction of every column
//! tuple, so the row sets of all `m` interactions have total size `N * T`
//! (`T` = number of `t`-column tuples). In a `(1̄, t)` array they are `m`
//! distinct non-empty subsets of the `N` rows; the smallest possible total of
//! `m` distinct non-empty subsets takes all `C(N,1)` singletons, then all
//! `C(N,2)` pairs, and so on. So `N` is feasible only if that smallest total is
//! at most `N * T`. For `(1, t)` one row set may be empty.
//!
//! **Tuple bound.** The interactions of one tuple have disjoint non-empty row
//! sets in a `(1̄, t)` array, so `N >= v_1 * ... * v_t` for every tuple.
//!
//! Neither bound needs a search; `research/locarr/RESULTS.md` compares them with
//! the bounds of the published tables.

use crate::interact::{Tuples, binom};

/// Smallest possible total size of `m` distinct subsets of an `n`-set, taking the
/// empty set first when `allow_empty`. `None` if there are fewer than `m` subsets.
pub fn min_total(n: usize, m: u128, allow_empty: bool) -> Option<u128> {
    let mut left = m;
    let mut total: u128 = 0;
    let start = if allow_empty { 0 } else { 1 };
    for s in start..=n {
        if left == 0 {
            break;
        }
        let avail = binom(n, s);
        let take = avail.min(left);
        total = total.saturating_add(take.saturating_mul(s as u128));
        left -= take;
    }
    if left > 0 { None } else { Some(total) }
}

/// Is `n` rows ruled out by the counting bound?
pub fn counting_feasible(n: usize, levels: &[u8], t: usize, bar: bool) -> bool {
    let tu = Tuples::new(levels, t);
    let m = tu.interactions() as u128;
    match min_total(n, m, !bar) {
        None => false,
        Some(tot) => tot <= (n as u128) * (tu.count() as u128),
    }
}

/// Largest product of `t` symbol counts (a `(1̄, t)` array needs that many rows).
pub fn tuple_bound(levels: &[u8], t: usize) -> usize {
    let mut v: alloc::vec::Vec<usize> = levels.iter().map(|&x| x as usize).collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.iter().take(t).product()
}

/// The best of the counting and tuple bounds for a `(1̄, t)` (`bar`) or `(1, t)` array.
pub fn lower_bound(levels: &[u8], t: usize, bar: bool) -> usize {
    let tb = tuple_bound(levels, t);
    let mut n = if bar { tb } else { tb.saturating_sub(1) }.max(1);
    while !counting_feasible(n, levels, t, bar) {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_pairwise_bounds() {
        // exact values of Konishi et al. (2019) for v = 2, k = 3..12 are 6,7,8,9,10,11,11,11,11,12;
        // the bounds must never exceed them
        let exact = [6, 7, 8, 9, 10, 11, 11, 11, 11, 12];
        for (i, &e) in exact.iter().enumerate() {
            let k = i + 3;
            let lb = lower_bound(&alloc::vec![2u8; k], 2, true);
            assert!(lb <= e, "k={k}: bound {lb} > exact {e}");
        }
        // k = 12: counting alone rules out 11 rows
        assert_eq!(lower_bound(&[2u8; 12], 2, true), 12);
        assert_eq!(lower_bound(&[2u8; 15], 2, true), 13);
        assert_eq!(lower_bound(&[2u8; 19], 2, true), 14);
    }

    #[test]
    fn min_total_small() {
        assert_eq!(min_total(3, 7, false), Some(12));
        assert_eq!(min_total(3, 8, false), None);
        assert_eq!(min_total(3, 8, true), Some(12));
    }
}
