//! Bytes to text. KakaoTalk writes UTF-8 (PC exports with a byte order mark);
//! UTF-16 with a byte order mark is accepted too. Old CP949 files are the
//! caller's job (decode them first, for example with `hanenc`, and call
//! [`crate::parse_str`]); here invalid UTF-8 becomes U+FFFD and is counted.

use alloc::borrow::Cow;
use alloc::string::String;

/// How the bytes were decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Encoding {
    Utf8,
    /// UTF-8 starting with EF BB BF.
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Not valid UTF-8: this many invalid sequences became U+FFFD.
    /// Usually a CP949 file; decode it first.
    Utf8Lossy {
        replaced: u32,
    },
    /// Text handed over as `&str`.
    Text,
}

impl Encoding {
    pub fn id(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf8Bom => "utf-8-bom",
            Encoding::Utf16Le => "utf-16le",
            Encoding::Utf16Be => "utf-16be",
            Encoding::Utf8Lossy { .. } => "utf-8-lossy",
            Encoding::Text => "text",
        }
    }
}

pub(crate) fn decode(bytes: &[u8]) -> (Cow<'_, str>, Encoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let (t, e) = utf8(rest);
        return (
            t,
            if e == Encoding::Utf8 {
                Encoding::Utf8Bom
            } else {
                e
            },
        );
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return (Cow::Owned(utf16(rest, false)), Encoding::Utf16Le);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return (Cow::Owned(utf16(rest, true)), Encoding::Utf16Be);
    }
    utf8(bytes)
}

fn utf8(bytes: &[u8]) -> (Cow<'_, str>, Encoding) {
    match core::str::from_utf8(bytes) {
        Ok(s) => (Cow::Borrowed(s), Encoding::Utf8),
        Err(_) => {
            let s = String::from_utf8_lossy(bytes);
            // Count the replacement characters that were not in the input.
            let had = count_fffd_bytes(bytes);
            let now = s.matches('\u{FFFD}').count() as u32;
            (
                Cow::Owned(s.into_owned()),
                Encoding::Utf8Lossy {
                    replaced: now.saturating_sub(had),
                },
            )
        }
    }
}

fn count_fffd_bytes(bytes: &[u8]) -> u32 {
    bytes
        .windows(3)
        .filter(|w| *w == [0xEF, 0xBF, 0xBD])
        .count() as u32
}

fn utf16(bytes: &[u8], be: bool) -> String {
    let units = bytes.chunks(2).map(|c| {
        if c.len() == 2 {
            if be {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        } else {
            0xFFFD
        }
    });
    char::decode_utf16(units)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}
