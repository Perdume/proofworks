//! `hexguard` — a zero-dependency **strict** hex decoder plus a detector for
//! hex strings that Go, Python and Node decode into *different* bytes. Decoding
//! a hex token, hash, key or signature is routine, and the three standard
//! decoders follow three different philosophies:
//!
//! | input       | Go `hex.DecodeString` | Python `bytes.fromhex` | Node `Buffer.from(_, 'hex')` |
//! |-------------|-----------------------|------------------------|------------------------------|
//! | `dead beef` | error                 | `deadbeef` (skips ws)  | `dead` (**truncates** at space) |
//! | `dea` (odd) | error                 | error                  | `de` (**drops last nibble**) |
//! | `de_ad`     | error                 | error                  | `de` (**truncates** at junk) |
//! | `  dead`    | error                 | `dead`                 | `` (empty) |
//!
//! Go is strict, Python skips ASCII whitespace, Node truncates at the first
//! problem. A signature or token that one service decodes to different bytes
//! than another — or truncates — is an authentication-bypass class.
//!
//! [`decode_strict`] returns the one unambiguous decoding (even length, hex
//! digits only, no whitespace); [`hazards`] flags why a string is risky.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// Why a strict hex decode was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HexError {
    /// A byte that is not an ASCII hex digit (includes whitespace and `0x`).
    InvalidChar,
    /// An odd number of hex digits.
    OddLength,
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0x0B)
}

/// Decode a canonical hex string: ASCII hex digits only (upper or lower case),
/// even length, no whitespace, no `0x` prefix. Rejects anything the reference
/// decoders would read differently. An empty input decodes to empty bytes.
pub fn decode_strict(s: &[u8]) -> Result<Vec<u8>, HexError> {
    if s.len() % 2 != 0 {
        // Even if a char is invalid, an odd length is the cleaner first signal
        // only when all chars are hex; otherwise report the invalid char.
        if s.iter().all(|&b| hex_val(b).is_some()) {
            return Err(HexError::OddLength);
        }
        return Err(HexError::InvalidChar);
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let mut i = 0;
    while i < s.len() {
        let hi = hex_val(s[i]).ok_or(HexError::InvalidChar)?;
        let lo = hex_val(s[i + 1]).ok_or(HexError::InvalidChar)?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

/// A class of cross-decoder divergence in a hex string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// ASCII whitespace present: Python skips it, Go rejects, Node truncates.
    Whitespace,
    /// A non-hex, non-whitespace character: Go/Python reject, Node truncates at it.
    InvalidChar,
    /// An odd number of hex digits: Go/Python reject, Node drops the last nibble.
    OddLength,
}

/// Detect cross-decoder divergence hazards. Deduplicated and sorted; empty when
/// Go/Python/Node decode the string identically (even length, all hex digits,
/// no whitespace — including the empty string).
pub fn hazards(s: &[u8]) -> Vec<Hazard> {
    let mut out = Vec::new();
    let mut hex_digits = 0usize;
    let mut has_ws = false;
    let mut has_invalid = false;
    for &b in s {
        if hex_val(b).is_some() {
            hex_digits += 1;
        } else if is_ascii_ws(b) {
            has_ws = true;
        } else {
            has_invalid = true;
        }
    }
    if has_ws {
        out.push(Hazard::Whitespace);
    }
    if has_invalid {
        out.push(Hazard::InvalidChar);
    }
    if hex_digits % 2 != 0 {
        out.push(Hazard::OddLength);
    }
    out.sort();
    out.dedup();
    out
}

/// True if Go/Python/Node would not all decode `s` to the same bytes.
pub fn is_divergent(s: &[u8]) -> bool {
    !hazards(s).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_canonical() {
        assert_eq!(decode_strict(b"deadbeef"), Ok(alloc::vec![0xde, 0xad, 0xbe, 0xef]));
        assert_eq!(decode_strict(b"DEADBEEF"), Ok(alloc::vec![0xde, 0xad, 0xbe, 0xef]));
        assert_eq!(decode_strict(b""), Ok(alloc::vec![]));
    }

    #[test]
    fn decode_rejects() {
        assert_eq!(decode_strict(b"dea"), Err(HexError::OddLength));
        assert_eq!(decode_strict(b"dead beef"), Err(HexError::InvalidChar));
        assert_eq!(decode_strict(b"xy"), Err(HexError::InvalidChar));
        assert_eq!(decode_strict(b"0xdead"), Err(HexError::InvalidChar));
    }
}
