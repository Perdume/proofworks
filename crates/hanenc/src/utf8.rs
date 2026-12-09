//! UTF-8 with the WHATWG decoder's error handling (one U+FFFD per maximal invalid subpart,
//! which is also what Rust's `from_utf8_lossy` does).

use alloc::string::String;

use crate::Decoded;

/// The UTF-8 byte order mark.
pub const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Decodes `bytes` as UTF-8, replacing each maximal invalid subpart with U+FFFD. A leading
/// byte order mark is kept as U+FEFF; strip it first if you do not want it.
pub fn decode(bytes: &[u8]) -> Decoded {
    let mut out = Decoded { text: String::with_capacity(bytes.len()), ..Decoded::default() };
    let mut offset = 0;
    for chunk in bytes.utf8_chunks() {
        out.text.push_str(chunk.valid());
        offset += chunk.valid().len();
        if !chunk.invalid().is_empty() {
            out.error_at(offset);
            offset += chunk.invalid().len();
        }
    }
    out
}

/// Number of characters of two or more bytes in valid UTF-8 `s`.
pub fn multibyte_chars(s: &str) -> usize {
    s.chars().filter(|c| !c.is_ascii()).count()
}

/// `s` as UTF-8 with a byte order mark in front (what Excel needs to read a CSV as UTF-8).
pub fn encode_with_bom(s: &str) -> alloc::vec::Vec<u8> {
    let mut v = alloc::vec::Vec::with_capacity(s.len() + 3);
    v.extend_from_slice(BOM);
    v.extend_from_slice(s.as_bytes());
    v
}
