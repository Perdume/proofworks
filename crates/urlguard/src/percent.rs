//! Percent-encode sets and percent-decoding (WHATWG URL Standard, section 1.3).

use alloc::string::String;
use alloc::vec::Vec;

/// A percent-encode set. Every set contains the C0 controls and all code
/// points above U+007E; the sets differ only on printable ASCII.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EncodeSet {
    /// C0 control percent-encode set.
    C0Control,
    /// Fragment percent-encode set.
    Fragment,
    /// Query percent-encode set.
    Query,
    /// Special-query percent-encode set.
    SpecialQuery,
    /// Path percent-encode set.
    Path,
    /// Userinfo percent-encode set.
    Userinfo,
    /// Component percent-encode set.
    Component,
}

impl EncodeSet {
    /// Is `c` in this set?
    pub fn contains(self, c: char) -> bool {
        let u = c as u32;
        if !(0x20..=0x7E).contains(&u) {
            return true;
        }
        let b = u as u8;
        let fragment = matches!(b, b' ' | b'"' | b'<' | b'>' | b'`');
        let query = matches!(b, b' ' | b'"' | b'#' | b'<' | b'>');
        let path_extra = matches!(b, b'?' | b'^' | b'`' | b'{' | b'}');
        let userinfo_extra = matches!(b, b'/' | b':' | b';' | b'=' | b'@' | b'['..=b'^' | b'|');
        let component_extra = matches!(b, b'$'..=b'&' | b'+' | b',');
        match self {
            EncodeSet::C0Control => false,
            EncodeSet::Fragment => fragment,
            EncodeSet::Query => query,
            EncodeSet::SpecialQuery => query || b == b'\'',
            EncodeSet::Path => query || path_extra,
            EncodeSet::Userinfo => query || path_extra || userinfo_extra,
            EncodeSet::Component => query || path_extra || userinfo_extra || component_extra,
        }
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// UTF-8 percent-encode one code point with `set`, appending to `out`.
pub fn encode_char(c: char, set: EncodeSet, out: &mut String) {
    if set.contains(c) {
        let mut buf = [0u8; 4];
        for &b in c.encode_utf8(&mut buf).as_bytes() {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    } else {
        out.push(c);
    }
}

/// UTF-8 percent-encode a string with `set`.
pub fn encode(s: &str, set: EncodeSet) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        encode_char(c, set, &mut out);
    }
    out
}

fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode bytes: every `%XX` becomes byte 0xXX, everything else is kept.
pub fn decode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%' && i + 2 < input.len() {
            if let (Some(h), Some(l)) = (hexval(input[i + 1]), hexval(input[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(input[i]);
        i += 1;
    }
    out
}
