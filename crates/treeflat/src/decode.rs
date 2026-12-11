//! Bytes to text: UTF-8 (with or without BOM) and UTF-16 (BOM, or the NUL
//! bytes of ASCII text). Anything else, such as EUC-KR/CP949, is reported:
//! engines here take no dependency, so the caller converts it (hanenc) and
//! passes text to [`crate::read_str`].
use alloc::borrow::Cow;
use alloc::string::String;

/// How the bytes were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    /// UTF-8 starting with the byte order mark EF BB BF (dropped).
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Text handed to [`crate::read_str`]: decoded by the caller.
    Text,
}

impl Encoding {
    pub fn as_str(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf8Bom => "utf-8-bom",
            Encoding::Utf16Le => "utf-16le",
            Encoding::Utf16Be => "utf-16be",
            Encoding::Text => "text",
        }
    }
}

pub(crate) enum Decoded<'a> {
    Text {
        text: Cow<'a, str>,
        encoding: Encoding,
        bad_units: usize,
    },
    /// Not UTF-8: the line of the first byte that is not, and whether the
    /// bytes look like EUC-KR/CP949 (lead 0x81-0xFE, trail 0x41-0xFE).
    NotUtf8 {
        line: u32,
        cp949: bool,
    },
}

pub(crate) fn decode(b: &[u8]) -> Decoded<'_> {
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return utf8(rest, Encoding::Utf8Bom);
    }
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, false);
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, true);
    }
    if b.len() >= 4 {
        if b[0] == 0 && b[1] != 0 && b[2] == 0 && b[1] < 0x80 {
            return utf16(b, true);
        }
        if b[0] != 0 && b[1] == 0 && b[3] == 0 && b[0] < 0x80 {
            return utf16(b, false);
        }
    }
    utf8(b, Encoding::Utf8)
}

fn utf8(b: &[u8], encoding: Encoding) -> Decoded<'_> {
    match core::str::from_utf8(b) {
        Ok(s) => Decoded::Text { text: Cow::Borrowed(s), encoding, bad_units: 0 },
        Err(e) => {
            let at = e.valid_up_to();
            let line = 1 + b[..at].iter().filter(|&&c| c == b'\n').count() as u32;
            Decoded::NotUtf8 { line, cp949: looks_cp949(&b[at..]) }
        }
    }
}

/// Most non-ASCII bytes pair up as EUC-KR/CP949 (lead 0x81-0xFE, trail
/// 0x41-0xFE).
fn looks_cp949(b: &[u8]) -> bool {
    let (mut pairs, mut bad) = (0usize, 0usize);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c < 0x80 {
            i += 1;
        } else if (0x81..=0xFE).contains(&c) && i + 1 < b.len() && (0x41..=0xFE).contains(&b[i + 1]) {
            pairs += 1;
            i += 2;
        } else {
            bad += 1;
            i += 1;
        }
    }
    pairs > 0 && bad * 10 <= pairs
}

fn utf16(b: &[u8], big: bool) -> Decoded<'_> {
    let units = b
        .chunks_exact(2)
        .map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) });
    let mut text = String::with_capacity(b.len() / 2 * 3);
    let mut bad = 0;
    for r in char::decode_utf16(units) {
        match r {
            Ok(c) => text.push(c),
            Err(_) => {
                bad += 1;
                text.push('\u{FFFD}');
            }
        }
    }
    if b.len() % 2 == 1 {
        // A last odd byte is half a code unit.
        bad += 1;
        text.push('\u{FFFD}');
    }
    let encoding = if big { Encoding::Utf16Be } else { Encoding::Utf16Le };
    Decoded::Text { text: Cow::Owned(text), encoding, bad_units: bad }
}

/// The `encoding` of an XML declaration at the start of `b` (`<?xml
/// version="1.0" encoding="EUC-KR"?>`), as written.
pub(crate) fn declared(b: &[u8]) -> Option<&str> {
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    let start = b.iter().position(|c| !c.is_ascii_whitespace())?;
    let b = &b[start..];
    if !b.starts_with(b"<?xml") {
        return None;
    }
    let end = b.windows(2).position(|w| w == b"?>")?;
    let decl = core::str::from_utf8(&b[..end]).ok()?;
    let at = decl.find("encoding")?;
    let rest = decl[at + 8..].trim_start().strip_prefix('=')?.trim_start();
    let q = rest.chars().next().filter(|&q| q == '"' || q == '\'')?;
    let rest = &rest[1..];
    Some(&rest[..rest.find(q)?])
}

/// EUC-KR, CP949 and their other names, as a declaration may spell them.
pub(crate) fn is_korean_legacy(name: &str) -> bool {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    matches!(
        n.as_str(),
        "euckr" | "cp949" | "ms949" | "uhc" | "ksc56011987" | "ksc5601" | "windows949" | "xwindows949" | "korean"
    )
}
