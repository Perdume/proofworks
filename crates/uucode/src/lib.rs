#![no_std]
#![forbid(unsafe_code)]
//! uuencode / uudecode, zero dependencies.
//!
//! The line codec ([`b2a_uu`] / [`a2b_uu`]) is a faithful port of CPython's
//! `binascii.b2a_uu` / `binascii.a2b_uu`, so it matches that oracle
//! byte-for-byte, including its quirks: the one-byte length prefix, the
//! lenient zero-padding of short lines, the acceptance of `` ` `` (0x60) as a
//! stand-in for a space, and the exact "Illegal char" / "Trailing garbage"
//! error conditions. On top of that, [`uuencode`] / [`uudecode`] handle the
//! classic `begin <mode> <name>` … `end` file envelope that the POSIX
//! `uuencode(1)` tool produces (`.uu` files, historical email attachments,
//! Usenet).
//!
//! ```
//! let line = uucode::b2a_uu(b"Cat", false).unwrap();
//! assert_eq!(line, b"#0V%T\n");
//! assert_eq!(uucode::a2b_uu(&line).unwrap(), b"Cat");
//!
//! let file = uucode::uuencode(b"Cat", 0o644, "pet", false);
//! let got = uucode::uudecode(&file).unwrap();
//! assert_eq!((got.mode, got.name.as_str(), got.data.as_slice()), (0o644, "pet", &b"Cat"[..]));
//! ```

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// The most bytes a single uuencoded line may carry.
pub const MAX_LINE: usize = 45;

/// Why encoding or decoding failed.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UuError {
    /// `b2a_uu` was handed more than [`MAX_LINE`] bytes.
    LineTooLong,
    /// `a2b_uu` was handed an empty line (no length byte).
    MissingLength,
    /// A body character fell outside the legal `0x20..=0x60` range.
    IllegalChar,
    /// Non-whitespace followed the data a line's length byte called for.
    TrailingGarbage,
    /// `uudecode` found no `begin ` line.
    MissingBegin,
    /// A `begin` line was malformed (bad mode or missing name).
    BadBegin,
}

// ----------------------------------------------------------------------------
// Line codec — faithful port of CPython binascii.b2a_uu / a2b_uu.
// ----------------------------------------------------------------------------

/// Encode up to [`MAX_LINE`] bytes as one uuencoded line (with trailing `\n`),
/// matching `binascii.b2a_uu(data, backtick=…)`.
///
/// With `backtick = true`, zero six-bit groups (and a zero length) are written
/// as `` ` `` (0x60) instead of a space, so the line carries no trailing
/// spaces.
pub fn b2a_uu(data: &[u8], backtick: bool) -> Result<Vec<u8>, UuError> {
    if data.len() > MAX_LINE {
        return Err(UuError::LineTooLong);
    }
    let mut out = Vec::with_capacity(2 + (data.len() + 2) / 3 * 4);

    // Length byte.
    if backtick && data.is_empty() {
        out.push(b'`');
    } else {
        out.push(b' ' + data.len() as u8);
    }

    let mut leftchar: u32 = 0;
    let mut leftbits: u32 = 0;
    let mut i = 0usize;
    let mut bin_len = data.len() as isize;
    // CPython loops while `bin_len > 0 || leftbits != 0`, consuming one input
    // byte (or a padding zero) per iteration.
    while bin_len > 0 || leftbits != 0 {
        if bin_len > 0 {
            leftchar = (leftchar << 8) | data[i] as u32;
            i += 1;
        } else {
            leftchar <<= 8;
        }
        leftbits += 8;
        while leftbits >= 6 {
            let this_ch = ((leftchar >> (leftbits - 6)) & 0x3f) as u8;
            leftbits -= 6;
            if backtick && this_ch == 0 {
                out.push(b'`');
            } else {
                out.push(this_ch + b' ');
            }
        }
        bin_len -= 1;
    }
    out.push(b'\n');
    Ok(out)
}

/// Encode with the default (space) convention: `binascii.b2a_uu(data)`.
pub fn b2a_uu_default(data: &[u8]) -> Result<Vec<u8>, UuError> {
    b2a_uu(data, false)
}

