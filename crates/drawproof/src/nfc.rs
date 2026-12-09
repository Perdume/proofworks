//! Unicode Normalization Form C (UAX #15), textbook algorithm, Unicode 15.1.0 tables generated
//! from Python's `unicodedata` (`research/drawproof/gen_tables.py`).
//!
//! Checked against `unicodedata.normalize('NFC', ...)` on 100,000 random strings
//! (`tests/nfc.rs`), and the tables are re-derived byte for byte by `make verify-full`.

use crate::nfc_tables::{CCC, COMPOSE, DECOMP, DECOMP_DATA};
use alloc::string::String;
use alloc::vec::Vec;

pub use crate::nfc_tables::UNICODE_VERSION;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn ccc(c: u32) -> u8 {
    if c < 0x300 {
        return 0;
    }
    match CCC.binary_search_by_key(&c, |&(cp, _)| cp) {
        Ok(i) => CCC[i].1,
        Err(_) => 0,
    }
}

fn decompose_into(c: u32, out: &mut Vec<u32>) {
    if (S_BASE..S_BASE + S_COUNT).contains(&c) {
        let s = c - S_BASE;
        out.push(L_BASE + s / N_COUNT);
        out.push(V_BASE + (s % N_COUNT) / T_COUNT);
        let t = s % T_COUNT;
        if t != 0 {
            out.push(T_BASE + t);
        }
        return;
    }
    if c < 0xC0 {
        out.push(c);
        return;
    }
    match DECOMP.binary_search_by_key(&c, |&(cp, _, _)| cp) {
        Ok(i) => {
            let (_, start, len) = DECOMP[i];
            out.extend_from_slice(&DECOMP_DATA[start as usize..start as usize + len as usize]);
        }
        Err(_) => out.push(c),
    }
}

fn compose(a: u32, b: u32) -> Option<u32> {
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return Some(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a)
        && (a - S_BASE) % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b)
    {
        return Some(a + (b - T_BASE));
    }
    COMPOSE.binary_search_by(|&(x, y, _)| (x, y).cmp(&(a, b))).ok().map(|i| COMPOSE[i].2)
}

/// `s` in Normalization Form C.
///
/// ```
/// // 홍 typed as conjoining jamo (as macOS file names and some keyboards produce it)
/// assert_eq!(drawproof::nfc("\u{1112}\u{1169}\u{11BC}"), "홍");
/// assert_eq!(drawproof::nfc("e\u{301}"), "é");
/// ```
pub fn nfc(s: &str) -> String {
    // Fast path: ASCII and text without anything that decomposes, composes or reorders.
    if s.bytes().all(|b| b < 0x80) {
        return String::from(s);
    }
    let mut d: Vec<u32> = Vec::with_capacity(s.len());
    for ch in s.chars() {
        decompose_into(ch as u32, &mut d);
    }
    // Canonical ordering: stable sort of every run of non-starters by combining class.
    let mut i = 0;
    while i < d.len() {
        if ccc(d[i]) == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < d.len() && ccc(d[i]) != 0 {
            i += 1;
        }
        d[start..i].sort_by_key(|&c| ccc(c));
    }
    // Canonical composition.
    let mut out: Vec<u32> = Vec::with_capacity(d.len());
    let mut starter: Option<usize> = None;
    let mut last: Option<u8> = None; // class of the last character kept after the starter
    for &c in &d {
        let cc = ccc(c);
        if let Some(sp) = starter {
            let blocked = matches!(last, Some(l) if l == 0 || l >= cc);
            if !blocked {
                if let Some(x) = compose(out[sp], c) {
                    out[sp] = x;
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(out.len());
            last = None;
        } else {
            last = Some(cc);
        }
        out.push(c);
    }
    out.into_iter().map(|c| char::from_u32(c).expect("tables hold scalar values")).collect()
}

/// Whether `s` is already in Normalization Form C.
pub fn is_nfc(s: &str) -> bool {
    nfc(s) == s
}
