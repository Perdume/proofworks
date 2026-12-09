//! Diff generation with unique two-sided anchors.
//!
//! [`diff_hunks`] computes a line diff and cuts it into hunks the way
//! `diff -u`/`git diff` do (changes closer than `2 * context` lines share a
//! hunk). With [`DiffOptions::unique`] set, the context of each hunk is then
//! widened until it is anchored on both sides:
//!
//! * left: the leading context plus the first removed line occurs exactly
//!   once in the old file (for a pure insertion, the leading context alone);
//! * right: the last removed line plus the trailing context occurs exactly
//!   once (for a pure insertion, the trailing context alone).
//!
//! A side that reaches the start or end of the file counts as anchored,
//! because git only lets such a hunk match at that boundary. Two-sided
//! anchors are what make a patch safe when the file is later rearranged: an
//! occurrence of the hunk that is glued together at one point from two
//! different places in the file must contain one of the two anchors whole,
//! and an anchor occurs only at its own place (`THEOREMS.md`, theorem 3).
//! A hunk that is merely unique as a whole is not enough: its only
//! distinguishing line may be the next function's header, and moving that
//! function next to an identical copy recreates the hunk there.
//!
//! Widening never breaks uniqueness: if a window occurs once, a window that
//! contains it at a fixed offset occurs at most once. So each side's minimal
//! context is found by binary search, and merged hunks stay anchored.
//!
//! Context is asymmetric only in one direction. GNU patch reads a hunk with
//! less trailing than leading context as "must match at the end of the
//! file" (`locate_hunk` in patch.c; it then applies it only with fuzz), so
//! trailing context is padded up to the leading context. Less leading than
//! trailing context is fine for GNU patch and git alike. The output applies
//! with `git apply` and GNU patch as well as with patchguard.

use alloc::vec;
use alloc::vec::Vec;

use crate::lines::{Interner, split_lines};
use crate::myers::{Change, diff};

/// Options for [`diff_hunks`] and [`unified_diff`].
#[derive(Clone, Copy, Debug)]
pub struct DiffOptions {
    /// Minimum context lines on each side (git and GNU diff use 3).
    pub context: usize,
    /// Widen context until every hunk is unique in the old file.
    pub unique: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        DiffOptions { context: 3, unique: true }
    }
}

/// A generated hunk, as line ranges into the old and new files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenHunk {
    /// Old window `old.0..old.1` (0-based, end exclusive), context included.
    pub old: (usize, usize),
    /// New window `new.0..new.1`.
    pub new: (usize, usize),
    /// Context lines used on each side before boundary truncation.
    pub context: usize,
    /// Both anchors hold (see [`GenHunk::anchors`]). False only when the
    /// lines from the change to the end of the file also occur earlier in
    /// the file, so no amount of trailing context is unique.
    pub anchored: bool,
    changes: Vec<Change>,
}

impl GenHunk {
    /// Context lines before the first change.
    pub fn leading(&self) -> usize {
        self.changes[0].a0 - self.old.0
    }
    /// Context lines after the last change.
    pub fn trailing(&self) -> usize {
        self.old.1 - self.changes[self.changes.len() - 1].a1
    }

    /// The changes inside the hunk, as (old line range, new line range).
    pub fn changes(&self) -> impl Iterator<Item = (core::ops::Range<usize>, core::ops::Range<usize>)> + '_ {
        self.changes.iter().map(|c| (c.a0..c.a1, c.b0..c.b1))
    }

    /// The two anchors, as old-line ranges: leading context plus the first
    /// removed line, and the last removed line plus trailing context. In a
    /// unique hunk the left one occurs exactly once in the old file or starts
    /// at line 1 (git then only matches the hunk at line 1), and the right
    /// one occurs exactly once or the hunk has no trailing context (git then
    /// only matches it at the end of the file).
    pub fn anchors(&self) -> (core::ops::Range<usize>, core::ops::Range<usize>) {
        let (first, last) = (self.changes[0], self.changes[self.changes.len() - 1]);
        let d0 = (first.a1 - first.a0).min(1);
        let d1 = (last.a1 - last.a0).min(1);
        (self.old.0..first.a0 + d0, last.a1 - d1..self.old.1)
    }
}

struct Index {
    ids: Vec<u32>,
    occ: Vec<Vec<u32>>,
}

impl Index {
    fn new(ids: Vec<u32>, nids: usize) -> Self {
        let mut occ = vec![Vec::new(); nids];
        for (p, &x) in ids.iter().enumerate() {
            occ[x as usize].push(p as u32);
        }
        Index { ids, occ }
    }

