//! Zero-dependency **quoted-printable** codec
//! ([RFC 2045 §6.7](https://www.rfc-editor.org/rfc/rfc2045#section-6.7)),
//! matching Python's `binascii.b2a_qp` / `a2b_qp` (which is what `quopri` and
//! the whole Python email stack use) byte for byte.
//!
//! Quoted-printable keeps mostly-ASCII data (email bodies, MIME parts) readable
//! while staying 7-bit safe: printable bytes pass through, everything else
//! becomes `=XX`, and long lines get a soft break `=\n`. This crate reproduces
//! the reference exactly, including its less-obvious rules:
//!
//! - **Trailing whitespace before a line break is encoded** (`"end "` →
//!   `"end=20"`), as RFC 2045 requires.
//! - **Lines are soft-wrapped at 76 columns** with `=` + newline; the encoder
//!   auto-detects CRLF vs LF from the input and uses that for the breaks it adds.
//! - In text mode (`istext`), `\n` (and `\r\n`) are line endings, not data; a
//!   lone `\r` is passed through. In binary mode they are encoded (`=0D`/`=0A`).
//! - A line consisting solely of `.` is encoded to `=2E` (SMTP-safe).
//! - **Header mode** maps space to `_` (and encodes a literal `_`), per RFC 2047
//!   "Q" encoding.
//! - Decoding is lenient and never fails: `=XX` (upper- or lower-case hex)
//!   decodes, `=`+newline is a soft break, and an `=` not followed by valid hex
//!   is kept literally.
//!
//! The crate is `#![no_std]` (+`alloc`), forbids non-memory-safe code, and has
//! zero external dependencies.
//!
//! # Examples
//! ```
//! use qprint::{encode_default, decode_default};
//! assert_eq!(encode_default(b"caf\xc3\xa9"), b"caf=C3=A9");
//! assert_eq!(encode_default(b"end "), b"end=20"); // trailing space encoded
//! assert_eq!(decode_default(b"caf=C3=A9"), b"caf\xc3\xa9");
//! assert_eq!(decode_default(b"soft=\r\nbreak"), b"softbreak"); // soft line break
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

const MAXLINESIZE: u32 = 76;
const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Quoted-printable encode with the default options Python uses
/// (`quotetabs=false`, `istext=true`, `header=false`).
pub fn encode_default(data: &[u8]) -> Vec<u8> {
    encode(data, false, true, false)
}

/// Quoted-printable decode with the default option (`header=false`).
pub fn decode_default(data: &[u8]) -> Vec<u8> {
    decode(data, false)
}

/// Quoted-printable encode, matching `binascii.b2a_qp(data, quotetabs, istext,
/// header)`.
///
/// - `quotetabs`: when true, embedded spaces and tabs are encoded too (line-end
///   whitespace is always encoded regardless).
/// - `istext`: when true, `\n`/`\r\n` are treated as line endings and not
///   encoded; when false the data is treated as binary and `\r`/`\n` are
///   encoded.
/// - `header`: when true, spaces become `_` and literal `_` is encoded (RFC
///   2047 "Q" words).
pub fn encode(data: &[u8], quotetabs: bool, istext: bool, header: bool) -> Vec<u8> {
    let n = data.len();
    // Detect CRLF line endings from the first '\n' (the reference normalizes all
    // added line breaks to match).
    let crlf = matches!(data.iter().position(|&b| b == b'\n'), Some(p) if p > 0 && data[p - 1] == b'\r');

    let mut out: Vec<u8> = Vec::with_capacity(n + n / 32 + 16);
    let mut linelen: u32 = 0;
    let mut i = 0usize;
    while i < n {
        let c = data[i];
        let next = data.get(i + 1).copied();
        let needs = c > 126
            || c == b'='
            || (header && c == b'_')
            || (c == b'.'
                && linelen == 0
                && (i + 1 == n || matches!(next, Some(b'\n') | Some(b'\r') | Some(0))))
            || (!istext && (c == b'\r' || c == b'\n'))
            || ((c == b'\t' || c == b' ') && i + 1 == n)
            || (c < 33
                && c != b'\r'
                && c != b'\n'
                && (quotetabs || (c != b'\t' && c != b' ')));
        if needs {
            if linelen + 3 >= MAXLINESIZE {
                out.push(b'=');
                if crlf {
                    out.push(b'\r');
                }
                out.push(b'\n');
                linelen = 0;
            }
            out.push(b'=');
            out.push(HEX[(c >> 4) as usize]);
            out.push(HEX[(c & 0xf) as usize]);
            linelen += 3;
            i += 1;
        } else if istext && (c == b'\n' || (c == b'\r' && next == Some(b'\n'))) {
            linelen = 0;
            // Encode whitespace that would otherwise sit at the end of a line.
            if let Some(&last) = out.last() {
                if last == b' ' || last == b'\t' {
                    out.pop();
                    out.push(b'=');
                    out.push(HEX[(last >> 4) as usize]);
                    out.push(HEX[(last & 0xf) as usize]);
                }
            }
            if crlf {
                out.push(b'\r');
            }
            out.push(b'\n');
            if c == b'\r' {
                i += 2;
            } else {
                i += 1;
            }
        } else {
            if i + 1 != n && next != Some(b'\n') && linelen + 1 >= MAXLINESIZE {
                out.push(b'=');
                if crlf {
                    out.push(b'\r');
                }
                out.push(b'\n');
                linelen = 0;
            }
            linelen += 1;
            if header && c == b' ' {
                out.push(b'_');
            } else {
                out.push(c);
            }
            i += 1;
        }
    }
    out
}

