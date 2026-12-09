//! Sequence alignment of row ids: common prefix and suffix, patience anchors (ids that occur
//! once on each side, longest increasing run), recursion into the gaps, and for gaps
//! without such anchors an exact LCS table when small or a greedy monotone match when big.

use alloc::vec;
use alloc::vec::Vec;

/// Largest gap (rows of a times rows of b) solved with an exact LCS table.
const DP_LIMIT: usize = 1 << 21;
const NONE: u32 = u32::MAX;

/// Indices of a longest strictly increasing subsequence of `v`, in order.
pub(crate) fn lis(v: &[u32]) -> Vec<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; v.len()];
    for (k, &x) in v.iter().enumerate() {
        let pos = tails.partition_point(|&t| v[t] < x);
        if pos > 0 {
            prev[k] = tails[pos - 1];
        }
        if pos == tails.len() {
            tails.push(k);
        } else {
            tails[pos] = k;
        }
    }
    let mut out = Vec::with_capacity(tails.len());
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        out.push(k);
        k = prev[k];
    }
    out.reverse();
    out
}

/// Indices of a longest run of `pairs` (sorted by `.0`) that also increases in `.1`. Of the
/// two runs found scanning forward and backward (they differ only where several runs are
/// longest), the one whose pairs sit closer to the diagonal (smaller sum of |i - j|): when
/// one row moved, it is the row that travelled that is left out, not its neighbours.
pub(crate) fn lis_pairs(pairs: &[(u32, u32)]) -> Vec<usize> {
    let js: Vec<u32> = pairs.iter().map(|p| p.1).collect();
    let fwd = lis(&js);
    let rev: Vec<u32> = js.iter().rev().map(|&j| u32::MAX - j).collect();
    let mut bwd: Vec<usize> = lis(&rev).into_iter().map(|k| js.len() - 1 - k).collect();
    bwd.reverse();
    let cost = |ks: &[usize]| -> u64 {
        ks.iter().map(|&k| (i64::from(pairs[k].0) - i64::from(pairs[k].1)).unsigned_abs()).sum()
    };
    if cost(&bwd) < cost(&fwd) { bwd } else { fwd }
}

/// Pairs `(i, j)` with `a[i] == b[j]`, increasing in both, sorted. Ids are `< n_ids`.
pub(crate) fn align(a: &[u32], b: &[u32], n_ids: usize) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut cnt_a = vec![0u32; n_ids];
    let mut cnt_b = vec![0u32; n_ids];
    let mut pos_b = vec![0u32; n_ids];
    // Total patience work allowed before every remaining gap goes greedy: keeps pathological
    // inputs (deep recursion with one anchor per level) near linear.
    let mut budget = 64usize.saturating_mul(a.len() + b.len()).saturating_add(4096);
    let mut stack = vec![(0usize, a.len(), 0usize, b.len())];
    let mut uniq: Vec<(u32, u32)> = Vec::new();
    while let Some((mut alo, mut ahi, mut blo, mut bhi)) = stack.pop() {
        while alo < ahi && blo < bhi && a[alo] == b[blo] {
            out.push((alo as u32, blo as u32));
            alo += 1;
            blo += 1;
        }
        while alo < ahi && blo < bhi && a[ahi - 1] == b[bhi - 1] {
            ahi -= 1;
            bhi -= 1;
            out.push((ahi as u32, bhi as u32));
        }
        if alo == ahi || blo == bhi {
            continue;
        }
        let (n, m) = (ahi - alo, bhi - blo);
        if budget < n + m {
            greedy(a, b, (alo, ahi), (blo, bhi), n_ids, &mut out);
            continue;
        }
        budget -= n + m;
        for &x in &a[alo..ahi] {
            cnt_a[x as usize] += 1;
        }
        for (j, &x) in b.iter().enumerate().take(bhi).skip(blo) {
            cnt_b[x as usize] += 1;
            pos_b[x as usize] = j as u32;
        }
        uniq.clear();
        for (i, &x) in a.iter().enumerate().take(ahi).skip(alo) {
            let x = x as usize;
            if cnt_a[x] == 1 && cnt_b[x] == 1 {
                uniq.push((i as u32, pos_b[x]));
            }
        }
        for &x in &a[alo..ahi] {
            cnt_a[x as usize] = 0;
        }
        for &x in &b[blo..bhi] {
            cnt_b[x as usize] = 0;
        }
        if uniq.is_empty() {
            if n.saturating_mul(m) <= DP_LIMIT {
                lcs(a, b, (alo, ahi), (blo, bhi), &mut out);
            } else {
                greedy(a, b, (alo, ahi), (blo, bhi), n_ids, &mut out);
            }
            continue;
        }
        let (mut pa, mut pb) = (alo, blo);
        for k in lis_pairs(&uniq) {
            let (i, j) = (uniq[k].0 as usize, uniq[k].1 as usize);
            stack.push((pa, i, pb, j));
            out.push((i as u32, j as u32));
            pa = i + 1;
            pb = j + 1;
        }
        stack.push((pa, ahi, pb, bhi));
    }
    out.sort_unstable();
    out
}

