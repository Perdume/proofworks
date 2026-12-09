//! Zero-dependency **base-85** binary-to-text codecs: **Ascii85** (the
//! Adobe/btoa form used by PostScript, PDF and `git` binary diffs) and
//! **base85/RFC 1924** (the `Z85`-adjacent alphabet, as `base64.b85`).
//!
//! Base-85 packs four bytes into five printable characters (vs. base-64's
//! three-into-four), so it is denser than base-64 while staying ASCII-safe.
//! This crate matches the reference codecs bit for bit:
//!
//! | function                        | matches                      |
//! |---------------------------------|------------------------------|
//! | [`ascii85_encode`] / [`ascii85_decode`] | Python `base64.a85encode`/`a85decode` (defaults) and Go `encoding/ascii85` |
//! | [`base85_encode`] / [`base85_decode`]   | Python `base64.b85encode`/`b85decode` (RFC 1924 alphabet) |
//!
//! Ascii85 details, faithfully reproduced from Python's defaults (which Go's
//! `encoding/ascii85` agrees with on encoding and on every *valid* decode):
//! - A four-byte all-zero group encodes to the single letter **`z`** (and `z`
//!   decodes back to four zero bytes), but only at a group boundary — a `z` in
//!   the middle of a group is rejected.
//! - Decoding **skips** the whitespace bytes `\t \n \v \r` and space (but *not*
//!   form-feed), as Python does.
//! - A group that would exceed `0xFFFF_FFFF` (e.g. `"uuuuu"`) is **rejected** as
//!   overlong. (Go's decoder instead overflows silently; this crate follows
//!   Python, which is correct.)
//! - A final partial group of one character decodes to **zero** bytes, matching
//!   Python; otherwise `k` characters yield `k-1` bytes.
//! - The Adobe `<~ … ~>` framing and the btoa `y`/space fold are *not* part of
//!   the default form and are not accepted.
//!
//! The crate is `#![no_std]` (+`alloc`), forbids non-memory-safe code, and has
//! zero external dependencies.
//!
//! # Examples
//! ```
//! use base85::{ascii85_encode, ascii85_decode, base85_encode, base85_decode};
//! assert_eq!(ascii85_encode(b"Man "), "9jqo^");
//! assert_eq!(ascii85_encode(&[0, 0, 0, 0]), "z");
//! assert_eq!(ascii85_decode("9jqo^").unwrap(), b"Man ");
//! assert_eq!(ascii85_decode("z").unwrap(), [0, 0, 0, 0]);
//! assert!(ascii85_decode("uuuuu").is_err()); // overlong
//!
//! assert_eq!(base85_encode(b"Man"), "O<`^");
//! assert_eq!(base85_decode("O<`^").unwrap(), b"Man");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// Why a base-85 string could not be decoded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum DecodeError {
    /// A byte that is not a digit of the alphabet (nor, for Ascii85, allowed
    /// whitespace or `z`). `pos` is its byte offset in the input.
    BadChar { pos: usize, byte: u8 },
    /// Ascii85 only: `z` (the all-zero shortcut) appeared inside a group rather
    /// than at a group boundary.
    MisplacedZ { pos: usize },
    /// A five-character group encodes a value greater than `0xFFFF_FFFF`.
    Overlong { pos: usize },
}

// ---------------------------------------------------------------------------
// Ascii85 (Adobe / btoa), matching Python base64.a85 defaults.
// ---------------------------------------------------------------------------

/// Encode bytes as Ascii85 (no `<~ ~>` framing), using the `z` shortcut for
/// all-zero groups. Matches `base64.a85encode(data)`.
pub fn ascii85_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() / 4 * 5 + 5);
    let mut chunks = data.chunks_exact(4);
    for c in &mut chunks {
        let v = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        if v == 0 {
            out.push('z');
        } else {
            push_group(&mut out, v, 5);
        }
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut buf = [0u8; 4];
        buf[..rem.len()].copy_from_slice(rem);
        let v = u32::from_be_bytes(buf);
        push_group(&mut out, v, rem.len() + 1);
    }
    out
}

/// Emit the `n` leading base-85 digits of `v` (as `'!'..='u'`).
fn push_group(out: &mut String, v: u32, n: usize) {
    let mut digits = [0u8; 5];
    let mut x = v;
    for i in (0..5).rev() {
        digits[i] = (x % 85) as u8;
        x /= 85;
    }
    for &d in &digits[..n] {
        out.push((b'!' + d) as char);
    }
}

/// Decode an Ascii85 string (no `<~ ~>` framing). Matches
/// `base64.a85decode(s)`: whitespace is skipped, `z` expands to four zero
/// bytes, overlong groups are rejected, and a lone trailing character yields
/// no bytes.
pub fn ascii85_decode(s: &str) -> Result<Vec<u8>, DecodeError> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 5 * 4 + 4);
    let mut group: u64 = 0;
    let mut count = 0usize; // digits accumulated in the current group
    for (pos, &b) in bytes.iter().enumerate() {
        match b {
            b'\t' | b'\n' | 0x0b | b'\r' | b' ' => {} // whitespace (not \f)
            b'z' => {
                if count != 0 {
                    return Err(DecodeError::MisplacedZ { pos });
                }
                out.extend_from_slice(&[0, 0, 0, 0]);
            }
            b'!'..=b'u' => {
                group = group * 85 + (b - b'!') as u64;
                count += 1;
                if count == 5 {
                    if group > u32::MAX as u64 {
                        return Err(DecodeError::Overlong { pos });
                    }
                    out.extend_from_slice(&(group as u32).to_be_bytes());
                    group = 0;
                    count = 0;
                }
            }
            _ => return Err(DecodeError::BadChar { pos, byte: b }),
        }
    }
    if count > 0 {
        finish_partial(&mut out, group, count, bytes.len())?;
    }
    Ok(out)
}

