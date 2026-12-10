//! Normalization with a map back to the original text.
//!
//! normalized = keep_letters_and_digits(NFC(lowercase(fold_width(text))))
//!
//! Every normalized character remembers the byte range of the original characters it came
//! from (a character composed from several originals covers all of them), so a range of the
//! normalized text maps back to the text the person wrote, spaces and punctuation included.

use crate::tables::{ALNUM, CCC, COMPOSE, DECOMP, DECOMP_DATA, LOWER};
use alloc::vec::Vec;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const S_COUNT: u32 = L_COUNT * V_COUNT * T_COUNT;

fn is_syllable(c: u32) -> bool {
    (S_BASE..S_BASE + S_COUNT).contains(&c)
}

/// Ranges with no combining mark (checked against the table by a unit test): Hangul jamo,
/// CJK, and Hangul syllables.
const NO_CCC: [(u32, u32); 3] = [(0x1100, 0x1200), (0x3100, 0xA66F), (0xAC00, 0xD7A4)];

/// Ranges with no lowercase mapping (checked against the table by a unit test).
const NO_LOWER: [(u32, u32); 2] = [(0x2E00, 0xA640), (0xAC00, 0xFF21)];

pub(crate) fn ccc(c: u32) -> u8 {
    if c < 0x300 || NO_CCC.iter().any(|&(s, e)| (s..e).contains(&c)) {
        return 0;
    }
    match CCC.binary_search_by_key(&c, |&(cp, _)| cp) {
        Ok(i) => CCC[i].1,
        Err(_) => 0,
    }
}

/// Pushes the full canonical decomposition of `c`. Hangul syllables stay whole: nothing
/// composes with their leading consonant, and a trailing consonant after an LV syllable is
/// composed arithmetically, so decomposing and recomposing them changes nothing.
fn decompose_into(c: u32, s: u32, e: u32, out: &mut Vec<(u32, u32, u32)>) {
    if c < 0xC0 || is_syllable(c) {
        out.push((c, s, e));
        return;
    }
    match DECOMP.binary_search_by_key(&c, |&(cp, _, _)| cp) {
        Ok(i) => {
            let (_, start, len) = DECOMP[i];
            for &d in &DECOMP_DATA[start as usize..start as usize + len as usize] {
                out.push((d, s, e));
            }
        }
        Err(_) => out.push((c, s, e)),
    }
}

fn compose(a: u32, b: u32) -> Option<u32> {
    if b < 0x300 || is_syllable(b) {
        return None;
    }
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return Some(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if is_syllable(a) && (a - S_BASE) % T_COUNT == 0 && (T_BASE + 1..T_BASE + T_COUNT).contains(&b) {
        return Some(a + (b - T_BASE));
    }
    COMPOSE.binary_search_by(|&(x, y, _)| (x, y).cmp(&(a, b))).ok().map(|i| COMPOSE[i].2)
}

/// Whether Python's `str.isalnum` accepts `c` (Unicode 15.1): letters (L*) and characters with
/// a numeric value.
pub(crate) fn is_alnum(c: u32) -> bool {
    if c < 0x80 {
        return (c as u8).is_ascii_alphanumeric();
    }
    if is_syllable(c) {
        return true;
    }
    let i = ALNUM.partition_point(|&(first, _)| first <= c);
    i > 0 && c <= ALNUM[i - 1].1
}

/// Full-width ASCII (U+FF01..U+FF5E) to ASCII, the ideographic space to a space.
pub(crate) fn fold_width(c: u32) -> u32 {
    match c {
        0xFF01..=0xFF5E => c - 0xFEE0,
        0x3000 => 0x20,
        _ => c,
    }
}

/// Calls `f` with the lowercase of `c` (one character, or two for U+0130).
fn lower(c: u32, mut f: impl FnMut(u32)) {
    if c < 0x80 {
        f((c as u8).to_ascii_lowercase() as u32);
        return;
    }
    if NO_LOWER.iter().any(|&(s, e)| (s..e).contains(&c)) {
        f(c);
        return;
    }
    if c == 0x130 {
        f('i' as u32);
        f(0x307);
        return;
    }
    match LOWER.binary_search_by_key(&c, |&(cp, _)| cp) {
        Ok(i) => f(LOWER[i].1),
        Err(_) => f(c),
    }
}

/// The normalized text of one document and where each character came from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Normalized {
    pub chars: Vec<char>,
    /// Byte range in the original text of each normalized character.
    pub src: Vec<(u32, u32)>,
}

pub(crate) fn normalize(text: &str, fold_case: bool, fold_width_on: bool) -> Normalized {
    let mut d: Vec<(u32, u32, u32)> = Vec::with_capacity(text.len() / 2 + 4);
    for (off, ch) in text.char_indices() {
        let (s, e) = (off as u32, (off + ch.len_utf8()) as u32);
        let mut c = ch as u32;
        if fold_width_on {
            c = fold_width(c);
        }
        if fold_case {
            lower(c, |l| decompose_into(l, s, e, &mut d));
        } else {
            decompose_into(c, s, e, &mut d);
        }
    }
    let out = reorder_and_compose(d);
    let mut n = Normalized { chars: Vec::with_capacity(out.len()), src: Vec::with_capacity(out.len()) };
    for (c, s, e) in out {
        if is_alnum(c) {
            if let Some(ch) = char::from_u32(c) {
                n.chars.push(ch);
                n.src.push((s, e));
            }
        }
    }
    n
}

/// Canonical ordering, then canonical composition (UAX #15) of a decomposed sequence of
/// (code point, source start, source end); a composite covers the source of every part.
fn reorder_and_compose(mut d: Vec<(u32, u32, u32)>) -> Vec<(u32, u32, u32)> {
    // Canonical ordering: stable sort of every run of non-starters by combining class.
    let mut i = 0;
    while i < d.len() {
        if ccc(d[i].0) == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < d.len() && ccc(d[i].0) != 0 {
            i += 1;
        }
        d[start..i].sort_by_key(|&(c, _, _)| ccc(c));
    }
    let mut out: Vec<(u32, u32, u32)> = Vec::with_capacity(d.len());
    let mut starter: Option<usize> = None;
    let mut last: Option<u8> = None; // class of the last character kept after the starter
    for &(c, s, e) in &d {
        let cc = ccc(c);
        if let Some(sp) = starter {
            let blocked = matches!(last, Some(l) if l == 0 || l >= cc);
            if !blocked {
                if let Some(x) = compose(out[sp].0, c) {
                    let o = &mut out[sp];
                    o.0 = x;
                    o.1 = o.1.min(s);
                    o.2 = o.2.max(e);
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(out.len());
            last = None;
        } else {
            last = Some(cc);
        }
        out.push((c, s, e));
    }
    out
}

/// NFC of `s` (Unicode 15.1).
pub(crate) fn nfc(s: &str) -> alloc::string::String {
    let mut d: Vec<(u32, u32, u32)> = Vec::with_capacity(s.len());
    for ch in s.chars() {
        decompose_into(ch as u32, 0, 0, &mut d);
    }
    reorder_and_compose(d).into_iter().filter_map(|(c, _, _)| char::from_u32(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_paths_agree_with_tables() {
        for &(s, e) in &NO_CCC {
            assert!(!CCC.iter().any(|&(c, _)| (s..e).contains(&c)));
        }
        for &(s, e) in &NO_LOWER {
            assert!(!LOWER.iter().any(|&(c, _)| (s..e).contains(&c)) && !(s..e).contains(&0x130));
        }
    }
}
