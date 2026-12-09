//! Byte-string helpers that behave exactly like the Go standard library
//! functions buildkit calls (`unicode/utf8`, `unicode`, `strings`,
//! `strconv.Quote`). Dockerfiles are byte strings; Go never validates them,
//! so neither do we: every helper here takes `&[u8]` and treats an invalid
//! byte the way Go does (one `U+FFFD` per byte, never a space, never a letter).

use alloc::vec::Vec;

use crate::tables;

/// `utf8.RuneError`.
pub(crate) const RUNE_ERROR: u32 = 0xFFFD;

/// `utf8.DecodeRune`: the first rune of `p` and its width. An invalid or
/// truncated sequence yields `(RUNE_ERROR, 1)`; an empty input `(RUNE_ERROR, 0)`.
pub(crate) fn decode_rune(p: &[u8]) -> (u32, usize) {
    let Some(&b0) = p.first() else {
        return (RUNE_ERROR, 0);
    };
    if b0 < 0x80 {
        return (b0 as u32, 1);
    }
    let (need, lo, hi) = match b0 {
        0xC2..=0xDF => (2, 0x80, 0xBF),
        0xE0 => (3, 0xA0, 0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80, 0xBF),
        0xED => (3, 0x80, 0x9F),
        0xF0 => (4, 0x90, 0xBF),
        0xF1..=0xF3 => (4, 0x80, 0xBF),
        0xF4 => (4, 0x80, 0x8F),
        _ => return (RUNE_ERROR, 1),
    };
    if p.len() < need {
        // Go still checks the bytes that are there, but any short sequence
        // is an error of width 1 either way.
        return (RUNE_ERROR, 1);
    }
    let b1 = p[1];
    if b1 < lo || b1 > hi {
        return (RUNE_ERROR, 1);
    }
    let cont = |b: u8| (0x80..=0xBF).contains(&b);
    match need {
        2 => (((b0 as u32 & 0x1F) << 6) | (b1 as u32 & 0x3F), 2),
        3 => {
            let b2 = p[2];
            if !cont(b2) {
                return (RUNE_ERROR, 1);
            }
            (
                ((b0 as u32 & 0x0F) << 12) | ((b1 as u32 & 0x3F) << 6) | (b2 as u32 & 0x3F),
                3,
            )
        }
        _ => {
            let (b2, b3) = (p[2], p[3]);
            if !cont(b2) || !cont(b3) {
                return (RUNE_ERROR, 1);
            }
            (
                ((b0 as u32 & 0x07) << 18)
                    | ((b1 as u32 & 0x3F) << 12)
                    | ((b2 as u32 & 0x3F) << 6)
                    | (b3 as u32 & 0x3F),
                4,
            )
        }
    }
}

/// `utf8.DecodeLastRune`.
pub(crate) fn decode_last_rune(p: &[u8]) -> (u32, usize) {
    let end = p.len();
    if end == 0 {
        return (RUNE_ERROR, 0);
    }
    let mut start = end - 1;
    if p[start] < 0x80 {
        return (p[start] as u32, 1);
    }
    let lim = end.saturating_sub(4);
    // for start--; start >= lim; start-- { if RuneStart(p[start]) { break } }
    let mut s = start as isize - 1;
    while s >= lim as isize {
        if p[s as usize] & 0xC0 != 0x80 {
            break;
        }
        s -= 1;
    }
    if s < 0 {
        s = 0;
    }
    start = s as usize;
    let (r, size) = decode_rune(&p[start..end]);
    if start + size != end {
        return (RUNE_ERROR, 1);
    }
    (r, size)
}

/// Decodes `s` the way `for _, r := range s` does.
pub(crate) fn runes(s: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let (r, w) = decode_rune(&s[i..]);
        out.push(r);
        i += w;
    }
    out
}

fn in_table(t: &[(u32, u32)], r: u32) -> bool {
    t.binary_search_by(|&(lo, hi)| {
        if hi < r {
            core::cmp::Ordering::Less
        } else if lo > r {
            core::cmp::Ordering::Greater
        } else {
            core::cmp::Ordering::Equal
        }
    })
    .is_ok()
}

/// `unicode.IsSpace`.
pub(crate) fn is_space(r: u32) -> bool {
    match r {
        0x09..=0x0D | 0x20 | 0x85 | 0xA0 => true,
        _ if r < 0x100 => false,
        _ => in_table(tables::SPACE, r),
    }
}

/// `unicode.IsLetter`.
pub(crate) fn is_letter(r: u32) -> bool {
    if r < 0x80 {
        return (r as u8).is_ascii_alphabetic();
    }
    in_table(tables::LETTER, r)
}

/// `unicode.IsDigit`.
pub(crate) fn is_digit(r: u32) -> bool {
    if r < 0x80 {
        return (r as u8).is_ascii_digit();
    }
    in_table(tables::DIGIT, r)
}

/// `strconv.IsPrint`.
pub(crate) fn is_print(r: u32) -> bool {
    in_table(tables::PRINT, r)
}

/// `strings.Builder.WriteRune`: appends the UTF-8 encoding of `r`
/// (`U+FFFD` for a value that is not a scalar value).
pub(crate) fn push_rune(out: &mut Vec<u8>, r: u32) {
    let c = char::from_u32(r).unwrap_or('\u{FFFD}');
    let mut b = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
}

/// `bytes.TrimLeftFunc(s, unicode.IsSpace)`.
pub(crate) fn trim_left_space(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() {
        let (r, w) = decode_rune(&s[i..]);
        if !is_space(r) {
            break;
        }
        i += w;
    }
    &s[i..]
}