/// Finish a partial group of `count` (1..=4) digits: pad with `'u'`/`'~'` (the
/// maximum digit, so truncation rounds correctly), reject if the padded value
/// overflows `u32`, then keep the top `count-1` bytes. A lone digit therefore
/// yields no bytes — but its padded group is still checked for overflow, so
/// `"!"` decodes to nothing while `"t"` is rejected (both match Python).
fn finish_partial(out: &mut Vec<u8>, mut group: u64, count: usize, end: usize) -> Result<(), DecodeError> {
    for _ in count..5 {
        group = group * 85 + 84;
    }
    if group > u32::MAX as u64 {
        return Err(DecodeError::Overlong { pos: end });
    }
    let be = (group as u32).to_be_bytes();
    out.extend_from_slice(&be[..count - 1]);
    Ok(())
}

// ---------------------------------------------------------------------------
// base85 / RFC 1924, matching Python base64.b85.
// ---------------------------------------------------------------------------

const B85_ALPHABET: &[u8; 85] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";

const fn b85_reverse() -> [i16; 256] {
    let mut t = [-1i16; 256];
    let mut i = 0;
    while i < 85 {
        t[B85_ALPHABET[i] as usize] = i as i16;
        i += 1;
    }
    t
}
static B85_REV: [i16; 256] = b85_reverse();

/// Encode bytes with the RFC 1924 base-85 alphabet. Matches
/// `base64.b85encode(data)`. No `z` shortcut, no whitespace.
pub fn base85_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() / 4 * 5 + 5);
    let mut chunks = data.chunks_exact(4);
    for c in &mut chunks {
        let v = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        push_b85_group(&mut out, v, 5);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut buf = [0u8; 4];
        buf[..rem.len()].copy_from_slice(rem);
        let v = u32::from_be_bytes(buf);
        push_b85_group(&mut out, v, rem.len() + 1);
    }
    out
}

fn push_b85_group(out: &mut String, v: u32, n: usize) {
    let mut digits = [0u8; 5];
    let mut x = v;
    for i in (0..5).rev() {
        digits[i] = B85_ALPHABET[(x % 85) as usize];
        x /= 85;
    }
    for &d in &digits[..n] {
        out.push(d as char);
    }
}

/// Decode an RFC 1924 base-85 string. Matches `base64.b85decode(s)`: no
/// whitespace is skipped, no shortcuts, overlong groups are rejected, and a
/// lone trailing character yields no bytes.
pub fn base85_decode(s: &str) -> Result<Vec<u8>, DecodeError> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 5 * 4 + 4);
    let mut group: u64 = 0;
    let mut count = 0usize;
    for (pos, &b) in bytes.iter().enumerate() {
        let d = B85_REV[b as usize];
        if d < 0 {
            return Err(DecodeError::BadChar { pos, byte: b });
        }
        group = group * 85 + d as u64;
        count += 1;
        if count == 5 {
            if group > u32::MAX as u64 {
                return Err(DecodeError::Overlong { pos });
            }
            out.extend_from_slice(&(group as u32).to_be_bytes());
            group = 0;
            count = 0;
        }
    }
    if count > 0 {
        finish_partial(&mut out, group, count, bytes.len())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii85_examples() {
        assert_eq!(ascii85_encode(b""), "");
        assert_eq!(ascii85_encode(b"M"), "9`");
        assert_eq!(ascii85_encode(b"Man"), "9jqo");
        assert_eq!(ascii85_encode(b"Man "), "9jqo^");
        assert_eq!(ascii85_encode(&[0, 0, 0, 0]), "z");
        assert_eq!(ascii85_encode(&[0, 0, 0, 0, 0]), "z!!");
        assert_eq!(ascii85_encode(&[0xff, 0xff, 0xff, 0xff]), "s8W-!");
        assert_eq!(ascii85_decode("9jqo^").unwrap(), b"Man ");
        assert_eq!(ascii85_decode("  9jqo  ").unwrap(), b"Man");
        assert_eq!(ascii85_decode("z!!").unwrap(), [0, 0, 0, 0, 0]);
        assert_eq!(ascii85_decode("!").unwrap(), b""); // lone char -> nothing
        assert_eq!(ascii85_decode("s8W-!").unwrap(), [0xff, 0xff, 0xff, 0xff]);
        assert!(matches!(ascii85_decode("uuuuu"), Err(DecodeError::Overlong { .. })));
        assert!(matches!(ascii85_decode("!z"), Err(DecodeError::MisplacedZ { .. })));
        assert!(matches!(ascii85_decode("\x00"), Err(DecodeError::BadChar { .. })));
    }

    #[test]
    fn base85_examples() {
        assert_eq!(base85_encode(b"Man"), "O<`^");
        assert_eq!(base85_encode(&[0, 0, 0, 0]), "00000");
        assert_eq!(base85_decode("O<`^").unwrap(), b"Man");
        assert_eq!(base85_decode("00000").unwrap(), [0, 0, 0, 0]);
        assert!(base85_decode("~~~~~").is_err()); // overlong
        assert!(base85_decode(" 0 0 ").is_err()); // no whitespace skipping
    }

    #[test]
    fn roundtrip() {
        let data = b"The quick brown fox jumps over the lazy dog.\x00\x01\xff";
        for n in 0..=data.len() {
            let s = &data[..n];
            assert_eq!(ascii85_decode(&ascii85_encode(s)).unwrap(), s);
            assert_eq!(base85_decode(&base85_encode(s)).unwrap(), s);
        }
    }
}
