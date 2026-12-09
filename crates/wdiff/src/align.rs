//! Alignment of two sequences of interned ids: common prefix and suffix, patience anchors
//! (ids that occur once on each side, longest increasing run), recursion into the gaps, and
//! Myers' O(ND) algorithm in linear space for gaps without such anchors. Every subproblem is
//! on an explicit stack (no recursion, so deep inputs cannot overflow a wasm stack), and two
//! work budgets keep pathological inputs near linear: past them a gap is left unmatched,
//! which is still a correct diff, only a coarser one.

use alloc::vec;
use alloc::vec::Vec;

/// Largest edit distance (half of it, per direction) the middle-snake search explores in one
/// subproblem before giving up on it.
const D_CAP: isize = 4096;
/// Total Myers work (diagonal steps plus snake steps) of one aligner.
const MYERS_BUDGET: i64 = 60_000_000;

pub(crate) struct Aligner {
    cnt_a: Vec<u32>,
    cnt_b: Vec<u32>,
    pos_b: Vec<u32>,
    vf: Vec<isize>,
    vb: Vec<isize>,
    myers_budget: i64,
}

/// Indices of a longest strictly increasing subsequence of `v`, in order.
fn lis(v: &[u32]) -> Vec<usize> {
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

impl Aligner {
    /// An aligner for ids below `n_ids`.
    pub fn new(n_ids: usize) -> Aligner {
        Aligner {
            cnt_a: vec![0; n_ids],
            cnt_b: vec![0; n_ids],
            pos_b: vec![0; n_ids],
            vf: Vec::new(),
            vb: Vec::new(),
            myers_budget: MYERS_BUDGET,
        }
    }

    /// Pairs `(i, j)` with `a[i] == b[j]`, strictly increasing in both, sorted.
    pub fn align(&mut self, a: &[u32], b: &[u32]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut patience_budget: i64 = 32 * (a.len() + b.len()) as i64 + 100_000;
        let mut stack = vec![(0usize, a.len(), 0usize, b.len())];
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
            if patience_budget > 0 {
                patience_budget -= (ahi - alo + bhi - blo) as i64;
                let anchors = self.anchors(a, b, alo, ahi, blo, bhi);
                if !anchors.is_empty() {
                    let (mut pa, mut pb) = (alo, blo);
                    for &(i, j) in &anchors {
                        out.push((i, j));
                        stack.push((pa, i as usize, pb, j as usize));
                        pa = i as usize + 1;
                        pb = j as usize + 1;
                    }
                    stack.push((pa, ahi, pb, bhi));
                    continue;
                }
            }
            self.myers(a, b, alo, ahi, blo, bhi, &mut out);
        }
        out.sort_unstable();
        out
    }

    /// Ids that occur exactly once in `a[alo..ahi]` and once in `b[blo..bhi]`, as pairs, the
    /// longest run of them increasing on both sides.
    fn anchors(&mut self, a: &[u32], b: &[u32], alo: usize, ahi: usize, blo: usize, bhi: usize) -> Vec<(u32, u32)> {
        for &k in &a[alo..ahi] {
            self.cnt_a[k as usize] += 1;
        }
        for (j, &k) in b[blo..bhi].iter().enumerate() {
            self.cnt_b[k as usize] += 1;
            self.pos_b[k as usize] = (blo + j) as u32;
        }
        let mut cand: Vec<(u32, u32)> = Vec::new();
        for (i, &k) in a[alo..ahi].iter().enumerate() {
            let k = k as usize;
            if self.cnt_a[k] == 1 && self.cnt_b[k] == 1 {
                cand.push(((alo + i) as u32, self.pos_b[k]));
            }
        }
        for &k in &a[alo..ahi] {
            self.cnt_a[k as usize] = 0;
        }
        for &k in &b[blo..bhi] {
            self.cnt_b[k as usize] = 0;
        }
        if cand.is_empty() {
            return cand;
        }
        let js: Vec<u32> = cand.iter().map(|p| p.1).collect();
        lis(&js).into_iter().map(|k| cand[k]).collect()
    }

    /// Myers' diff of `a[alo..ahi]` and `b[blo..bhi]` (divide and conquer on the middle snake,
    /// explicit stack). Pushes the matched pairs, unsorted.
    #[allow(clippy::too_many_arguments)]
    fn myers(
        &mut self,
        a: &[u32],
        b: &[u32],
        alo: usize,
        ahi: usize,
        blo: usize,
        bhi: usize,
        out: &mut Vec<(u32, u32)>,
    ) {
        let mut stack = vec![(alo, ahi, blo, bhi)];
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
            if let Some((x, y)) = self.middle_snake(&a[alo..ahi], &b[blo..bhi]) {
                let whole = (x == 0 && y == 0) || (x == ahi - alo && y == bhi - blo);
                if !whole {
                    stack.push((alo, alo + x, blo, blo + y));
                    stack.push((alo + x, ahi, blo + y, bhi));
                }
            }
        }
    }

    /// The start of the middle snake of an optimal path through `a` × `b` (no common prefix or
    /// suffix), or None when the distance is beyond the cap or the budget is spent.
    fn middle_snake(&mut self, a: &[u32], b: &[u32]) -> Option<(usize, usize)> {
        let n = a.len() as isize;
        let m = b.len() as isize;
        let delta = n - m;
        let odd = delta & 1 != 0;
        let cap = ((n + m + 1) / 2).min(D_CAP);
        let off = cap + 1;
        let w = (2 * cap + 3) as usize;
        self.vf.clear();
        self.vf.resize(w, 0);
        self.vb.clear();
        self.vb.resize(w, 0);
        let vf = &mut self.vf;
        let vb = &mut self.vb;
        for d in 0..=cap {
            if self.myers_budget <= 0 {
                return None;
            }
            let mut steps: i64 = 2 * d as i64 + 2;
            let mut k = -d;
            while k <= d {
                let mut x = if k == -d || (k != d && vf[(off + k - 1) as usize] < vf[(off + k + 1) as usize]) {
                    vf[(off + k + 1) as usize]
                } else {
                    vf[(off + k - 1) as usize] + 1
                };
                let mut y = x - k;
                let (x0, y0) = (x, y);
                while x < n && y < m && a[x as usize] == b[y as usize] {
                    x += 1;
                    y += 1;
                }
                steps += (x - x0) as i64;
                vf[(off + k) as usize] = x;
                if odd && (k - delta).abs() < d && x + vb[(off + delta - k) as usize] >= n {
                    return Some((x0 as usize, y0 as usize));
                }
                k += 2;
            }
            let mut k = -d;
            while k <= d {
                let mut x = if k == -d || (k != d && vb[(off + k - 1) as usize] < vb[(off + k + 1) as usize]) {
                    vb[(off + k + 1) as usize]
                } else {
                    vb[(off + k - 1) as usize] + 1
                };
                let mut y = x - k;
                let x0 = x;
                while x < n && y < m && a[(n - 1 - x) as usize] == b[(m - 1 - y) as usize] {
                    x += 1;
                    y += 1;
                }
                steps += (x - x0) as i64;
                vb[(off + k) as usize] = x;
                if !odd && (k - delta).abs() <= d && x + vf[(off + delta - k) as usize] >= n {
                    return Some(((n - x) as usize, (m - y) as usize));
                }
                k += 2;
            }
            self.myers_budget -= steps;
        }
        None
    }
}

