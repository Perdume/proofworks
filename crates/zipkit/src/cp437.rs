//! IBM code page 437, the ZIP specification's default name encoding when
//! bit 11 is clear. Bytes below 0x80 are ASCII (as in Python's `cp437` codec
//! and Info-ZIP); the upper half is the table below.

use alloc::string::String;
use alloc::vec::Vec;

/// Upper half, 0x80..=0xFF, identical to Python's `bytes(range(128, 256)).decode("cp437")`.
pub const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// Decode CP437 bytes (never fails).
pub fn decode(bytes: &[u8]) -> String {
    let high: Vec<char> = HIGH.chars().collect();
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                b as char
            } else {
                high[(b - 0x80) as usize]
            }
        })
        .collect()
}

/// Encode to CP437, or `None` if a character has no CP437 byte.
pub fn encode(s: &str) -> Option<Vec<u8>> {
    s.chars()
        .map(|c| {
            if (c as u32) < 0x80 {
                Some(c as u8)
            } else {
                HIGH.chars().position(|h| h == c).map(|i| 0x80 + i as u8)
            }
        })
        .collect()
}
