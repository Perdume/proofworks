//! Applying hunks: git's matching rules, but a hunk must match exactly once.
//!
//! For every hunk, in patch order, the candidate set is computed exactly as
//! `git apply` (2.43, default options) defines a match:
//!
//! * the preimage (context and `-` lines) equals the image bytes line by line;
//! * no matched line was written by an earlier hunk (git's `LINE_PATCHED`);
//! * `match_beginning`: a hunk whose old start is 0, or 1 without
//!   `--unidiff-zero`, must match at line 1;
//! * `match_end`: a hunk without trailing context (and without
//!   `--unidiff-zero`) must end at the end of the file.
//!
//! git then takes the candidate nearest to the stated line. `patchguard`
//! takes it only if it is the only one ([`Selection::Unique`]). So when
//! patchguard accepts, git accepts too and writes the same bytes; the only
//! difference is that patchguard refuses where git would have had to guess.

use alloc::vec;
use alloc::vec::Vec;

use crate::lines::{Interner, split_lines};
use crate::patch::{FilePatch, Hunk, LineKind};

/// How to choose among candidate positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Apply only if exactly one position matches (the patchguard rule).
    Unique,
    /// Apply only if the hunk matches at exactly the position its header
    /// states (used to re-anchor a patch against the file it was made from).
    Exact,
    /// Take the candidate nearest to the stated line, preferring the later
    /// one on a tie: what `git apply` does. For comparison and tests only.
    GitNearest,
}

/// Options for [`apply_hunks`].
#[derive(Clone, Copy, Debug)]
pub struct ApplyOptions {
    /// Candidate selection rule.
    pub selection: Selection,
    /// git's `--unidiff-zero`: do not infer beginning/end anchoring from
    /// missing context. Hunks without context then match everywhere, so
    /// under [`Selection::Unique`] they are refused.
    pub unidiff_zero: bool,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        ApplyOptions { selection: Selection::Unique, unidiff_zero: false }
    }
}

/// Why a hunk was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HunkError {
    /// The hunk matches at more than one place. `lines` are the 1-based
    /// line numbers (in the file as given) where each match starts;
    /// `git_pick` is the one `git apply` would have used.
    Ambiguous {
        /// Start lines of all matches, ascending.
        lines: Vec<usize>,
        /// The match `git apply` would have picked (nearest to the stated line).
        git_pick: usize,
    },
    /// The hunk matches nowhere. `closest` is the best partial match, if any
    /// line of the hunk occurs in the file: (start line, lines that match,
    /// first hunk preimage line that differs, 0-based).
    NotFound {
        /// Best partial alignment: (1-based start line, matching lines, first differing preimage index).
        closest: Option<(usize, usize, usize)>,
    },
    /// [`Selection::Exact`]: the hunk matches, but not where the header says.
    Moved {
        /// Start lines of all matches.
        lines: Vec<usize>,
    },
}

/// A refused hunk, with its position in the patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyError {
    /// 0-based hunk index within the file patch.
    pub hunk: usize,
    /// 1-based line of the hunk header in the patch text.
    pub patch_line: usize,
    /// The hunk's `@@ ... @@` header.
    pub header: alloc::string::String,
    /// What went wrong.
    pub kind: HunkError,
}

/// The outcome of applying one file patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The new file content.
    pub content: Vec<u8>,
    /// For each hunk, the 1-based line (in the file as given) where it matched.
    pub positions: Vec<usize>,
}