/// Quoted-printable decode, matching `binascii.a2b_qp(data, header)`. This is
/// lenient and never fails: an `=` not followed by a soft break or two hex
/// digits is kept literally.
pub fn decode(data: &[u8], header: bool) -> Vec<u8> {
    let n = data.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        let c = data[i];
        if c == b'=' {
            i += 1;
            if i >= n {
                break; // trailing '=' is dropped
            }
            let d = data[i];
            if d == b'\n' || d == b'\r' {
                // Soft line break: skip to and past the newline.
                if d != b'\n' {
                    while i < n && data[i] != b'\n' {
                        i += 1;
                    }
                }
                if i < n {
                    i += 1;
                }
            } else if d == b'=' {
                // Broken "==" from old quopri: emit one '=' and move past it.
                out.push(b'=');
                i += 1;
            } else if i + 1 < n && is_hex(d) && is_hex(data[i + 1]) {
                out.push((hexval(d) << 4) | hexval(data[i + 1]));
                i += 2;
            } else {
                // Not a valid escape: keep the '=' literally, reprocess d.
                out.push(b'=');
            }
        } else if header && c == b'_' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'A'..=b'F').contains(&b) || (b'a'..=b'f').contains(&b)
}

fn hexval(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'A'..=b'F' => b - b'A' + 10,
        b'a'..=b'f' => b - b'a' + 10,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_examples() {
        assert_eq!(encode_default(b"hello"), b"hello");
        assert_eq!(encode_default(b"a=b"), b"a=3Db");
        assert_eq!(encode_default(b"caf\xc3\xa9"), b"caf=C3=A9");
        assert_eq!(encode_default(b"end "), b"end=20");
        assert_eq!(encode_default(b"trail \t"), b"trail =09");
        assert_eq!(encode_default(b"."), b"=2E");
        assert_eq!(encode_default(b".foo"), b".foo");
        assert_eq!(encode_default(b"tab\there"), b"tab\there"); // quotetabs=false
        assert_eq!(encode(b"tab\there", true, true, false), b"tab=09here");
        assert_eq!(encode(b"a b_c", false, true, true), b"a_b=5Fc"); // header
        // wrap at 76 with soft break
        let long = encode_default(&[b'x'; 80]);
        assert_eq!(&long[..76], &[&b"x".repeat(75)[..], b"="].concat()[..]);
    }

    #[test]
    fn decode_examples() {
        assert_eq!(decode_default(b"a=3Db"), b"a=b");
        assert_eq!(decode_default(b"caf=C3=A9"), b"caf\xc3\xa9");
        assert_eq!(decode_default(b"soft=\r\nbreak"), b"softbreak");
        assert_eq!(decode_default(b"soft=\nbreak"), b"softbreak");
        assert_eq!(decode_default(b"bad=XYhere"), b"bad=XYhere");
        assert_eq!(decode_default(b"=3d"), b"="); // lowercase hex ok
        assert_eq!(decode_default(b"a="), b"a"); // trailing = dropped
        assert_eq!(decode(b"a_b=20c", true), b"a b c"); // header
    }

    #[test]
    fn crlf_and_binary() {
        assert_eq!(encode_default(b"a\r\nb"), b"a\r\nb"); // CRLF preserved
        assert_eq!(encode_default(b"a\rb"), b"a\rb"); // lone CR literal
        assert_eq!(encode(b"a\nb", false, false, false), b"a=0Ab"); // binary mode
    }
}