    /// Number of places where old[s..e] occurs, by content alone (stops at 2).
    fn occurrences(&self, s: usize, e: usize) -> usize {
        let n = self.ids.len();
        let m = e - s;
        if m == 0 {
            return 2;
        }
        let w = &self.ids[s..e];
        let (j, _) = w.iter().enumerate().min_by_key(|&(_, &x)| self.occ[x as usize].len()).unwrap();
        let mut found = 0;
        for &p in &self.occ[w[j] as usize] {
            let p = p as usize;
            if p < j || p - j + m > n {
                continue;
            }
            let q = p - j;
            if self.ids[q..q + m] == *w {
                found += 1;
                if found == 2 {
                    break;
                }
            }
        }
        found
    }

    /// Number of places where old[s..e] matches as a hunk under git's rules
    /// (stops at 2). `trailing_zero`: the hunk has no trailing context.
    fn count(&self, s: usize, e: usize, trailing_zero: bool) -> usize {
        if s == 0 || trailing_zero || e == s {
            // match_beginning / match_end: one possible position, its own.
            return 1;
        }
        self.occurrences(s, e)
    }
}

fn window(chs: &[Change], k: usize, n: usize) -> (usize, usize) {
    (chs[0].a0.saturating_sub(k), (chs[chs.len() - 1].a1 + k).min(n))
}

fn make(chs: Vec<Change>, k: usize, n: usize) -> GenHunk {
    let (s, e) = window(&chs, k, n);
    let first = chs[0];
    let last = chs[chs.len() - 1];
    let ns = first.b0 - (first.a0 - s);
    let ne = last.b1 + (e - last.a1);
    GenHunk { old: (s, e), new: (ns, ne), context: k, anchored: false, changes: chs }
}

/// Hunks turning `old` into `new`.
pub fn diff_hunks(old: &[u8], new: &[u8], opts: &DiffOptions) -> Vec<GenHunk> {
    let a = split_lines(old);
    let b = split_lines(new);
    let mut it = Interner::new(a.len() + b.len());
    let ia = it.intern_all(&a);
    let ib = it.intern_all(&b);
    hunks_from_ids(ia, &ib, it.len(), opts)
}

fn hunks_from_ids(ia: Vec<u32>, ib: &[u32], nids: usize, opts: &DiffOptions) -> Vec<GenHunk> {
    let n = ia.len();
    let changes = diff(&ia, ib, nids);
    if changes.is_empty() {
        return Vec::new();
    }
    // Without context, a pure insertion has an empty preimage, which git
    // anchors by line number alone; unique mode needs at least one line.
    let c = if opts.unique { opts.context.max(1) } else { opts.context };
    // Standard grouping: a gap of at most 2c unchanged lines joins two changes.
    let mut groups: Vec<Vec<Change>> = Vec::new();
    for ch in changes {
        match groups.last_mut() {
            Some(g) if ch.a0 - g[g.len() - 1].a1 <= 2 * c => g.push(ch),
            _ => groups.push(vec![ch]),
        }
    }
    if !opts.unique {
        return groups.into_iter().map(|g| make(g, c, n)).collect();
    }
    let idx = Index::new(ia, nids);
    let mut out: Vec<GenHunk> = Vec::new();
    for g in groups {
        let (first, last) = (g[0], g[g.len() - 1]);
        let (c0, c1) = (first.a0, last.a1);
        // Two-sided anchor. Left: the leading context plus the first removed
        // line must occur once in the old file. Right: the last removed line
        // plus the trailing context must occur once. (For a pure insertion
        // the context on that side alone.) A side that reaches the file
        // boundary is satisfied: git anchors such hunks to that boundary.
        let d0 = (first.a1 - first.a0).min(1);
        let d1 = (last.a1 - last.a0).min(1);
        let left = |k: usize| k >= c0 || idx.occurrences(c0 - k, c0 + d0) == 1;
        let right = |k: usize| c1 == n || idx.occurrences(c1 - d1, (c1 + k).min(n)) == 1;
        let kl = min_k(c, c0.max(c), &left);
        // The right side can be impossible: the file's tail from the change
        // on may also occur earlier. Then take all of it and say so.
        let rmax = (n - c1).max(c);
        let anchored = right(rmax);
        let kr = if anchored { min_k(c, rmax, &right) } else { rmax };
        // GNU patch reads less trailing than leading context as "must match
        // at the end of the file", so trailing is padded up to leading.
        let h = GenHunk { old: (c0 - kl.min(c0), (c1 + kl.max(kr)).min(n)), new: (0, 0), context: kl.max(kr), anchored, changes: g };
        push_merged(&mut out, h, n);
    }
    for h in &mut out {
        let (first, last) = (h.changes[0], h.changes[h.changes.len() - 1]);
        h.new = (first.b0 - (first.a0 - h.old.0), last.b1 + (h.old.1 - last.a1));
    }
    debug_assert!(out.iter().all(|h| idx.count(h.old.0, h.old.1, h.trailing() == 0) == 1));
    out
}

