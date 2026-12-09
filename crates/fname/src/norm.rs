//! Unicode 17.0 canonical normalization, NFC and NFD (UAX #15).
//!
//! macOS hands out Hangul file names decomposed (NFD): `한` arrives as the three jamo
//! `ᄒ ᅡ ᆫ`, and Windows shows them apart. [`nfc`] puts them back together.
//!
//! The tables come from UnicodeData.txt and DerivedNormalizationProps.txt 17.0.0
//! (`research/fname/gen_tables.py`). The gate checks every scalar value against Node 22's
//! ICU 78 and, in `verify-full`, every line of NormalizationTest-17.0.0.txt.

use alloc::string::String;
use alloc::vec::Vec;

use crate::tables as t;

/// The Unicode version of the tables.
pub const UNICODE_VERSION: (u8, u8, u8) = (17, 0, 0);

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn run_value(starts: &[u32], values: &[u8], cp: u32) -> u8 {
    match starts.binary_search(&cp) {
        Ok(i) => values[i],
        Err(i) => values[i - 1],
    }
}

/// Canonical_Combining_Class of `c`.
#[inline]
pub fn ccc(c: char) -> u8 {
    let cp = c as u32;
    if cp < 0x300 { 0 } else { run_value(&t::CCC_STARTS, &t::CCC_VALUES, cp) }
}

fn nfc_qc(c: char) -> u8 {
    let cp = c as u32;
    if cp < 0x300 { 0 } else { run_value(&t::NFC_QC_STARTS, &t::NFC_QC_VALUES, cp) }
}

/// Appends the full canonical decomposition of `c` to `out`.
pub(crate) fn decompose(c: char, out: &mut Vec<char>) {
    let cp = c as u32;
    if cp < 0xC0 {
        out.push(c);
        return;
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&cp) {
        let s = cp - S_BASE;
        out.push(char::from_u32(L_BASE + s / N_COUNT).unwrap_or(c));
        out.push(char::from_u32(V_BASE + (s % N_COUNT) / T_COUNT).unwrap_or(c));
        if s % T_COUNT != 0 {
            out.push(char::from_u32(T_BASE + s % T_COUNT).unwrap_or(c));
        }
        return;
    }
    match t::CANON_CP.binary_search(&cp) {
        Ok(i) => {
            let loc = t::CANON_LOC[i] as usize;
            out.extend_from_slice(&t::CANON_POOL[loc >> 8..(loc >> 8) + (loc & 0xFF)]);
        }
        Err(_) => out.push(c),
    }
}

fn compose_pair(a: char, b: char) -> Option<char> {
    let (a, b) = (a as u32, b as u32);
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return char::from_u32(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a)
        && (a - S_BASE) % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b)
    {
        return char::from_u32(a + (b - T_BASE));
    }
    let key = ((a as u64) << 21) | b as u64;
    t::COMP_KEY.binary_search(&key).ok().map(|i| t::COMP_VAL[i])
}

/// Canonical ordering of each run of non-starters, then (if `compose`) canonical composition.
fn reorder_and_compose(buf: &mut Vec<char>, compose: bool) {
    let n = buf.len();
    let mut i = 0;
    while i < n {
        if ccc(buf[i]) == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && ccc(buf[i]) != 0 {
            i += 1;
        }
        let run = &mut buf[start..i];
        for j in 1..run.len() {
            let mut k = j;
            while k > 0 && ccc(run[k - 1]) > ccc(run[k]) {
                run.swap(k - 1, k);
                k -= 1;
            }
        }
    }
    if !compose || n < 2 {
        return;
    }
    let mut starter_pos = 0usize;
    let mut starter = buf[0];
    let mut last_class: u16 = if ccc(starter) == 0 { 0 } else { 256 };
    let mut comp_pos = 1usize;
    for decomp_pos in 1..n {
        let ch = buf[decomp_pos];
        let ch_class = ccc(ch) as u16;
        let composite = if last_class < ch_class || last_class == 0 { compose_pair(starter, ch) } else { None };
        match composite {
            Some(c) => {
                buf[starter_pos] = c;
                starter = c;
            }
            None => {
                if ch_class == 0 {
                    starter_pos = comp_pos;
                    starter = ch;
                }
                last_class = ch_class;
                buf[comp_pos] = ch;
                comp_pos += 1;
            }
        }
    }
    buf.truncate(comp_pos);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Qc {
    Yes,
    No,
    Maybe,
}

fn quick_check(s: &str, composed: bool) -> Qc {
    let mut last = 0u8;
    let mut result = Qc::Yes;
    let mut tmp = Vec::new();
    for c in s.chars() {
        if (c as u32) < 0xC0 {
            last = 0;
            continue;
        }
        let cc = ccc(c);
        if cc != 0 && last > cc {
            return Qc::No;
        }
        if composed {
            match nfc_qc(c) {
                1 => return Qc::No,
                2 => result = Qc::Maybe,
                _ => {}
            }
        } else {
            tmp.clear();
            decompose(c, &mut tmp);
            if tmp.len() != 1 || tmp[0] != c {
                return Qc::No;
            }
        }
        last = cc;
    }
    result
}

fn normalize(s: &str, composed: bool) -> String {
    if quick_check(s, composed) == Qc::Yes {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut buf: Vec<char> = Vec::new();
    let mut dec = Vec::new();
    // Segment by segment: a segment ends before a starter that cannot combine backwards.
    for c in s.chars() {
        dec.clear();
        decompose(c, &mut dec);
        for &d in &dec {
            if ccc(d) == 0 && !buf.is_empty() && !(composed && nfc_qc(d) == 2) {
                reorder_and_compose(&mut buf, composed);
                out.extend(buf.drain(..));
            }
            buf.push(d);
        }
    }
    reorder_and_compose(&mut buf, composed);
    out.extend(buf.drain(..));
    out
}

/// `s` in Normalization Form C (canonical composition).
pub fn nfc(s: &str) -> String {
    normalize(s, true)
}

/// `s` in Normalization Form D (canonical decomposition).
pub fn nfd(s: &str) -> String {
    normalize(s, false)
}

/// Whether `s` is in NFC.
pub fn is_nfc(s: &str) -> bool {
    match quick_check(s, true) {
        Qc::Yes => true,
        Qc::No => false,
        Qc::Maybe => nfc(s) == s,
    }
}

/// Whether `s` is in NFD.
pub fn is_nfd(s: &str) -> bool {
    quick_check(s, false) == Qc::Yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_round_trip() {
        let composed = "한글 보고서.hwp";
        let d = nfd(composed);
        assert_eq!(d.chars().count(), 3 + 3 + 1 + 2 + 2 + 2 + 4);
        assert!(!is_nfc(&d));
        assert_eq!(nfc(&d), composed);
        assert!(is_nfd(&d));
    }

    #[test]
    fn latin() {
        assert_eq!(nfc("e\u{301}"), "\u{e9}");
        assert_eq!(nfd("\u{e9}"), "e\u{301}");
        assert_eq!(nfc("\u{212B}"), "\u{C5}"); // ANGSTROM SIGN is a singleton decomposition
    }
}
