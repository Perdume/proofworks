//! Forgiving-base64 (Infra Standard), and the strict encoder used for
//! canonical output.

use alloc::string::String;
use alloc::vec::Vec;

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Value of a base64 alphabet byte, or 0xFF.
const fn table() -> [u8; 256] {
    let mut t = [0xFFu8; 256];
    let mut i = 0;
    while i < 64 {
        t[ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    t
}
const DECODE: [u8; 256] = table();

/// ASCII whitespace of the Infra Standard: TAB, LF, FF, CR, SPACE.
pub const fn is_ascii_whitespace(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

/// Forgiving-base64 decode. `data` is the isomorphic encoding of the string
/// (one byte per code point U+0000..U+00FF); any byte >= 0x80 is outside the
/// alphabet and fails, as the code point would.
///
/// Returns `None` for failure.
pub fn forgiving_decode(data: &[u8]) -> Option<Vec<u8>> {
    // 1. Remove all ASCII whitespace.
    let mut s: Vec<u8> = data.iter().copied().filter(|&b| !is_ascii_whitespace(b)).collect();
    // 2. If the length divides by 4, remove one or two trailing '='.
    if s.len() % 4 == 0 {
        if s.ends_with(b"==") {
            s.truncate(s.len() - 2);
        } else if s.ends_with(b"=") {
            s.truncate(s.len() - 1);
        }
    }
    // 3. A remainder of 1 is impossible.
    if s.len() % 4 == 1 {
        return None;
    }
    // 4.-7. Every code point must be in the alphabet; 6 bits each, discarding
    // the trailing bits of a partial group (even if they are not zero).
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
    let mut acc: u32 = 0;
    let mut bits = 0u32;
    for &b in &s {
        let v = DECODE[b as usize];
        if v == 0xFF {
            return None;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits == 24 {
            out.push((acc >> 16) as u8);
            out.push((acc >> 8) as u8);
            out.push(acc as u8);
            acc = 0;
            bits = 0;
        }
    }
    match bits {
        12 => out.push((acc >> 4) as u8),
        18 => {
            out.push((acc >> 10) as u8);
            out.push((acc >> 2) as u8);
        }
        _ => {}
    }
    Some(out)
}

/// RFC 4648 base64 with padding. Every decoder this crate models (WHATWG
/// forgiving, CPython `a2b_base64`, PHP strict) reads it the same way.
pub fn encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Value of a base64 alphabet byte (`A`-`Z`, `a`-`z`, `0`-`9`, `+`, `/`).
pub(crate) fn value(b: u8) -> Option<u8> {
    let v = DECODE[b as usize];
    (v != 0xFF).then_some(v)
}
