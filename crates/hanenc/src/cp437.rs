//! CP437 (IBM PC / DOS Latin US): the encoding ZIP files assume for names without the UTF-8
//! flag. Every byte maps to a character, so decoding never fails; that is why CP949 and UTF-8
//! names turn into `╟ö╟╤` when a program assumes CP437.

use alloc::string::String;
use alloc::vec::Vec;

use crate::tables::cp437 as t;

/// The character byte `b` stands for.
pub fn decode_byte(b: u8) -> char {
    if b < 0x80 { b as char } else { t::HIGH[(b - 0x80) as usize] }
}

/// Decodes `bytes` (never fails).
pub fn decode(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| decode_byte(b)).collect()
}

/// The byte of `c` in CP437, if it has one.
pub fn encode_char(c: char) -> Option<u8> {
    if c.is_ascii() {
        return Some(c as u8);
    }
    t::HIGH.iter().position(|&h| h == c).map(|i| 0x80 + i as u8)
}

/// Encodes `s`, or `None` if some character is not in CP437.
pub fn encode(s: &str) -> Option<Vec<u8>> {
    s.chars().map(encode_char).collect()
}
