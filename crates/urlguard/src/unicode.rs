//! Unicode data lookups (Unicode 18.0.0) and NFC normalization.
//!
//! Everything here reads the generated tables in `tables.rs`; nothing calls
//! out to the platform, so results are the same on every target.

use crate::tables::*;
use alloc::vec::Vec;

/// UTS #46 status of a code point (Unicode 18.0.0 IdnaMappingTable).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum IdnaStatus {
    Valid,
    Mapped,
    Deviation,
    Disallowed,
    Ignored,
}

fn last_le(starts: &[u32], c: u32) -> usize {
    // index of the last start <= c; starts[0] == 0
    match starts.binary_search(&c) {
        Ok(i) => i,
        Err(i) => i - 1,
    }
}

/// Status and, for `Mapped`, the mapping.
pub(crate) fn idna_lookup(c: char) -> (IdnaStatus, &'static str) {
    let i = last_le(&IDNA_START, c as u32);
    let v = IDNA_VAL[i];
    let st = match v >> 29 {
        0 => IdnaStatus::Valid,
        1 => IdnaStatus::Mapped,
        2 => IdnaStatus::Deviation,
        3 => IdnaStatus::Disallowed,
        _ => IdnaStatus::Ignored,
    };
    let off = ((v >> 8) & 0x1F_FFFF) as usize;
    let len = (v & 0xFF) as usize;
    (st, &IDNA_MAP[off..off + len])
}

fn range_lookup<T: Copy>(table: &[(u32, u32, T)], c: u32) -> Option<T> {
    let i = table.partition_point(|e| e.1 < c);
    match table.get(i) {
        Some(e) if e.0 <= c => Some(e.2),
        _ => None,
    }
}

pub(crate) fn ccc(c: char) -> u8 {
    range_lookup(&CCC, c as u32).unwrap_or(0)
}

pub(crate) fn is_mark(c: char) -> bool {
    let c = c as u32;
    let i = MARK.partition_point(|e| e.1 < c);
    matches!(MARK.get(i), Some(e) if e.0 <= c)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Joining {
    L,
    D,
    T,
    R,
    Other,
}

pub(crate) fn joining_type(c: char) -> Joining {
    match range_lookup(&JOINING, c as u32) {
        Some(1) => Joining::L,
        Some(2) => Joining::D,
        Some(3) => Joining::T,
        Some(4) => Joining::R,
        _ => Joining::Other,
    }
}

/// Bidi_Class, in the order of the generator's `BIDI` list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(clippy::upper_case_acronyms)]
pub(crate) enum Bidi {
    L,
    R,
    AL,
    AN,
    EN,
    ES,
    CS,
    ET,
    ON,
    BN,
    NSM,
    Other,
}

pub(crate) fn bidi_class(c: char) -> Bidi {
    let c = c as u32;
    let i = BIDI.partition_point(|e| e.0 <= c) - 1;
    match BIDI[i].1 {
        0 => Bidi::L,
        1 => Bidi::R,
        2 => Bidi::AL,
        3 => Bidi::AN,
        4 => Bidi::EN,
        5 => Bidi::ES,
        6 => Bidi::CS,
        7 => Bidi::ET,
        8 => Bidi::ON,
        9 => Bidi::BN,
        10 => Bidi::NSM,
        _ => Bidi::Other,
    }
}

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

fn decompose_into(c: char, out: &mut Vec<char>) {
    let u = c as u32;
    if (S_BASE..S_BASE + S_COUNT).contains(&u) {
        let s = u - S_BASE;
        out.push(char::from_u32(L_BASE + s / N_COUNT).unwrap_or(c));
        out.push(char::from_u32(V_BASE + (s % N_COUNT) / T_COUNT).unwrap_or(c));
        let t = s % T_COUNT;
        if t != 0 {
            out.push(char::from_u32(T_BASE + t).unwrap_or(c));
        }
        return;
    }
    match DECOMP.binary_search_by_key(&u, |e| e.0) {
        Ok(i) => {
            let (_, a, b) = DECOMP[i];
            if let Some(a) = char::from_u32(a) {
                decompose_into(a, out);
            }
            if b != 0 {
                if let Some(b) = char::from_u32(b) {
                    decompose_into(b, out);
                }
            }
        }
        Err(_) => out.push(c),
    }
}

fn compose_pair(a: char, b: char) -> Option<char> {
    let (ua, ub) = (a as u32, b as u32);
    if (L_BASE..L_BASE + L_COUNT).contains(&ua) && (V_BASE..V_BASE + V_COUNT).contains(&ub) {
        return char::from_u32(S_BASE + ((ua - L_BASE) * V_COUNT + (ub - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&ua)
        && (ua - S_BASE) % T_COUNT == 0
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&ub)
    {
        return char::from_u32(ua + (ub - T_BASE));
    }
    COMPOSE
        .binary_search_by(|e| (e.0, e.1).cmp(&(ua, ub)))
        .ok()
        .and_then(|i| char::from_u32(COMPOSE[i].2))
}

/// Unicode Normalization Form C.
pub(crate) fn nfc(input: &[char]) -> Vec<char> {
    let mut d: Vec<char> = Vec::with_capacity(input.len());
    for &c in input {
        decompose_into(c, &mut d);
    }
    // canonical ordering: stable insertion sort of each non-starter run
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
        // stable sort by combining class: O(n log n) even for long runs
        d[start..i].sort_by_key(|&c| ccc(c));
    }
    // canonical composition
    let mut out: Vec<char> = Vec::with_capacity(d.len());
    let mut starter: Option<usize> = None;
    let mut last_cc: i16 = -1; // -1: previous char is the starter itself
    for c in d {
        let cc = ccc(c) as i16;
        if let Some(sp) = starter {
            let blocked = last_cc != -1 && (last_cc == 0 || last_cc >= cc);
            if !blocked {
                if let Some(comp) = compose_pair(out[sp], c) {
                    out[sp] = comp;
                    continue;
                }
            }
        }
        if cc == 0 {
            starter = Some(out.len());
            last_cc = -1;
        } else {
            last_cc = cc;
        }
        out.push(c);
    }
    out
}
