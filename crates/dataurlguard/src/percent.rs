//! Percent-decoding (URL Standard) and the encoder used for canonical output.

use alloc::string::String;
use alloc::vec::Vec;

pub(crate) const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode a byte sequence: `%` followed by two ASCII hex digits
/// becomes that byte; every other byte, including a lone `%`, is kept.
pub fn decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        if b == b'%' {
            if let (Some(h), Some(l)) = (input.get(i + 1).copied().and_then(hex_val), input.get(i + 2).copied().and_then(hex_val)) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    out
}

/// Bytes that canonical data: URL bodies keep literally. Everything else is
/// `%XX`. The set is the RFC 3986 unreserved set minus nothing and plus
/// nothing: every parser this crate models leaves these bytes unchanged, and
/// none of them is `%`, `+`, `#`, `?`, `,`, whitespace or a control.
pub(crate) const fn is_canonical_literal(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')
}

/// Percent-encode every byte that is not RFC 3986 unreserved, upper-case hex.
pub fn encode_strict(input: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input {
        if is_canonical_literal(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}
