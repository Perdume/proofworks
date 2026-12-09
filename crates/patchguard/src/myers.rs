//! Line diff: Myers' O(ND) algorithm with the linear-space middle snake.
//!
//! Before the search, lines that occur on only one side are set aside: they
//! can never be part of a common subsequence, so removing them keeps the
//! result optimal and makes very different files cheap. A cost cap (as in
//! git's xdiff) bounds the work on pathological inputs; past it the split is
//! taken at the furthest-reaching point, which still yields a valid diff.

use alloc::vec;
use alloc::vec::Vec;

/// One change: old lines `a0..a1` are replaced by new lines `b0..b1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub a0: usize,
    pub a1: usize,
    pub b0: usize,
    pub b1: usize,
}

/// Changes that turn `a` into `b`, in order, non-adjacent.
pub(crate) fn diff(a: &[u32], b: &[u32], nids: usize) -> Vec<Change> {
    let matches = lcs(a, b, nids);
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for &(x, y) in matches.iter().chain(core::iter::once(&(a.len(), b.len()))) {
        if x > i || y > j {
            out.push(Change { a0: i, a1: x, b0: j, b1: y });
        }
        i = x + 1;
        j = y + 1;
    }
    out
}

/// Matched index pairs of a longest common subsequence, sorted.
fn lcs(a: &[u32], b: &[u32], nids: usize) -> Vec<(usize, usize)> {
    // Keep only lines present on both sides.
    let mut in_a = vec![false; nids];
    let mut in_b = vec![false; nids];
    for &x in a {
        in_a[x as usize] = true;
    }
    for &y in b {
        in_b[y as usize] = true;
    }
    let ia: Vec<usize> = (0..a.len()).filter(|&i| in_b[a[i] as usize]).collect();
    let ib: Vec<usize> = (0..b.len()).filter(|&j| in_a[b[j] as usize]).collect();
    let ra: Vec<u32> = ia.iter().map(|&i| a[i]).collect();
    let rb: Vec<u32> = ib.iter().map(|&j| b[j]).collect();

    let mut matches = Vec::new();
    let mut stack = vec![(0usize, ra.len(), 0usize, rb.len())];
    let mut vf = Vec::new();
    let mut vb = Vec::new();
    while let Some((mut a0, mut a1, mut b0, mut b1)) = stack.pop() {
        while a0 < a1 && b0 < b1 && ra[a0] == rb[b0] {
            matches.push((a0, b0));
            a0 += 1;
            b0 += 1;
        }
        while a0 < a1 && b0 < b1 && ra[a1 - 1] == rb[b1 - 1] {
            matches.push((a1 - 1, b1 - 1));
            a1 -= 1;
            b1 -= 1;
        }
        if a0 == a1 || b0 == b1 {
            continue;
        }
        let (x, y) = bisect(&ra[a0..a1], &rb[b0..b1], &mut vf, &mut vb);
        stack.push((a0 + x, a1, b0 + y, b1));
        stack.push((a0, a0 + x, b0, b0 + y));
    }
    matches.sort_unstable();
    matches.into_iter().map(|(x, y)| (ia[x], ib[y])).collect()
}

