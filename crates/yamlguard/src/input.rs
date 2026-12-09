//! Byte input: encoding detection (YAML 1.2 §5.2) and character checks.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, ErrorKind, Mark, Result};

/// The character encoding of a YAML byte stream (YAML 1.2 §5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Utf32Le,
    Utf32Be,
}

/// Detect the encoding from the first four bytes, as YAML 1.2 §5.2 says:
/// a byte order mark, or the position of the zero bytes around the first
/// ASCII character. Everything else is UTF-8.
pub fn detect_encoding(b: &[u8]) -> Encoding {
    let at = |i: usize| b.get(i).copied();
    match (at(0), at(1), at(2), at(3)) {
        (Some(0), Some(0), Some(0xFE), Some(0xFF)) => Encoding::Utf32Be,
        (Some(0), Some(0), Some(0), Some(_)) => Encoding::Utf32Be,
        (Some(0xFF), Some(0xFE), Some(0), Some(0)) => Encoding::Utf32Le,
        (Some(_), Some(0), Some(0), Some(0)) => Encoding::Utf32Le,
        (Some(0xFE), Some(0xFF), _, _) => Encoding::Utf16Be,
        (Some(0), Some(_), _, _) => Encoding::Utf16Be,
        (Some(0xFF), Some(0xFE), _, _) => Encoding::Utf16Le,
        (Some(_), Some(0), _, _) => Encoding::Utf16Le,
        _ => Encoding::Utf8,
    }
}

fn bad(index: usize, msg: String) -> Error {
    Error::new(ErrorKind::Encoding, Mark { index, line: 0, column: 0 }, msg)
}

/// Decode a byte stream to text. A leading byte order mark is kept (the
/// scanner skips it); line/column of errors here are not known, so the mark
/// carries only the byte offset.
pub fn decode(b: &[u8]) -> Result<String> {
    match detect_encoding(b) {
        Encoding::Utf8 => match core::str::from_utf8(b) {
            Ok(s) => Ok(String::from(s)),
            Err(e) => Err(bad(e.valid_up_to(), format!("invalid UTF-8 at byte {}", e.valid_up_to()))),
        },
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let le = detect_encoding(b) == Encoding::Utf16Le;
            if b.len() % 2 != 0 {
                return Err(bad(b.len() - 1, String::from("UTF-16 input has an odd number of bytes")));
            }
            let units = b.chunks(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) });
            let mut out = String::with_capacity(b.len() / 2);
            for (i, r) in char::decode_utf16(units).enumerate() {
                match r {
                    Ok(c) => out.push(c),
                    Err(_) => return Err(bad(i * 2, format!("unpaired UTF-16 surrogate at byte {}", i * 2))),
                }
            }
            Ok(out)
        }
        Encoding::Utf32Le | Encoding::Utf32Be => {
            let le = detect_encoding(b) == Encoding::Utf32Le;
            if b.len() % 4 != 0 {
                return Err(bad(b.len() - b.len() % 4, String::from("UTF-32 input length is not a multiple of 4")));
            }
            let mut out = String::with_capacity(b.len() / 4);
            for (i, c) in b.chunks(4).enumerate() {
                let v = if le { u32::from_le_bytes([c[0], c[1], c[2], c[3]]) } else { u32::from_be_bytes([c[0], c[1], c[2], c[3]]) };
                match char::from_u32(v) {
                    Some(ch) => out.push(ch),
                    None => return Err(bad(i * 4, format!("invalid UTF-32 code point U+{v:X} at byte {}", i * 4))),
                }
            }
            Ok(out)
        }
    }
}

/// `c-printable` (YAML 1.2 production 1).
#[inline]
pub fn is_printable(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\x20'..='\x7E' | '\u{85}' | '\u{A0}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// `nb-json` plus line breaks: what quoted scalars may contain.
#[inline]
pub fn is_json_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\x20'..)
}

/// Collect the text as characters, rejecting characters no YAML stream may
/// hold (C0 controls other than tab/LF/CR). Characters that are allowed only
/// inside quoted scalars (DEL, C1 controls, U+FFFE/U+FFFF) pass here and are
/// checked by the scanner, which knows the context.
pub fn chars(text: &str) -> Result<Vec<char>> {
    let mut v = Vec::with_capacity(text.len());
    let (mut line, mut col) = (0usize, 0usize);
    for (i, c) in text.char_indices() {
        if !is_json_char(c) {
            return Err(Error::new(
                ErrorKind::Encoding,
                Mark { index: i, line, column: col },
                format!("control character U+{:04X} is not allowed in YAML", c as u32),
            ));
        }
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
        v.push(c);
    }
    Ok(v)
}