/// Exact longest common subsequence of a small gap.
fn lcs(a: &[u32], b: &[u32], (alo, ahi): (usize, usize), (blo, bhi): (usize, usize), out: &mut Vec<(u32, u32)>) {
    let (n, m) = (ahi - alo, bhi - blo);
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[alo + i] == b[blo + j] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[alo + i] == b[blo + j] {
            out.push(((alo + i) as u32, (blo + j) as u32));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Each row of b takes the next unused equal row of a after the last match: linear, valid,
/// not always longest. Only for big gaps with no row unique on both sides.
fn greedy(
    a: &[u32],
    b: &[u32],
    (alo, ahi): (usize, usize),
    (blo, bhi): (usize, usize),
    n_ids: usize,
    out: &mut Vec<(u32, u32)>,
) {
    let mut head = vec![NONE; n_ids];
    let mut next = vec![NONE; ahi - alo];
    for i in (alo..ahi).rev() {
        let x = a[i] as usize;
        next[i - alo] = head[x];
        head[x] = i as u32;
    }
    let mut floor = alo;
    for (j, &x) in b.iter().enumerate().take(bhi).skip(blo) {
        let x = x as usize;
        let mut p = head[x];
        while p != NONE && (p as usize) < floor {
            p = next[p as usize - alo];
        }
        if p == NONE {
            head[x] = NONE;
            continue;
        }
        out.push((p, j as u32));
        floor = p as usize + 1;
        head[x] = next[p as usize - alo];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(a: &[u32], b: &[u32]) -> usize {
        let n = a.iter().chain(b).map(|&x| x as usize + 1).max().unwrap_or(0);
        let m = align(a, b, n);
        for w in m.windows(2) {
            assert!(w[0].0 < w[1].0 && w[0].1 < w[1].1);
        }
        for &(i, j) in &m {
            assert_eq!(a[i as usize], b[j as usize]);
        }
        m.len()
    }

    #[test]
    fn small() {
        let v = [3, 1, 2, 5, 4, 6];
        let l = lis(&v);
        assert_eq!(l.len(), 4);
        assert!(l.windows(2).all(|w| w[0] < w[1] && v[w[0]] < v[w[1]]));
        assert_eq!(check(&[1, 2, 3, 4, 5], &[1, 2, 9, 4, 5]), 4);
        assert_eq!(check(&[1, 1, 1, 2], &[1, 1, 2, 2]), 3);
        assert_eq!(check(&[5, 4, 3, 2, 1], &[1, 2, 3, 4, 5]), 1);
        // One row moved up: the moved row is left out, not the rows it jumped over.
        assert_eq!(align(&[0, 1, 2, 3, 4], &[0, 3, 1, 2, 4], 5), [(0, 0), (1, 2), (2, 3), (4, 4)]);
        assert_eq!(align(&[0, 1, 2, 3, 4], &[0, 2, 3, 1, 4], 5), [(0, 0), (2, 1), (3, 2), (4, 4)]);
        assert_eq!(check(&[], &[1]), 0);
        assert_eq!(check(&[7, 7, 7, 7], &[7, 7]), 2);
    }

    #[test]
    fn greedy_valid() {
        let a: Vec<u32> = (0..5000).map(|i| i % 7).collect();
        let b: Vec<u32> = (0..5000).map(|i| (i * 3) % 7).collect();
        let mut out = Vec::new();
        greedy(&a, &b, (0, a.len()), (0, b.len()), 7, &mut out);
        for w in out.windows(2) {
            assert!(w[0].0 < w[1].0 && w[0].1 < w[1].1);
        }
        assert!(out.len() > 1000, "{}", out.len());
    }
}