/// Find a split point (x, y) with 0 < x + y < n + m on an optimal path.
/// Inputs have no common prefix or suffix and are both non-empty.
fn bisect(a: &[u32], b: &[u32], v1: &mut Vec<isize>, v2: &mut Vec<isize>) -> (usize, usize) {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let max_d = (n + m + 1) / 2;
    let off = max_d + 1;
    let vlen = (2 * max_d + 3) as usize;
    v1.clear();
    v1.resize(vlen, -1);
    v2.clear();
    v2.resize(vlen, -1);
    v1[(off + 1) as usize] = 0;
    v2[(off + 1) as usize] = 0;
    let delta = n - m;
    let front = delta & 1 != 0;
    let (mut k1s, mut k1e, mut k2s, mut k2e) = (0isize, 0isize, 0isize, 0isize);
    // Cost cap in the spirit of xdiff's mxcost.
    let cap = {
        let mut s = 1isize;
        while s * s < n + m {
            s += 1;
        }
        s.max(1024)
    };
    for d in 0..max_d {
        if d > cap {
            break;
        }
        let mut k1 = -d + k1s;
        while k1 <= d - k1e {
            let k1o = (off + k1) as usize;
            let mut x1 = if k1 == -d || (k1 != d && v1[k1o - 1] < v1[k1o + 1]) { v1[k1o + 1] } else { v1[k1o - 1] + 1 };
            let mut y1 = x1 - k1;
            while x1 < n && y1 < m && a[x1 as usize] == b[y1 as usize] {
                x1 += 1;
                y1 += 1;
            }
            v1[k1o] = x1;
            if x1 > n {
                k1e += 2;
            } else if y1 > m {
                k1s += 2;
            } else if front {
                let k2o = off + delta - k1;
                if k2o >= 0 && (k2o as usize) < vlen && v2[k2o as usize] != -1 {
                    let x2 = n - v2[k2o as usize];
                    if x1 >= x2 {
                        return (x1 as usize, y1 as usize);
                    }
                }
            }
            k1 += 2;
        }
        let mut k2 = -d + k2s;
        while k2 <= d - k2e {
            let k2o = (off + k2) as usize;
            let mut x2 = if k2 == -d || (k2 != d && v2[k2o - 1] < v2[k2o + 1]) { v2[k2o + 1] } else { v2[k2o - 1] + 1 };
            let mut y2 = x2 - k2;
            while x2 < n && y2 < m && a[(n - x2 - 1) as usize] == b[(m - y2 - 1) as usize] {
                x2 += 1;
                y2 += 1;
            }
            v2[k2o] = x2;
            if x2 > n {
                k2e += 2;
            } else if y2 > m {
                k2s += 2;
            } else if !front {
                let k1o = off + delta - k2;
                if k1o >= 0 && (k1o as usize) < vlen && v1[k1o as usize] != -1 {
                    let x1 = v1[k1o as usize];
                    let y1 = off + x1 - k1o;
                    if x1 >= n - x2 {
                        return (x1 as usize, y1 as usize);
                    }
                }
            }
            k2 += 2;
        }
    }
    // Too expensive (or no overlap found): split at the furthest forward point.
    let mut best = (0isize, 0isize);
    for k in -max_d..=max_d {
        let ko = (off + k) as usize;
        if ko < vlen && v1[ko] >= 0 {
            let x = v1[ko].min(n);
            let y = (x - k).clamp(0, m);
            if x + y > best.0 + best.1 && x + y < n + m {
                best = (x, y);
            }
        }
    }
    if best.0 + best.1 == 0 {
        // Make progress: peel one line off `a` (a deletion).
        return (1, 0);
    }
    (best.0 as usize, best.1 as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(s: &str) -> Vec<u32> {
        s.bytes().map(|c| (c - b'a') as u32).collect()
    }

    fn check(a: &str, b: &str) -> usize {
        let (x, y) = (ids(a), ids(b));
        let ch = diff(&x, &y, 26);
        // Rebuild b from a and the changes.
        let mut out = Vec::new();
        let mut i = 0;
        for c in &ch {
            out.extend_from_slice(&x[i..c.a0]);
            out.extend_from_slice(&y[c.b0..c.b1]);
            i = c.a1;
        }
        out.extend_from_slice(&x[i..]);
        assert_eq!(out, y, "{a} -> {b}");
        ch.iter().map(|c| (c.a1 - c.a0) + (c.b1 - c.b0)).sum()
    }

    fn lcs_len(a: &[u8], b: &[u8]) -> usize {
        let mut t = vec![vec![0usize; b.len() + 1]; a.len() + 1];
        for i in 0..a.len() {
            for j in 0..b.len() {
                t[i + 1][j + 1] = if a[i] == b[j] { t[i][j] + 1 } else { t[i][j + 1].max(t[i + 1][j]) };
            }
        }
        t[a.len()][b.len()]
    }

    #[test]
    fn minimal_on_all_small_pairs() {
        // Every pair of strings over {a,b,c} up to length 5: valid and minimal.
        let mut words = vec![alloc::string::String::new()];
        let mut frontier = words.clone();
        for _ in 0..5 {
            let mut next = Vec::new();
            for w in &frontier {
                for c in ['a', 'b', 'c'] {
                    let mut v = w.clone();
                    v.push(c);
                    next.push(v);
                }
            }
            words.extend(next.iter().cloned());
            frontier = next;
        }
        for a in &words {
            for b in &words {
                let cost = check(a, b);
                let l = lcs_len(a.as_bytes(), b.as_bytes());
                assert_eq!(cost, a.len() + b.len() - 2 * l, "{a} -> {b}");
            }
        }
    }
}