/// Removes matches that only fragment a change (after the "semantic cleanup" of
/// diff-match-patch, but stricter): a run of matched items is dropped when its weight is at most
/// half the larger side of the change before it and of the change after it, so two separate
/// edits with a short word between them stay two. Runs that hold an item for
/// which `hard` is true (a paragraph break) are kept. `pairs` must be sorted and increasing on
/// both sides; `na`, `nb` are the sequence lengths; weights are per item. One pass with a stack:
/// dropping a run merges the changes around it, and the run before is checked again.
pub(crate) fn cleanup(
    pairs: &mut Vec<(u32, u32)>,
    na: usize,
    nb: usize,
    wa: &dyn Fn(usize) -> u64,
    wb: &dyn Fn(usize) -> u64,
    hard: &dyn Fn(usize) -> bool,
) {
    if pairs.is_empty() {
        return;
    }
    struct Run {
        p0: usize,
        p1: usize,
        wa: u64,
        wb: u64,
        hard: bool,
        before: (u64, u64),
    }
    let sum =
        |a0: usize, a1: usize, b0: usize, b1: usize| -> (u64, u64) { ((a0..a1).map(wa).sum(), (b0..b1).map(wb).sum()) };
    let mut kept: Vec<Run> = Vec::new();
    let mut dropped = false;
    let (mut ea, mut eb) = (0usize, 0usize);
    let mut k = 0;
    let mut change: (u64, u64) = (0, 0);
    while k <= pairs.len() {
        // The change before the next run (or after the last one).
        let (i, j) = if k < pairs.len() { (pairs[k].0 as usize, pairs[k].1 as usize) } else { (na, nb) };
        let c = sum(ea, i, eb, j);
        change.0 += c.0;
        change.1 += c.1;
        // `change` is now the change after the run on top of the stack: drop runs while they
        // only fragment it.
        while let Some(t) = kept.last() {
            let pre = t.before;
            let post = change;
            if !t.hard
                && pre.0 + pre.1 > 0
                && post.0 + post.1 > 0
                && 2 * t.wa <= pre.0.max(pre.1)
                && 2 * t.wa <= post.0.max(post.1)
            {
                change = (pre.0 + t.wa + post.0, pre.1 + t.wb + post.1);
                kept.pop();
                dropped = true;
            } else {
                break;
            }
        }
        if k == pairs.len() {
            break;
        }
        let mut e = k + 1;
        while e < pairs.len() && pairs[e].0 == pairs[e - 1].0 + 1 && pairs[e].1 == pairs[e - 1].1 + 1 {
            e += 1;
        }
        let (mut w1, mut w2, mut h) = (0, 0, false);
        for p in &pairs[k..e] {
            w1 += wa(p.0 as usize);
            w2 += wb(p.1 as usize);
            h |= hard(p.0 as usize);
        }
        kept.push(Run { p0: k, p1: e, wa: w1, wb: w2, hard: h, before: change });
        change = (0, 0);
        ea = pairs[e - 1].0 as usize + 1;
        eb = pairs[e - 1].1 as usize + 1;
        k = e;
    }
    if !dropped {
        return;
    }
    let mut out = Vec::with_capacity(pairs.len());
    for r in &kept {
        out.extend_from_slice(&pairs[r.p0..r.p1]);
    }
    *pairs = out;
}
