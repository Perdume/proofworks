//! Unicode canonical decomposition (NFD), as `String.prototype.normalize('NFD')`.
//!
//! es-hangul's jamo extractors normalize their whole input to NFD, and `getChoseong` with
//! `keepNonHangul` returns everything that is not Hangul in that form (`é` comes back as `e` plus
//! U+0301). The tables are UnicodeData.txt 17.0.0; the gate checks every scalar value against
//! Node 22 (ICU 78, Unicode 17).

use alloc::string::String;
use alloc::vec::Vec;

use crate::tables as t;

/// Unicode version of the decomposition data.
pub const UNICODE_VERSION: (u8, u8, u8) = (17, 0, 0);

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = 21 * T_COUNT;
const S_COUNT: u32 = 19 * N_COUNT;

/// Canonical_Combining_Class of `c`.
pub fn ccc(c: char) -> u8 {
    let cp = c as u32;
    if cp < 0x300 {
        return 0;
    }
    match t::CCC_STARTS.binary_search(&cp) {
        Ok(i) => t::CCC_VALUES[i],
        Err(i) => t::CCC_VALUES[i - 1],
    }
}

/// Push the full canonical decomposition of `c`.
fn decompose_into(c: char, out: &mut Vec<char>) {
    let cp = c as u32;
    if (S_BASE..S_BASE + S_COUNT).contains(&cp) {
        let s = cp - S_BASE;
        let l = char::from_u32(L_BASE + s / N_COUNT);
        let v = char::from_u32(V_BASE + (s % N_COUNT) / T_COUNT);
        let tt = s % T_COUNT;
        out.extend(l);
        out.extend(v);
        if tt != 0 {
            out.extend(char::from_u32(T_BASE + tt));
        }
        return;
    }
    if cp >= 0xC0 {
        if let Ok(i) = t::DECOMP_KEYS.binary_search(&cp) {
            let (a, b) = (t::DECOMP_OFFS[i] as usize, t::DECOMP_OFFS[i + 1] as usize);
            out.extend_from_slice(&t::DECOMP_CHARS[a..b]);
            return;
        }
    }
    out.push(c);
}

/// `s.normalize('NFD')`.
pub fn nfd(s: &str) -> String {
    if s.is_ascii() {
        return String::from(s);
    }
    let mut buf: Vec<char> = Vec::with_capacity(s.len());
    for c in s.chars() {
        let start = buf.len();
        decompose_into(c, &mut buf);
        // Canonical ordering: bubble each new non-starter left past higher classes.
        for i in start..buf.len() {
            let cc = ccc(buf[i]);
            if cc == 0 {
                continue;
            }
            let mut j = i;
            while j > 0 {
                let prev = ccc(buf[j - 1]);
                if prev == 0 || prev <= cc {
                    break;
                }
                buf.swap(j - 1, j);
                j -= 1;
            }
        }
    }
    buf.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples() {
        assert_eq!(nfd("한글"), "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}");
        assert_eq!(nfd("é"), "e\u{301}");
        assert_eq!(nfd("\u{2000}"), "\u{2002}");
        assert_eq!(nfd("a\u{301}\u{316}"), "a\u{316}\u{301}");
        assert_eq!(nfd("ㄱ"), "ㄱ");
        assert_eq!(nfd("\u{1E0A}\u{323}"), "D\u{323}\u{307}");
    }
}