/// Decode one uuencoded line, matching `binascii.a2b_uu(line)`.
///
/// The line may include its trailing newline. Short lines are zero-padded to
/// the length their first byte declares; `` ` `` is accepted as a zero digit.
pub fn a2b_uu(line: &[u8]) -> Result<Vec<u8>, UuError> {
    if line.is_empty() {
        return Err(UuError::MissingLength);
    }
    // First byte: the binary length.
    let bin_len_total = (line[0].wrapping_sub(b' ') & 0o77) as usize;
    let rest = &line[1..];
    let mut out = Vec::with_capacity(bin_len_total);

    let mut leftchar: u32 = 0;
    let mut leftbits: u32 = 0;
    let mut bin_len = bin_len_total as isize;
    let mut pos = 0usize; // index into `rest`
    while bin_len > 0 {
        // `ascii_len > 0` ? next char : 0
        let this_ch = if pos < rest.len() {
            let c = rest[pos];
            if c == b'\n' || c == b'\r' {
                0
            } else if c < b' ' || c > b' ' + 64 {
                return Err(UuError::IllegalChar);
            } else {
                (c - b' ') & 0o77
            }
        } else {
            0
        };
        pos += 1;
        leftchar = (leftchar << 6) | this_ch as u32;
        leftbits += 6;
        if leftbits >= 8 {
            leftbits -= 8;
            out.push(((leftchar >> leftbits) & 0xff) as u8);
            leftchar &= (1 << leftbits) - 1;
            bin_len -= 1;
        }
    }
    // Anything left on the line must be whitespace.
    while pos < rest.len() {
        let c = rest[pos];
        pos += 1;
        if c != b' ' && c != b' ' + 64 && c != b'\n' && c != b'\r' {
            return Err(UuError::TrailingGarbage);
        }
    }
    Ok(out)
}

// ----------------------------------------------------------------------------
// File envelope — `begin <mode> <name>` … body … `end`.
// ----------------------------------------------------------------------------

/// A decoded uuencode file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UuFile {
    /// The octal file mode from the `begin` line (e.g. `0o644`).
    pub mode: u32,
    /// The file name from the `begin` line.
    pub name: String,
    /// The decoded bytes.
    pub data: Vec<u8>,
}

/// Encode `data` as a complete uuencode file:
/// `begin <mode> <name>`, 45-byte body lines, a zero-length terminator line,
/// then `end`. `mode` is written in octal, as `uuencode(1)` does.
pub fn uuencode(data: &[u8], mode: u32, name: &str, backtick: bool) -> String {
    let mut out = String::new();
    push_begin(&mut out, mode, name);
    for chunk in data.chunks(MAX_LINE) {
        // chunk.len() <= 45, so b2a_uu cannot fail.
        if let Ok(line) = b2a_uu(chunk, backtick) {
            push_ascii(&mut out, &line);
        }
    }
    // Zero-length terminator line (a single length-0 byte), then `end`.
    out.push(if backtick { '`' } else { ' ' });
    out.push('\n');
    out.push_str("end\n");
    out
}

fn push_begin(out: &mut String, mode: u32, name: &str) {
    out.push_str("begin ");
    // octal mode, at least 3 digits
    let mut digits = [0u8; 12];
    let mut n = mode;
    let mut k = 0;
    loop {
        digits[k] = b'0' + (n & 0o7) as u8;
        k += 1;
        n >>= 3;
        if n == 0 {
            break;
        }
    }
    while k < 3 {
        digits[k] = b'0';
        k += 1;
    }
    while k > 0 {
        k -= 1;
        out.push(digits[k] as char);
    }
    out.push(' ');
    out.push_str(name);
    out.push('\n');
}

fn push_ascii(out: &mut String, bytes: &[u8]) {
    for &b in bytes {
        out.push(b as char);
    }
}

/// Decode a complete uuencode file: skip until the first `begin ` line, decode
/// body lines until a zero-length line or `end`, and return the file's mode,
/// name and bytes.
pub fn uudecode(text: &str) -> Result<UuFile, UuError> {
    let mut lines = text.split_inclusive('\n');

    // Find the `begin` line.
    let (mode, name) = loop {
        let line = lines.next().ok_or(UuError::MissingBegin)?;
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if let Some(rest) = trimmed.strip_prefix("begin ") {
            break parse_begin(rest)?;
        }
    };

    let mut data = Vec::new();
    for line in lines {
        let raw = line.trim_end_matches(['\n', '\r']);
        if raw == "end" {
            break;
        }
        if raw.is_empty() {
            continue;
        }
        let decoded = a2b_uu(line.as_bytes())?;
        if decoded.is_empty() {
            // Zero-length terminator line.
            continue;
        }
        data.extend_from_slice(&decoded);
    }

    Ok(UuFile { mode, name, data })
}

fn parse_begin(rest: &str) -> Result<(u32, String), UuError> {
    let rest = rest.trim_start_matches(' ');
    let sp = rest.find(' ').ok_or(UuError::BadBegin)?;
    let (mode_str, name) = rest.split_at(sp);
    let name = String::from(&name[1..]);
    if mode_str.is_empty() || !mode_str.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return Err(UuError::BadBegin);
    }
    let mut mode: u32 = 0;
    for b in mode_str.bytes() {
        mode = mode
            .checked_mul(8)
            .and_then(|m| m.checked_add((b - b'0') as u32))
            .ok_or(UuError::BadBegin)?;
    }
    if name.is_empty() {
        return Err(UuError::BadBegin);
    }
    Ok((mode, name))
}
