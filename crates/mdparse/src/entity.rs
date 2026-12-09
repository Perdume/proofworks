//! Entity and numeric character references (CommonMark §2.5) and backslash escapes.

use alloc::vec::Vec;

use crate::tables::entities::ENTITIES;

const ENT_MIN: usize = 2;
const ENT_MAX: usize = 32;

/// Look up a named reference (without `&` and `;`).
pub(crate) fn lookup(name: &[u8]) -> Option<&'static str> {
    ENTITIES.binary_search_by(|e| e.0.as_bytes().cmp(name)).ok().map(|i| ENTITIES[i].1)
}

fn push_char(out: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

/// Decode the reference that follows an `&` (`src` starts after it). Returns the number of
/// bytes consumed (the `;` included), or 0 if `src` does not start a valid reference.
pub(crate) fn unescape_entity(out: &mut Vec<u8>, src: &[u8]) -> usize {
    if src.len() >= 3 && src[0] == b'#' {
        let mut cp: u32 = 0;
        let (mut i, digits, max) = if src[1].is_ascii_digit() {
            let mut i = 1;
            while i < src.len() && src[i].is_ascii_digit() {
                cp = (cp * 10 + (src[i] - b'0') as u32).min(0x110000);
                i += 1;
            }
            (i, i - 1, 7)
        } else if src[1] == b'x' || src[1] == b'X' {
            let mut i = 2;
            while i < src.len() && src[i].is_ascii_hexdigit() {
                let d = (src[i] as char).to_digit(16).unwrap_or(0);
                cp = (cp * 16 + d).min(0x110000);
                i += 1;
            }
            (i, i - 2, 6)
        } else {
            (0, 0, 0)
        };
        if digits >= 1 && digits <= max && i < src.len() && src[i] == b';' {
            let c = if cp == 0 { '\u{FFFD}' } else { char::from_u32(cp).unwrap_or('\u{FFFD}') };
            push_char(out, c);
            i += 1;
            return i;
        }
        i = 0;
        return i;
    }
    let size = src.len().min(ENT_MAX);
    let mut i = ENT_MIN;
    while i < size {
        if src[i] == b' ' {
            break;
        }
        if src[i] == b';' {
            if let Some(text) = lookup(&src[..i]) {
                out.extend_from_slice(text.as_bytes());
                return i + 1;
            }
            break;
        }
        i += 1;
    }
    0
}

/// Decode entities, and backslash escapes when `backslash` is set, in one pass.
pub(crate) fn unescape_into(out: &mut Vec<u8>, src: &[u8], backslash: bool) {
    let mut i = 0;
    while i < src.len() {
        let org = i;
        while i < src.len() && src[i] != b'\\' && src[i] != b'&' {
            i += 1;
        }
        out.extend_from_slice(&src[org..i]);
        if i >= src.len() {
            break;
        }
        if src[i] == b'\\' {
            if backslash && i + 1 < src.len() && src[i + 1].is_ascii_punctuation() {
                i += 1;
            }
            out.push(src[i]);
            i += 1;
        } else {
            i += 1;
            let n = unescape_entity(out, &src[i..]);
            if n == 0 {
                out.push(b'&');
            }
            i += n;
        }
    }
}

pub(crate) fn unescape(src: &[u8], backslash: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    unescape_into(&mut out, src, backslash);
    out
}