/// `bytes.TrimRightFunc(s, unicode.IsSpace)`.
pub(crate) fn trim_right_space(s: &[u8]) -> &[u8] {
    let mut end = s.len();
    while end > 0 {
        let (r, w) = decode_last_rune(&s[..end]);
        if !is_space(r) {
            break;
        }
        end -= w;
    }
    &s[..end]
}

/// `strings.TrimSpace`.
pub(crate) fn trim_space(s: &[u8]) -> &[u8] {
    trim_right_space(trim_left_space(s))
}

/// Does `strings.ToLower(s) == name` hold, for an all-lowercase ASCII `name`?
/// Only two non-ASCII runes lower to ASCII in Go (U+0130 → `i`,
/// U+212A KELVIN SIGN → `k`); the table is generated from Go.
pub(crate) fn lower_eq(s: &[u8], name: &[u8]) -> bool {
    let mut i = 0;
    let mut j = 0;
    while i < s.len() {
        let (r, w) = decode_rune(&s[i..]);
        i += w;
        let l = if r < 0x80 {
            (r as u8).to_ascii_lowercase()
        } else if let Some(&(_, a)) = tables::LOWER_TO_ASCII.iter().find(|&&(u, _)| u == r) {
            a
        } else {
            return false;
        };
        if j >= name.len() || name[j] != l {
            return false;
        }
        j += 1;
    }
    j == name.len()
}

const LOWERHEX: &[u8; 16] = b"0123456789abcdef";

/// `strconv.Quote` (what `fmt`'s `%q` prints for a string).
pub(crate) fn quote(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() + 2);
    out.push(b'"');
    let mut i = 0;
    while i < s.len() {
        let (r, w) = decode_rune(&s[i..]);
        if w == 1 && r == RUNE_ERROR {
            out.extend_from_slice(b"\\x");
            out.push(LOWERHEX[(s[i] >> 4) as usize]);
            out.push(LOWERHEX[(s[i] & 0xF) as usize]);
            i += 1;
            continue;
        }
        i += w;
        if r == b'"' as u32 || r == b'\\' as u32 {
            out.push(b'\\');
            out.push(r as u8);
            continue;
        }
        if is_print(r) {
            push_rune(&mut out, r);
            continue;
        }
        match r {
            0x07 => out.extend_from_slice(b"\\a"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0C => out.extend_from_slice(b"\\f"),
            0x0A => out.extend_from_slice(b"\\n"),
            0x0D => out.extend_from_slice(b"\\r"),
            0x09 => out.extend_from_slice(b"\\t"),
            0x0B => out.extend_from_slice(b"\\v"),
            _ if r < 0x20 || r == 0x7F => {
                out.extend_from_slice(b"\\x");
                out.push(LOWERHEX[(r >> 4) as usize & 0xF]);
                out.push(LOWERHEX[r as usize & 0xF]);
            }
            _ if r < 0x10000 => {
                out.extend_from_slice(b"\\u");
                for sh in [12, 8, 4, 0] {
                    out.push(LOWERHEX[((r >> sh) & 0xF) as usize]);
                }
            }
            _ => {
                out.extend_from_slice(b"\\U");
                for sh in [28, 24, 20, 16, 12, 8, 4, 0] {
                    out.push(LOWERHEX[((r >> sh) & 0xF) as usize]);
                }
            }
        }
    }
    out.push(b'"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_matches_go_on_edge_sequences() {
        assert_eq!(decode_rune(b"\xE2\x82"), (RUNE_ERROR, 1));
        assert_eq!(decode_rune(b"\xED\xA0\x80"), (RUNE_ERROR, 1));
        assert_eq!(decode_rune("é".as_bytes()), (0xE9, 2));
        assert_eq!(decode_rune(b"\xEF\xBF\xBD"), (RUNE_ERROR, 3));
        assert_eq!(decode_last_rune(b"x\xC2\x85\xA0"), (RUNE_ERROR, 1));
        assert_eq!(decode_last_rune("a\u{a0}".as_bytes()), (0xA0, 2));
        assert_eq!(runes(b"\xE2\x82A").len(), 3);
    }

    #[test]
    fn trim_space_is_unicode_aware() {
        assert_eq!(trim_space("\u{3000} a \u{a0}".as_bytes()), b"a");
        assert_eq!(trim_space(b"\xA0a\xA0"), b"\xA0a\xA0");
        assert_eq!(trim_space(b" \t\x0b\x0c\r\n"), b"");
    }

    #[test]
    fn lower_eq_follows_go_to_lower() {
        assert!(lower_eq(b"RuN", b"run"));
        assert!(lower_eq("ENTRYPO\u{130}NT".as_bytes(), b"entrypoint"));
        assert!(lower_eq("HEALTHCHEC\u{212a}".as_bytes(), b"healthcheck"));
        assert!(!lower_eq("R\u{fb00}".as_bytes(), b"rff"));
        assert!(!lower_eq(b"RUNX", b"run"));
    }

    #[test]
    fn quote_matches_strconv() {
        assert_eq!(
            quote(b"a\"b\\c\n\x01\xff"),
            b"\"a\\\"b\\\\c\\n\\x01\\xff\"".to_vec()
        );
        assert_eq!(
            quote("é\u{200b}".as_bytes()),
            "\"é\\u200b\"".as_bytes().to_vec()
        );
    }
}
