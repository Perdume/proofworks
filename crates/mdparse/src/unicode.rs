//! Character classes used by the parser: Unicode whitespace and punctuation (CommonMark
//! 0.31.2 §2.1), case folding for link labels, and the CJK classes of the CJK-friendly
//! emphasis amendment.

use alloc::vec::Vec;

use crate::tables::casefold::CASE_FOLD;
use crate::tables::cjk::CJK;
use crate::tables::punct::{PUNCT, SYMBOL};

/// Unicode whitespace: Zs, tab, line feed, form feed, carriage return.
#[inline]
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\x0C' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

#[inline]
fn in_ranges(table: &[(u32, u32)], c: u32) -> bool {
    // Binary search for the last range starting at or before c.
    let mut lo = 0usize;
    let mut hi = table.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if table[mid].0 <= c {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo > 0 && c <= table[lo - 1].1
}

/// Unicode punctuation: ASCII punctuation, or General_Category P* or S*.
#[inline]
pub(crate) fn is_punct(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_punctuation() } else { in_ranges(&PUNCT, c as u32) }
}

/// ASCII punctuation or General_Category P* (not S*): what cmark-gfm's autolinker calls
/// punctuation when it checks host names (`http://🍄.ga` is a link).
#[inline]
pub(crate) fn is_punct_p(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_punctuation() } else { in_ranges(&PUNCT, c as u32) && !in_ranges(&SYMBOL, c as u32) }
}

/// A CJK character in the sense of the CJK-friendly amendment.
#[inline]
pub(crate) fn is_cjk(c: char) -> bool {
    (c as u32) >= 0x1100 && in_ranges(&CJK, c as u32)
}

/// Non-emoji general-use variation selector (U+FE00..U+FE0E).
#[inline]
pub(crate) fn is_svs(c: char) -> bool {
    ('\u{FE00}'..='\u{FE0E}').contains(&c)
}

/// Ideographic variation selector (U+E0100..U+E01EF).
#[inline]
pub(crate) fn is_ivs(c: char) -> bool {
    ('\u{E0100}'..='\u{E01EF}').contains(&c)
}

/// Full Unicode case folding of UTF-8 bytes, appended to `out`.
pub(crate) fn case_fold_into(out: &mut Vec<u8>, s: &[u8]) {
    let text = core::str::from_utf8(s).unwrap_or("");
    for c in text.chars() {
        if c.is_ascii() {
            out.push((c as u8).to_ascii_lowercase());
            continue;
        }
        let cp = c as u32;
        match CASE_FOLD.binary_search_by_key(&cp, |e| e.0) {
            Ok(i) => out.extend_from_slice(CASE_FOLD[i].1.as_bytes()),
            Err(_) => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
        }
    }
}

/// The character ending at byte `end` of `s` (exclusive), if any.
#[inline]
pub(crate) fn char_before(s: &[u8], end: usize) -> Option<(char, usize)> {
    if end == 0 {
        return None;
    }
    let mut start = end - 1;
    while start > 0 && (s[start] & 0xC0) == 0x80 && end - start < 4 {
        start -= 1;
    }
    let c = core::str::from_utf8(&s[start..end]).ok()?.chars().next()?;
    Some((c, start))
}

/// The character starting at byte `pos` of `s`, if any.
#[inline]
pub(crate) fn char_at(s: &[u8], pos: usize) -> Option<char> {
    let b = *s.get(pos)?;
    if b < 0x80 {
        return Some(b as char);
    }
    let len = if b >= 0xF0 {
        4
    } else if b >= 0xE0 {
        3
    } else {
        2
    };
    let end = (pos + len).min(s.len());
    core::str::from_utf8(&s[pos..end]).ok()?.chars().next()
}
