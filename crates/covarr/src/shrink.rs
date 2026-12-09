//! Shrinking an existing test table without losing coverage.
//!
//! [`subset`] keeps original rows only: it picks a subset of the rows that
//! still covers every required t-way tuple the whole table covers (greedy
//! set cover with lazy gains, then a pass that drops any row whose tuples
//! are all covered by the others). Use it when rows carry something the
//! tool cannot regenerate, such as expected results. The other way to
//! shrink, which may rewrite cells, is the row-deleting reducer
//! ([`crate::engine::reduce`]) started from the table.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;

use crate::array::Array;
use crate::space::Space;

/// Indices (ascending) of rows of `a` that cover every tuple `g` of `sp`
/// with `required(g)` that `a` covers. Deterministic: ties go to the lower
/// row index.
pub fn subset(a: &Array, sp: &Space, required: impl Fn(u32) -> bool) -> Vec<usize> {
    let n = a.rows();
    let words = sp.total().div_ceil(64);
    // Each set has its own index range, so a row's tuples are distinct.
    let tuples = |r: usize, out: &mut Vec<u32>| {
        out.clear();
        let row = a.row(r);
        for s in 0..sp.num_sets() {
            let g = sp.index_of(s, row);
            if required(g) {
                out.push(g);
            }
        }
    };
    let mut done = vec![0u64; words];
    let is_set = |b: &[u64], g: u32| b[g as usize >> 6] >> (g & 63) & 1 == 1;
    let mut buf = Vec::new();
    // Lazy greedy: a row's gain only falls as rows are chosen, so a popped
    // row whose recomputed gain still beats the next bound is the best one.
    let mut heap = BinaryHeap::new();
    for r in 0..n {
        tuples(r, &mut buf);
        heap.push((buf.len(), core::cmp::Reverse(r)));
    }
    let mut chosen = Vec::new();
    while let Some((bound, core::cmp::Reverse(r))) = heap.pop() {
        if bound == 0 {
            break;
        }
        tuples(r, &mut buf);
        let gain = buf.iter().filter(|&&g| !is_set(&done, g)).count();
        if heap.peek().is_some_and(|&(b, core::cmp::Reverse(r2))| (gain, core::cmp::Reverse(r)) < (b, core::cmp::Reverse(r2))) {
            heap.push((gain, core::cmp::Reverse(r)));
            continue;
        }
        if gain == 0 {
            break;
        }
        for &g in &buf {
            done[g as usize >> 6] |= 1 << (g & 63);
        }
        chosen.push(r);
    }
    // Drop rows the others make redundant, last chosen (smallest gain) first.
    let mut count = vec![0u32; sp.total()];
    for &r in &chosen {
        tuples(r, &mut buf);
        for &g in &buf {
            count[g as usize] += 1;
        }
    }
    let mut keep = vec![true; chosen.len()];
    for i in (0..chosen.len()).rev() {
        tuples(chosen[i], &mut buf);
        if buf.iter().all(|&g| count[g as usize] > 1) {
            for &g in &buf {
                count[g as usize] -= 1;
            }
            keep[i] = false;
        }
    }
    let mut out: Vec<usize> = chosen.iter().zip(&keep).filter(|&(_, &k)| k).map(|(&r, _)| r).collect();
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::Sym;
    use crate::verify::{verify_space, verify_uniform};

    #[test]
    fn full_factorial_shrinks_to_a_pairwise_subset() {
        // 3^4 = 81 rows; some 9-row subset is an orthogonal array, and the
        // greedy subset must stay pairwise-complete and far below 81.
        let mut a = Array::uniform(4, 3);
        for x in 0..81u16 {
            a.push_row(&[x / 27 % 3, x / 9 % 3, x / 3 % 3, x % 3]);
        }
        let sp = Space::uniform(a.levels(), 2).unwrap();
        let keep = subset(&a, &sp, |_| true);
        let rows: Vec<Vec<Sym>> = keep.iter().map(|&r| a.row(r).to_vec()).collect();
        let b = Array::from_rows(a.levels().to_vec(), &rows);
        assert!(verify_uniform(&b, 2).ok());
        assert!(b.rows() <= 15, "{} rows", b.rows());
        assert!(keep.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn keeps_what_an_incomplete_table_covers() {
        let mut a = Array::uniform(3, 2);
        for r in [[0, 0, 0], [0, 0, 0], [1, 1, 0], [0, 1, 1], [1, 1, 0]] {
            a.push_row(&r);
        }
        let sp = Space::uniform(a.levels(), 2).unwrap();
        let before = verify_space(&a, &sp, |_| true).missing;
        let keep = subset(&a, &sp, |_| true);
        assert_eq!(keep, vec![0, 2, 3]);
        let rows: Vec<Vec<Sym>> = keep.iter().map(|&r| a.row(r).to_vec()).collect();
        let b = Array::from_rows(a.levels().to_vec(), &rows);
        assert_eq!(verify_space(&b, &sp, |_| true).missing, before);
    }
}