/// Apply `hunks` to `target`. All hunks are checked; the first refusal is
/// returned (use [`check_hunks`] to collect every refusal).
pub fn apply_hunks(target: &[u8], hunks: &[Hunk<'_>], opts: &ApplyOptions) -> Result<Applied, ApplyError> {
    let mut errs = Vec::new();
    let r = run(target, hunks, opts, &mut errs, true);
    match r {
        Some(a) => Ok(a),
        None => Err(errs.swap_remove(0)),
    }
}

/// Apply `hunks` to `target`, collecting every refused hunk. Hunks after a
/// refused one are still checked against the image as it stands (the
/// refused hunk is skipped), so the report covers the whole patch.
pub fn check_hunks(target: &[u8], hunks: &[Hunk<'_>], opts: &ApplyOptions) -> Result<Applied, Vec<ApplyError>> {
    let mut errs = Vec::new();
    match run(target, hunks, opts, &mut errs, false) {
        Some(a) if errs.is_empty() => Ok(a),
        _ => Err(errs),
    }
}

/// Apply a whole file patch. `old` is `None` when the file does not exist.
/// Returns `None` content for a deletion.
pub fn apply_file(old: Option<&[u8]>, fp: &FilePatch<'_>, opts: &ApplyOptions) -> Result<Option<Applied>, Vec<ApplyError>> {
    let base = old.unwrap_or(b"");
    let a = check_hunks(base, &fp.hunks, opts)?;
    if fp.is_delete {
        if !a.content.is_empty() {
            return Err(vec![ApplyError {
                hunk: fp.hunks.len().saturating_sub(1),
                patch_line: fp.patch_line,
                header: alloc::string::String::from("(delete)"),
                kind: HunkError::NotFound { closest: None },
            }]);
        }
        return Ok(None);
    }
    Ok(Some(a))
}

struct Image {
    ids: Vec<u32>,
    patched: Vec<bool>,
    /// 1-based line in the original target, 0 for lines written by a hunk.
    origin: Vec<usize>,
}

impl Image {
    /// The 1-based line number to report for image position `q`: the
    /// original line there, or (for written lines and the end of the file)
    /// the position itself.
    fn line_at(&self, q: usize) -> usize {
        match self.origin.get(q) {
            Some(&o) if o > 0 => o,
            _ => q + 1,
        }
    }
}

fn run(target: &[u8], hunks: &[Hunk<'_>], opts: &ApplyOptions, errs: &mut Vec<ApplyError>, stop_early: bool) -> Option<Applied> {
    let tlines = split_lines(target);
    let mut it = Interner::new(tlines.len() + 16);
    let ids = it.intern_all(&tlines);
    let n0 = ids.len();
    let mut img = Image { patched: vec![false; n0], origin: (1..=n0).collect(), ids };
    // Occurrence counts in the original target: an upper bound for the
    // unpatched lines at any later point (rarity heuristic only).
    let mut count: Vec<u32> = vec![0; it.len()];
    for &x in &img.ids {
        count[x as usize] += 1;
    }
    let mut positions = Vec::with_capacity(hunks.len());
    for (hi, h) in hunks.iter().enumerate() {
        let pre: Vec<u32> = h.preimage().map(|l| it.intern(l)).collect();
        let post: Vec<u32> = h.postimage().map(|l| it.intern(l)).collect();
        if count.len() < it.len() {
            count.resize(it.len(), 0);
        }
        let mb = h.old_start == 0 || (h.old_start == 1 && !opts.unidiff_zero);
        let me = !opts.unidiff_zero && h.trailing == 0;
        let cands = candidates(&img, &pre, mb, me, &count);
        let pos = if h.new_start > 0 { h.new_start - 1 } else { 0 };
        let pick = match opts.selection {
            Selection::Unique => {
                if cands.len() == 1 {
                    Ok(cands[0])
                } else if cands.is_empty() {
                    Err(HunkError::NotFound { closest: closest(&img, &pre, pos) })
                } else {
                    let g = git_nearest(&cands, pos, img.ids.len());
                    Err(HunkError::Ambiguous { lines: cands.iter().map(|&q| img.line_at(q)).collect(), git_pick: img.line_at(g) })
                }
            }
            Selection::GitNearest => {
                if cands.is_empty() {
                    Err(HunkError::NotFound { closest: closest(&img, &pre, pos) })
                } else {
                    Ok(git_nearest(&cands, pos, img.ids.len()))
                }
            }
            Selection::Exact => {
                let want = exact_position(&img, h);
                match want {
                    Some(q) if cands.contains(&q) => Ok(q),
                    _ if cands.is_empty() => Err(HunkError::NotFound { closest: closest(&img, &pre, pos) }),
                    _ => Err(HunkError::Moved { lines: cands.iter().map(|&q| img.line_at(q)).collect() }),
                }
            }
        };
        match pick {
            Ok(q) => {
                positions.push(img.line_at(q));
                let m = pre.len();
                img.ids.splice(q..q + m, post.iter().copied());
                img.patched.splice(q..q + m, core::iter::repeat_n(true, post.len()));
                img.origin.splice(q..q + m, core::iter::repeat_n(0, post.len()));
            }
            Err(kind) => {
                errs.push(ApplyError { hunk: hi, patch_line: h.patch_line, header: h.header(), kind });
                if stop_early {
                    return None;
                }
                positions.push(0);
            }
        }
    }
    let mut content = Vec::with_capacity(target.len() + 64);
    for &x in &img.ids {
        content.extend_from_slice(it.lines[x as usize]);
    }
    Some(Applied { content, positions })
}

/// Where [`Selection::Exact`] requires the hunk: at the original line its
/// header names (`old_start`), as an index into the current image.
fn exact_position(img: &Image, h: &Hunk<'_>) -> Option<usize> {
    let has_pre = h.lines.iter().any(|(k, _)| *k != LineKind::Add);
    if has_pre {
        img.origin.iter().position(|&o| o == h.old_start)
    } else if h.old_start == 0 {
        Some(0)
    } else {
        img.origin.iter().position(|&o| o == h.old_start).map(|i| i + 1)
    }
}

fn matches_at(img: &Image, pre: &[u32], q: usize) -> bool {
    if q + pre.len() > img.ids.len() {
        return false;
    }
    (0..pre.len()).all(|i| !img.patched[q + i] && img.ids[q + i] == pre[i])
}

/// All positions where `pre` matches under git's rules.
fn candidates(img: &Image, pre: &[u32], mb: bool, me: bool, count: &[u32]) -> Vec<usize> {
    let n = img.ids.len();
    let m = pre.len();
    if m > n {
        return Vec::new();
    }
    if mb {
        // git: current_lno must be 0; with match_end the preimage must also reach the end.
        if (!me || m == n) && matches_at(img, pre, 0) {
            return vec![0];
        }
        return Vec::new();
    }
    if me {
        let q = n - m;
        return if matches_at(img, pre, q) { vec![q] } else { Vec::new() };
    }
    if m == 0 {
        return (0..=n).collect();
    }
    // Scan for the rarest preimage line.
    let (j, &rare) = pre.iter().enumerate().min_by_key(|&(_, &x)| count.get(x as usize).copied().unwrap_or(0)).unwrap();
    if count.get(rare as usize).copied().unwrap_or(0) == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for p in j..n - (m - 1 - j) {
        if img.ids[p] == rare && matches_at(img, pre, p - j) {
            out.push(p - j);
        }
    }
    out
}

/// git's `find_pos` search order from `pos`: pos, pos+1, pos-1, pos+2, ...
fn git_nearest(cands: &[usize], pos: usize, n: usize) -> usize {
    let pos = pos.min(n);
    *cands.iter().min_by_key(|&&q| if q >= pos { 2 * (q - pos) } else { 2 * (pos - q) + 1 }).unwrap()
}

/// Best partial alignment of `pre` in the image, for diagnostics.
fn closest(img: &Image, pre: &[u32], pos: usize) -> Option<(usize, usize, usize)> {
    let n = img.ids.len();
    let m = pre.len();
    if m == 0 || n == 0 {
        return None;
    }
    // Score every alignment q in [-(m-1), n) by the number of equal lines.
    let mut score = vec![0u32; n + m];
    let mut index: alloc::collections::BTreeMap<u32, Vec<usize>> = alloc::collections::BTreeMap::new();
    for (p, &x) in img.ids.iter().enumerate() {
        if !img.patched[p] {
            index.entry(x).or_default().push(p);
        }
    }
    for (j, x) in pre.iter().enumerate() {
        if let Some(ps) = index.get(x) {
            if ps.len() > 512 {
                continue;
            }
            for &p in ps {
                score[p + m - 1 - j] += 1;
            }
        }
    }
    let mut best: Option<(u32, usize, usize)> = None; // (score, distance, shifted q)
    for (s, &v) in score.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let q = s as isize - (m as isize - 1);
        let d = (q - pos as isize).unsigned_abs();
        if best.is_none_or(|(bv, bd, _)| v > bv || (v == bv && d < bd)) {
            best = Some((v, d, s));
        }
    }
    let (v, _, s) = best?;
    let q = s as isize - (m as isize - 1);
    let first_diff = (0..m)
        .find(|&j| {
            let p = q + j as isize;
            p < 0 || p as usize >= n || img.ids[p as usize] != pre[j] || img.patched[p as usize]
        })
        .unwrap_or(m);
    let start_line = if q < 0 { 1 } else { img.origin.get(q as usize).copied().filter(|&o| o > 0).unwrap_or(q as usize + 1) };
    Some((start_line, v as usize, first_diff))
}
