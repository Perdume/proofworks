//! Old revisions: what an incremental save took out of the text.

use crate::pdf::{BBox, Finding, FindingKind, Tier};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

/// The kind of one [`Opcode`], as `difflib` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpTag {
    /// `a[i1..i2] == b[j1..j2]`.
    Equal,
    /// `a[i1..i2]` became `b[j1..j2]`.
    Replace,
    /// `a[i1..i2]` was removed.
    Delete,
    /// `b[j1..j2]` was added.
    Insert,
}

/// One step from `a` to `b`, in char indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opcode {
    /// What happened.
    pub tag: OpTag,
    /// Start in `a`.
    pub i1: usize,
    /// End in `a`.
    pub i2: usize,
    /// Start in `b`.
    pub j1: usize,
    /// End in `b`.
    pub j2: usize,
}

/// `difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()` over
/// the chars of `a` and `b`, the same steps in the same order (the gate
/// compares them with CPython's).
pub fn char_opcodes(a: &str, b: &str) -> Vec<Opcode> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    opcodes(&a, &b)
}

fn opcodes(a: &[char], b: &[char]) -> Vec<Opcode> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (ai, bj, size) in matching_blocks(a, b) {
        let tag = if i < ai && j < bj {
            Some(OpTag::Replace)
        } else if i < ai {
            Some(OpTag::Delete)
        } else if j < bj {
            Some(OpTag::Insert)
        } else {
            None
        };
        if let Some(tag) = tag {
            out.push(Opcode {
                tag,
                i1: i,
                i2: ai,
                j1: j,
                j2: bj,
            });
        }
        i = ai + size;
        j = bj + size;
        if size > 0 {
            out.push(Opcode {
                tag: OpTag::Equal,
                i1: ai,
                i2: i,
                j1: bj,
                j2: j,
            });
        }
    }
    out
}

/// `get_matching_blocks()`, adjacent blocks joined, ending with `(la, lb, 0)`.
fn matching_blocks(a: &[char], b: &[char]) -> Vec<(usize, usize, usize)> {
    let mut b2j: BTreeMap<char, Vec<usize>> = BTreeMap::new();
    for (j, &c) in b.iter().enumerate() {
        b2j.entry(c).or_default().push(j);
    }
    // j2len as CPython keeps it (a dict per row), here two arrays and the
    // list of entries set, so clearing a row costs what filling it did
    let mut cur = vec![0usize; b.len() + 1];
    let mut next = vec![0usize; b.len() + 1];
    let mut cur_set: Vec<usize> = Vec::new();
    let mut next_set: Vec<usize> = Vec::new();
    let mut longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut bi, mut bj, mut bs) = (alo, blo, 0usize);
        for &k in &cur_set {
            cur[k] = 0;
        }
        cur_set.clear();
        for i in alo..ahi {
            if let Some(js) = b2j.get(&a[i]) {
                for &j in js {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    // newj2len[j] = j2len.get(j-1, 0) + 1, keyed j+1 here
                    let k = cur[j] + 1;
                    next[j + 1] = k;
                    next_set.push(j + 1);
                    if k > bs {
                        bi = i + 1 - k;
                        bj = j + 1 - k;
                        bs = k;
                    }
                }
            }
            for &k in &cur_set {
                cur[k] = 0;
            }
            cur_set.clear();
            core::mem::swap(&mut cur, &mut next);
            core::mem::swap(&mut cur_set, &mut next_set);
        }
        // no junk: CPython's extension loops can still grow the match only
        // through equal neighbours, which the table already counted
        while bi > alo && bj > blo && a[bi - 1] == b[bj - 1] {
            bi -= 1;
            bj -= 1;
            bs += 1;
        }
        while bi + bs < ahi && bj + bs < bhi && a[bi + bs] == b[bj + bs] {
            bs += 1;
        }
        (bi, bj, bs)
    };
    let mut queue = vec![(0usize, a.len(), 0usize, b.len())];
    let mut blocks = Vec::new();
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort_unstable();
    let mut out = Vec::with_capacity(blocks.len() + 1);
    let (mut i1, mut j1, mut k1) = (0, 0, 0);
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                out.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
    }
    if k1 > 0 {
        out.push((i1, j1, k1));
    }
    out.push((a.len(), b.len(), 0));
    out
}

/// Python's `str.isspace()`: Unicode White_Space plus the four information
/// separators U+001C..U+001F.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Byte ranges of `old` that the later text `new` no longer has: the
/// `delete` and `replace` steps of [`char_opcodes`] whose old side holds
/// more than white space. Only positions: the caller decides what to show
/// (the bundle classifies the range with kpii and shows the kind, never the
/// text). Split the file into revisions first (pdfpages' `revisions`; the
/// first part of a linearized file is not a revision) and give each earlier
/// revision's text against the last one's.
pub fn revision_diff(old: &str, new: &str) -> Vec<Range<usize>> {
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    // char index -> byte offset
    let mut at: Vec<usize> = old.char_indices().map(|(i, _)| i).collect();
    at.push(old.len());
    opcodes(&a, &b)
        .into_iter()
        .filter(|o| {
            matches!(o.tag, OpTag::Delete | OpTag::Replace)
                && a[o.i1..o.i2].iter().any(|&c| !py_space(c))
        })
        .map(|o| at[o.i1]..at[o.i2])
        .collect()
}

/// [`revision_diff`] as one finding: how many non-space chars an earlier
/// revision had that the last one does not (`None` when nothing).
pub fn old_revision_finding(old: &str, new: &str) -> Option<Finding> {
    let n: usize = revision_diff(old, new)
        .into_iter()
        .map(|r| old[r].chars().filter(|&c| !py_space(c)).count())
        .sum();
    (n > 0).then_some(Finding {
        kind: FindingKind::OldRevision,
        tier: Tier::Sure,
        at: BBox::ZERO,
        glyphs: n as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn difflib_examples() {
        // from the difflib documentation
        let ops = char_opcodes("qabxcd", "abycdf");
        let t: Vec<(OpTag, usize, usize, usize, usize)> = ops
            .iter()
            .map(|o| (o.tag, o.i1, o.i2, o.j1, o.j2))
            .collect();
        assert_eq!(
            t,
            [
                (OpTag::Delete, 0, 1, 0, 0),
                (OpTag::Equal, 1, 3, 0, 2),
                (OpTag::Replace, 3, 4, 2, 3),
                (OpTag::Equal, 4, 6, 3, 5),
                (OpTag::Insert, 6, 6, 5, 6)
            ]
        );
        assert_eq!(
            revision_diff("RRN: 900101-1234567", "RRN: 900101-"),
            [12..19]
        );
        assert_eq!(revision_diff("a b", "ab"), []);
        assert_eq!(revision_diff("가나다", "가다"), [3..6]);
        assert_eq!(
            old_revision_finding("RRN: 900101-1234567", "RRN: 900101-").map(|f| f.glyphs),
            Some(7)
        );
        assert!(char_opcodes("", "").is_empty());
    }
}