/// Append `h`, merging it into earlier hunks whose windows meet it. A merged
/// hunk keeps the first part's leading and the last part's trailing context
/// (so both anchors stay), with trailing padded to at least leading.
fn push_merged(out: &mut Vec<GenHunk>, mut h: GenHunk, n: usize) {
    while let Some(prev) = out.last() {
        if prev.old.1 < h.old.0 {
            break;
        }
        let prev = out.pop().unwrap();
        let lead = prev.leading();
        let s = prev.old.0;
        let mut chs = prev.changes;
        chs.extend(h.changes);
        let c1 = chs[chs.len() - 1].a1;
        let e = h.old.1.max((c1 + lead).min(n));
        h = GenHunk { old: (s, e), new: (0, 0), context: prev.context.max(h.context), anchored: h.anchored, changes: chs };
    }
    out.push(h);
}

/// Smallest k in lo..=hi with ok(k), given ok is monotone and ok(hi) holds.
fn min_k(lo: usize, hi: usize, ok: &dyn Fn(usize) -> bool) -> usize {
    if ok(lo) {
        return lo;
    }
    // Exponential probe, then binary search; `a` fails, `b` holds.
    let (mut a, mut b) = (lo, lo + 1);
    while b < hi && !ok(b) {
        a = b;
        b = (lo + 2 * (b - lo)).min(hi);
    }
    let mut b = b.min(hi);
    while b - a > 1 {
        let mid = a + (b - a) / 2;
        if ok(mid) {
            b = mid;
        } else {
            a = mid;
        }
    }
    b
}

/// A complete unified diff with `--- old_label` / `+++ new_label` headers
/// (pass `/dev/null` for a created or deleted file). Empty if the inputs
/// are equal.
pub fn unified_diff(old: &[u8], new: &[u8], old_label: &[u8], new_label: &[u8], opts: &DiffOptions) -> Vec<u8> {
    let hunks = diff_hunks(old, new, opts);
    let mut out = Vec::new();
    if hunks.is_empty() {
        return out;
    }
    out.extend_from_slice(b"--- ");
    out.extend_from_slice(old_label);
    out.extend_from_slice(b"\n+++ ");
    out.extend_from_slice(new_label);
    out.push(b'\n');
    write_hunks(&mut out, old, new, &hunks);
    out
}

/// Append the hunk text (`@@` headers and bodies) of `hunks`.
pub fn write_hunks(out: &mut Vec<u8>, old: &[u8], new: &[u8], hunks: &[GenHunk]) {
    let a = split_lines(old);
    let b = split_lines(new);
    for h in hunks {
        let (s, e) = h.old;
        let (ns, ne) = h.new;
        let mut head = alloc::string::String::from("@@ -");
        range(&mut head, s, e - s);
        head.push_str(" +");
        range(&mut head, ns, ne - ns);
        head.push_str(" @@\n");
        out.extend_from_slice(head.as_bytes());
        let mut i = s;
        for ch in &h.changes {
            for l in &a[i..ch.a0] {
                line(out, b' ', l);
            }
            for l in &a[ch.a0..ch.a1] {
                line(out, b'-', l);
            }
            for l in &b[ch.b0..ch.b1] {
                line(out, b'+', l);
            }
            i = ch.a1;
        }
        for l in &a[i..e] {
            line(out, b' ', l);
        }
    }
}

fn range(s: &mut alloc::string::String, start0: usize, len: usize) {
    use core::fmt::Write as _;
    match len {
        0 => {
            let _ = write!(s, "{start0},0");
        }
        1 => {
            let _ = write!(s, "{}", start0 + 1);
        }
        _ => {
            let _ = write!(s, "{},{}", start0 + 1, len);
        }
    }
}

fn line(out: &mut Vec<u8>, tag: u8, l: &[u8]) {
    out.push(tag);
    out.extend_from_slice(l);
    if l.last() != Some(&b'\n') {
        out.extend_from_slice(b"\n\\ No newline at end of file\n");
    }
}

/// How many places in `old` each hunk of `hunks` matches (2 means "two or
/// more"), under git's rules. A patch is safe to apply after drift only if
/// every count is 1.
pub fn match_counts(old: &[u8], hunks: &[GenHunk]) -> Vec<usize> {
    let a = split_lines(old);
    let mut it = Interner::new(a.len());
    let ia = it.intern_all(&a);
    let idx = Index::new(ia, it.len());
    hunks.iter().map(|h| idx.count(h.old.0, h.old.1, h.trailing() == 0)).collect()
}
