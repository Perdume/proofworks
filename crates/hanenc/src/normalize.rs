//! Unicode 17.0 normalization forms NFC, NFD, NFKC and NFKD (UAX #15).
//!
//! macOS stores and sends Hangul file names decomposed (NFD): `한` arrives as the three jamo
//! `ᄒ ᅡ ᆫ` and Windows shows them apart. [`nfc`] puts them back together. The compatibility
//! forms fold full-width digits and letters, circled numbers and ligatures (`０１０`→`010`,
//! `⑳`→`20`, `ﬁ`→`fi`).
//!
//! The tables come from UnicodeData.txt and DerivedNormalizationProps.txt 17.0.0. The gate
//! checks every scalar value against ICU (Node 22, ICU 78) and every line of
//! NormalizationTest-17.0.0.txt.

use alloc::string::String;
use alloc::vec::Vec;

use crate::tables::norm as t;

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

/// A quick-check answer (UAX #15 section 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IsNormalized {
    /// Certainly normalized.
    Yes,
    /// Certainly not.
    No,
    /// Only normalizing can tell.
    Maybe,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    C,
    D,
    KC,
    KD,
}

impl Form {
    fn compat(self) -> bool {
        matches!(self, Form::KC | Form::KD)
    }
    fn composed(self) -> bool {
        matches!(self, Form::C | Form::KC)
    }
}

fn lookup<'a>(cps: &[u32], locs: &[u32], pool: &'a [char], cp: u32) -> Option<&'a [char]> {
    let i = cps.binary_search(&cp).ok()?;
    let loc = locs[i] as usize;
    Some(&pool[loc >> 8..(loc >> 8) + (loc & 0xFF)])
}

fn decompose(c: char, compat: bool, out: &mut Vec<char>) {
    let cp = c as u32;
    if cp < 0xA0 {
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
    if compat {
        if let Some(seq) = lookup(&t::COMPAT_CP, &t::COMPAT_LOC, &t::COMPAT_POOL, cp) {
            out.extend_from_slice(seq);
            return;
        }
    }
    match lookup(&t::CANON_CP, &t::CANON_LOC, &t::CANON_POOL, cp) {
        Some(seq) => out.extend_from_slice(seq),
        None => out.push(c),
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

/// Canonical ordering of each run of non-starters, then (for C forms) canonical composition.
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

fn qc_char(c: char, form: Form) -> IsNormalized {
    let cp = c as u32;
    let v = match form {
        Form::D | Form::KD => {
            if cp < 0xA0 {
                return IsNormalized::Yes;
            }
            let mut tmp = Vec::new();
            decompose(c, form.compat(), &mut tmp);
            return if tmp.len() == 1 && tmp[0] == c { IsNormalized::Yes } else { IsNormalized::No };
        }
        Form::C => run_value(&t::NFC_QC_STARTS, &t::NFC_QC_VALUES, cp),
        Form::KC => run_value(&t::NFKC_QC_STARTS, &t::NFKC_QC_VALUES, cp),
    };
    match v {
        0 => IsNormalized::Yes,
        1 => IsNormalized::No,
        _ => IsNormalized::Maybe,
    }
}

fn quick_check(s: &str, form: Form) -> IsNormalized {
    let mut last = 0u8;
    let mut result = IsNormalized::Yes;
    for c in s.chars() {
        if (c as u32) < 0xA0 {
            last = 0;
            continue;
        }
        let cc = ccc(c);
        if cc != 0 && last > cc {
            return IsNormalized::No;
        }
        match qc_char(c, form) {
            IsNormalized::No => return IsNormalized::No,
            IsNormalized::Maybe => result = IsNormalized::Maybe,
            IsNormalized::Yes => {}
        }
        last = cc;
    }
    result
}

fn normalize(s: &str, form: Form) -> String {
    if quick_check(s, form) == IsNormalized::Yes {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    let mut buf: Vec<char> = Vec::new();
    // Normalize segment by segment: a segment ends before a character that is a starter in
    // the decomposed text, so buffers stay short on long inputs.
    let mut dec = Vec::new();
    for c in s.chars() {
        dec.clear();
        decompose(c, form.compat(), &mut dec);
        for &d in &dec {
            if ccc(d) == 0 && !buf.is_empty() && !(form.composed() && could_combine_backwards(d)) {
                reorder_and_compose(&mut buf, form.composed());
                out.extend(buf.drain(..));
            }
            buf.push(d);
        }
    }
    reorder_and_compose(&mut buf, form.composed());
    out.extend(buf.drain(..));
    out
}

/// Starters that can compose with a preceding starter (Hangul V and T jamo and the starters
/// that are the second half of a primary composite, all NFC_QC=Maybe).
fn could_combine_backwards(c: char) -> bool {
    run_value(&t::NFC_QC_STARTS, &t::NFC_QC_VALUES, c as u32) == 2
}

/// `s` in Normalization Form C (canonical composition).
pub fn nfc(s: &str) -> String {
    normalize(s, Form::C)
}

/// `s` in Normalization Form D (canonical decomposition).
pub fn nfd(s: &str) -> String {
    normalize(s, Form::D)
}

/// `s` in Normalization Form KC (compatibility decomposition, canonical composition).
pub fn nfkc(s: &str) -> String {
    normalize(s, Form::KC)
}

/// `s` in Normalization Form KD (compatibility decomposition).
pub fn nfkd(s: &str) -> String {
    normalize(s, Form::KD)
}

/// Whether `s` is in NFC.
pub fn is_nfc(s: &str) -> bool {
    match quick_check(s, Form::C) {
        IsNormalized::Yes => true,
        IsNormalized::No => false,
        IsNormalized::Maybe => nfc(s) == s,
    }
}

/// Whether `s` is in NFD.
pub fn is_nfd(s: &str) -> bool {
    quick_check(s, Form::D) == IsNormalized::Yes
}

/// NFC quick check: `Maybe` means only [`nfc`] can tell.
pub fn quick_check_nfc(s: &str) -> IsNormalized {
    quick_check(s, Form::C)
}
