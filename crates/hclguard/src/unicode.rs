//! UTF-8 and Unicode property helpers matching the Go code paths that
//! hashicorp/hcl relies on.

use crate::tables_grapheme::GRAPHEME_JOIN;
use crate::tables_ident_rl::{ID_CONTINUE_IDX, ID_CONTINUE_PAT, ID_START_IDX, ID_START_PAT};

fn in_ranges(t: &[(u32, u32)], cp: u32) -> bool {
    t.binary_search_by(|&(lo, hi)| {
        if hi < cp {
            core::cmp::Ordering::Less
        } else if lo > cp {
            core::cmp::Ordering::Greater
        } else {
            core::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

type Pat = (u8, [(u8, u8); 4]);

/// Calls `f(len)` for every alternative of a Ragel byte class matching at `p`.
fn class_match(pat: &[Pat], idx: &[(u16, u16); 256], d: &[u8], p: usize, mut f: impl FnMut(usize)) {
    let Some(&lead) = d.get(p) else { return };
    let (a, b) = idx[lead as usize];
    'alt: for &(n, ref r) in &pat[a as usize..b as usize] {
        let n = n as usize;
        if p + n > d.len() {
            continue;
        }
        for i in 1..n {
            let c = d[p + i];
            if c < r[i].0 || c > r[i].1 {
                continue 'alt;
            }
        }
        f(n);
    }
}

/// Length of the longest Ragel `Ident = (ID_Start | '_') (ID_Continue | '-')*`
/// match at `p`, or 0. The byte classes come verbatim from hashicorp/hcl's
/// `unicode_derived.rl`, whose ranges admit some malformed UTF-8; the match is
/// computed as an NFA over byte positions so that every segmentation counts.
pub(crate) fn ident_len(d: &[u8], p: usize) -> usize {
    // bit i of `ahead` marks position q + i as reachable
    let mut ahead: u32 = 0;
    if d.get(p) == Some(&b'_') {
        ahead |= 1 << 1;
    }
    class_match(&ID_START_PAT, &ID_START_IDX, d, p, |n| ahead |= 1 << n);
    let mut q = p;
    let mut best = 0;
    while ahead != 0 {
        ahead >>= 1;
        q += 1;
        if ahead & 1 != 0 {
            best = q - p;
            if d.get(q) == Some(&b'-') {
                ahead |= 1 << 1;
            }
            class_match(&ID_CONTINUE_PAT, &ID_CONTINUE_IDX, d, q, |n| {
                ahead |= 1 << n
            });
        }
    }
    best
}

/// Grapheme cluster continuation after a non-control base (GCB Extend, ZWJ,
/// SpacingMark in go-textseg v15).
pub(crate) fn joins_grapheme(cp: u32) -> bool {
    in_ranges(&GRAPHEME_JOIN, cp)
}

/// Go `unicode.IsSpace`.
pub(crate) fn is_go_space(cp: u32) -> bool {
    matches!(
        cp,
        0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    )
}

/// Whitespace whose grapheme cluster never absorbs following marks (GCB
/// Control, CR, LF).
pub(crate) fn is_control_space(cp: u32) -> bool {
    matches!(cp, 0x09..=0x0D | 0x85 | 0x2028 | 0x2029)
}

/// Length of the Ragel `AnyUTF8` sequence at `p` (structure only: lead byte
/// and continuation bytes, no range checks), or 0.
pub(crate) fn utf8_seq_len(d: &[u8], p: usize) -> usize {
    let Some(&b) = d.get(p) else { return 0 };
    let n = match b {
        0x00..=0x7F => return 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => return 0,
    };
    if p + n > d.len() {
        return 0;
    }
    if d[p + 1..p + n].iter().all(|&c| (0x80..=0xBF).contains(&c)) {
        n
    } else {
        0
    }
}

/// Decode one well-formed UTF-8 scalar value at `p` (shortest form, no
/// surrogates, at most U+10FFFF).
pub(crate) fn decode_strict(d: &[u8], p: usize) -> Option<(u32, usize)> {
    let b0 = *d.get(p)? as u32;
    if b0 < 0x80 {
        return Some((b0, 1));
    }
    let n = utf8_seq_len(d, p);
    if n == 0 {
        return None;
    }
    let mut cp = match n {
        2 => b0 & 0x1F,
        3 => b0 & 0x0F,
        _ => b0 & 0x07,
    };
    for i in 1..n {
        cp = (cp << 6) | (d[p + i] as u32 & 0x3F);
    }
    let ok = match n {
        2 => cp >= 0x80,
        3 => cp >= 0x800 && !(0xD800..=0xDFFF).contains(&cp),
        _ => (0x10000..=0x10FFFF).contains(&cp),
    };
    if ok { Some((cp, n)) } else { None }
}

/// Decode the last scalar value of `s` (Go `utf8.DecodeLastRune` restricted to
/// valid input; `None` where Go would return `RuneError`).
pub(crate) fn decode_last(s: &[u8]) -> Option<(u32, usize)> {
    let end = s.len();
    for back in 1..=4.min(end) {
        let start = end - back;
        if s[start] & 0xC0 != 0x80 {
            return match decode_strict(s, start) {
                Some((cp, n)) if n == back => Some((cp, n)),
                _ => None,
            };
        }
    }
    None
}
