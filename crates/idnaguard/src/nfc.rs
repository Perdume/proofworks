//! Unicode normalization: NFC for Unicode 18.0.0 (UTS #46, IDNA2008) and the
//! reorder/compose half of NFKC for Unicode 3.2.0 (IDNA2003 nameprep).

use alloc::string::String;
use alloc::vec::Vec;

use crate::lookup::{in_set, pool_str, range_value};
use crate::props::ccc;
use crate::tables::{idna2003 as t32, ucd};

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

/// Pushes the Hangul syllable decomposition of `cp` if it is one.
#[inline]
pub(crate) fn hangul_decompose(cp: u32, out: &mut Vec<char>) -> bool {
    if !(S_BASE..S_BASE + S_COUNT).contains(&cp) {
        return false;
    }
    let s = cp - S_BASE;
    out.push(char::from_u32(L_BASE + s / N_COUNT).unwrap_or('\u{FFFD}'));
    out.push(char::from_u32(V_BASE + (s % N_COUNT) / T_COUNT).unwrap_or('\u{FFFD}'));
    let t = s % T_COUNT;
    if t != 0 {
        out.push(char::from_u32(T_BASE + t).unwrap_or('\u{FFFD}'));
    }
    true
}

#[inline]
fn hangul_compose(a: u32, b: u32) -> Option<char> {
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return char::from_u32(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a)
        && (a - S_BASE) % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b)
    {
        return char::from_u32(a + (b - T_BASE));
    }
    None
}

#[inline]
fn table_compose(keys: &[u64], vals: &[u32], a: char, b: char) -> Option<char> {
    let key = ((a as u64) << 21) | b as u64;
    match keys.binary_search(&key) {
        Ok(i) => char::from_u32(vals[i]),
        Err(_) => None,
    }
}

/// A normalization data set: combining classes and primary composites.
pub(crate) trait Data {
    fn ccc(c: char) -> u8;
    fn compose(a: char, b: char) -> Option<char>;
}

pub(crate) struct U18;
impl Data for U18 {
    #[inline]
    fn ccc(c: char) -> u8 {
        ccc(c)
    }
    #[inline]
    fn compose(a: char, b: char) -> Option<char> {
        hangul_compose(a as u32, b as u32)
            .or_else(|| table_compose(&ucd::COMP_KEY, &ucd::COMP_VAL, a, b))
    }
}

pub(crate) struct U32;
impl Data for U32 {
    #[inline]
    fn ccc(c: char) -> u8 {
        let cp = c as u32;
        if cp < 0x300 {
            0
        } else {
            range_value(&t32::CCC32_STARTS, &t32::CCC32_VALUES, cp)
        }
    }
    #[inline]
    fn compose(a: char, b: char) -> Option<char> {
        hangul_compose(a as u32, b as u32)
            .or_else(|| table_compose(&t32::COMP32_KEY, &t32::COMP32_VAL, a, b))
    }
}

/// Canonical ordering (stable sort of each run of non-starters by class) and
/// canonical composition, in place. `buf` must already be fully decomposed.
pub(crate) fn reorder_and_compose<D: Data>(buf: &mut Vec<char>) {
    // Canonical ordering: a stable sort of each run of non-starters by class.
    // Runs in real text are short and take an insertion sort; a long one (only
    // made up text has one, and the insertion sort is quadratic in its length)
    // takes the library's stable sort, which puts it in the same order.
    let n = buf.len();
    let mut i = 0;
    while i < n {
        if D::ccc(buf[i]) == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && D::ccc(buf[i]) != 0 {
            i += 1;
        }
        let run = &mut buf[start..i];
        if run.len() > 32 {
            run.sort_by_key(|&c| D::ccc(c));
            continue;
        }
        for j in 1..run.len() {
            let mut k = j;
            while k > 0 && D::ccc(run[k - 1]) > D::ccc(run[k]) {
                run.swap(k - 1, k);
                k -= 1;
            }
        }
    }
    if n < 2 {
        return;
    }
    // Canonical composition (UAX #15 sample algorithm).
    let mut starter_pos = 0usize;
    let mut starter = buf[0];
    let mut last_class: u16 = D::ccc(starter) as u16;
    if last_class != 0 {
        last_class = 256; // a leading non-starter blocks everything after it
    }
    let mut comp_pos = 1usize;
    for decomp_pos in 1..n {
        let ch = buf[decomp_pos];
        let ch_class = D::ccc(ch) as u16;
        let composite = if last_class < ch_class || last_class == 0 {
            D::compose(starter, ch)
        } else {
            None
        };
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

/// Pushes the full canonical decomposition of `c` (Unicode 18.0.0).
#[inline]
pub(crate) fn decompose_canonical(c: char, out: &mut Vec<char>) {
    let cp = c as u32;
    if cp < 0xC0 {
        out.push(c);
        return;
    }
    if hangul_decompose(cp, out) {
        return;
    }
    match ucd::DECOMP_CP.binary_search(&cp) {
        Ok(i) => {
            let loc = ucd::DECOMP_LOC[i];
            out.extend(
                pool_str(ucd::DECOMP_POOL, (loc >> 8) as usize, (loc & 0xFF) as usize).chars(),
            );
        }
        Err(_) => out.push(c),
    }
}

/// NFC quick check (UAX #15 section 9): `true` means the string is certainly NFC.
/// `false` means "maybe not"; callers then normalize.
#[inline]
pub fn quick_check_nfc(s: &str) -> bool {
    let mut last = 0u8;
    for c in s.chars() {
        let cp = c as u32;
        if cp < 0x300 || !in_set(&ucd::NFC_UNSAFE, cp) {
            last = 0;
            continue;
        }
        let cc = ccc(c);
        if cc != 0 && last > cc {
            return false;
        }
        if in_set(&ucd::NFC_QC_NOT_YES, cp) {
            return false;
        }
        last = cc;
    }
    true
}

/// Normalizes `s` to NFC (Unicode 18.0.0).
pub fn nfc(s: &str) -> String {
    if quick_check_nfc(s) {
        return String::from(s);
    }
    let mut buf = Vec::with_capacity(s.len());
    for c in s.chars() {
        decompose_canonical(c, &mut buf);
    }
    reorder_and_compose::<U18>(&mut buf);
    buf.into_iter().collect()
}

/// Whether `s` is in NFC (Unicode 18.0.0).
pub fn is_nfc(s: &str) -> bool {
    quick_check_nfc(s) || nfc(s) == s
}
