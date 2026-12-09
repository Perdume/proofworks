//! UTF-16 little and big endian, with the WHATWG decoder's error handling: a lone surrogate
//! or a dangling odd byte becomes U+FFFD.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Decoded;

/// Byte order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Endian {
    /// Little endian (what Windows writes as "Unicode").
    Little,
    /// Big endian.
    Big,
}

/// Decodes `bytes` as UTF-16. A byte order mark is not removed; strip it first.
pub fn decode(bytes: &[u8], endian: Endian) -> Decoded {
    let mut out = Decoded { text: String::with_capacity(bytes.len()), ..Decoded::default() };
    let unit = |i: usize| -> u16 {
        let (a, b) = (bytes[i], bytes[i + 1]);
        match endian {
            Endian::Little => u16::from_le_bytes([a, b]),
            Endian::Big => u16::from_be_bytes([a, b]),
        }
    };
    let mut i = 0;
    while i + 1 < bytes.len() {
        let u = unit(i);
        if (0xD800..0xDC00).contains(&u) {
            if i + 3 < bytes.len() {
                let v = unit(i + 2);
                if (0xDC00..0xE000).contains(&v) {
                    let cp = 0x10000 + (((u as u32) - 0xD800) << 10) + ((v as u32) - 0xDC00);
                    out.text.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    i += 4;
                    continue;
                }
            }
            out.error_at(i);
        } else if (0xDC00..0xE000).contains(&u) {
            out.error_at(i);
        } else {
            out.text.push(char::from_u32(u as u32).unwrap_or('\u{FFFD}'));
        }
        i += 2;
    }
    if i < bytes.len() {
        out.error_at(i);
    }
    out
}

/// Encodes `s` as UTF-16, with a byte order mark in front if `bom`.
pub fn encode(s: &str, endian: Endian, bom: bool) -> Vec<u8> {
    let mut v = Vec::with_capacity(s.len() * 2 + 2);
    let mut put = |u: u16| match endian {
        Endian::Little => v.extend_from_slice(&u.to_le_bytes()),
        Endian::Big => v.extend_from_slice(&u.to_be_bytes()),
    };
    if bom {
        put(0xFEFF);
    }
    let mut buf = [0u16; 2];
    for c in s.chars() {
        for &u in c.encode_utf16(&mut buf).iter() {
            put(u);
        }
    }
    v
}
