//! Unicode Normalization Form C exactly as `golang.org/x/text/unicode/norm`
//! (v0.31.0) computes it, since go-cty normalises every string value with it
//! (`cty.NormalizeString`).
//!
//! x/text differs from the textbook algorithm of UAX #15 in three observable
//! ways, all reproduced here because Terraform's values follow x/text:
//!
//! 1. Stream-safe text format: after more than 30 non-starters a U+034F
//!    COMBINING GRAPHEME JOINER is inserted.
//! 2. The composition loop only moves its "last starter" when the character
//!    right before a backward-combining character has class 0, so a starter
//!    that is not itself followed by such a character does not block a later
//!    composition (`o U+0B3E U+0321 U+0301` composes `o`+`U+0301`).
//! 3. Composition pairs are looked up with x/text's packed 16-bit key
//!    layout (see `combine`), so the table and the lookup use that key.
//!
//! Tables are generated from x/text (`tables_nfc.rs`). Ill-formed UTF-8
//! bytes pass through unchanged as inert starters.

use crate::tables_nfc::{CCC, COMPOSE, DECOMP, DECOMP_DATA, STREAM_SAFE};
use crate::unicode::decode_strict;
use alloc::vec::Vec;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

/// A decoded unit: a scalar value, or one ill-formed byte (tagged above the
/// Unicode range).
type Unit = u32;
const BAD: u32 = 0x8000_0000;
/// Combining grapheme joiner, inserted after 30 non-starters.
const CGJ: Unit = 0x034F;
const MAX_NON_STARTERS: u32 = 30;

fn is_hangul(u: Unit) -> bool {
    (S_BASE..S_BASE + S_COUNT).contains(&u)
}

fn ccc(u: Unit) -> u8 {
    if !(0x300..BAD).contains(&u) {
        return 0;
    }
    match CCC.binary_search_by_key(&u, |&(c, _)| c) {
        Ok(i) => CCC[i].1,
        Err(_) => 0,
    }
}

/// (leading non-starters, trailing non-starters, combines backward)
fn props(u: Unit) -> (u32, u32, bool) {
    if !(0x300..BAD).contains(&u) {
        return (0, 0, false);
    }
    if is_hangul(u) {
        return (0, if (u - S_BASE) % T_COUNT == 0 { 1 } else { 2 }, false);
    }
    match STREAM_SAFE.binary_search_by_key(&u, |&(c, _, _, _)| c) {
        Ok(i) => (
            STREAM_SAFE[i].1 as u32,
            STREAM_SAFE[i].2 as u32,
            STREAM_SAFE[i].3,
        ),
        Err(_) => (0, 0, false),
    }
}

fn decomposition(u: Unit) -> Option<&'static [u32]> {
    if !(0xC0..BAD).contains(&u) {
        return None;
    }
    DECOMP
        .binary_search_by_key(&u, |&(c, _, _)| c)
        .ok()
        .map(|i| {
            let (_, start, len) = DECOMP[i];
            &DECOMP_DATA[start as usize..start as usize + len as usize]
        })
}

/// x/text `combine`: lookup by x/text's packed key.
fn combine(a: Unit, b: Unit) -> Option<Unit> {
    if a >= BAD || b >= BAD {
        return None;
    }
    let key = ((a & 0xFFFF) << 16) | (b & 0xFFFF);
    COMPOSE
        .binary_search_by_key(&key, |&(k, _)| k)
        .ok()
        .map(|i| COMPOSE[i].1)
}

#[derive(Clone, Copy)]
struct Info {
    u: Unit,
    ccc: u8,
}

fn info(u: Unit) -> Info {
    Info { u, ccc: ccc(u) }
}

/// x/text `reorderBuffer`.
struct Buffer {
    r: Vec<Info>,
}

impl Buffer {
    fn insert_ordered(&mut self, i: Info) {
        let mut n = self.r.len();
        if i.ccc > 0 {
            while n > 0 && self.r[n - 1].ccc > i.ccc {
                n -= 1;
            }
        }
        self.r.insert(n, i);
    }

    fn insert_flush(&mut self, u: Unit, out: &mut Vec<Unit>) {
        if is_hangul(u) {
            let s = u - S_BASE;
            self.r.push(info(L_BASE + s / N_COUNT));
            self.r.push(info(V_BASE + (s % N_COUNT) / T_COUNT));
            let t = s % T_COUNT;
            if t != 0 {
                self.r.push(info(T_BASE + t));
            }
            return;
        }
        if let Some(d) = decomposition(u) {
            for &c in d {
                let ci = info(c);
                let boundary_before = ci.ccc == 0 && !props(c).2;
                if boundary_before && !self.r.is_empty() {
                    self.flush(out);
                }
                self.insert_ordered(ci);
            }
            return;
        }
        self.insert_ordered(info(u));
    }

    fn assign(&mut self, pos: usize, u: Unit) {
        self.r[pos] = info(u);
    }

    /// x/text `compose` (+ `combineHangul`), then append to `out`.
    fn flush(&mut self, out: &mut Vec<Unit>) {
        let bn = self.r.len();
        if bn > 0 {
            let mut k = 1;
            let mut s = 0;
            let mut i = 1;
            let mut hangul = false;
            while i < bn {
                if !hangul && (0x1100..=0x11FF).contains(&self.r[i].u) {
                    hangul = true;
                }
                if hangul {
                    let ccc_b = self.r[k - 1].ccc;
                    let ccc_c = self.r[i].ccc;
                    if ccc_b == 0 {
                        s = k - 1;
                    }
                    if s != k - 1 && ccc_b >= ccc_c {
                        self.r[k] = self.r[i];
                        k += 1;
                    } else {
                        let l = self.r[s].u;
                        let v = self.r[i].u;
                        if (L_BASE..L_BASE + L_COUNT).contains(&l)
                            && (V_BASE..V_BASE + V_COUNT).contains(&v)
                        {
                            self.assign(
                                s,
                                S_BASE + (l - L_BASE) * N_COUNT + (v - V_BASE) * T_COUNT,
                            );
                        } else if is_hangul(l)
                            && T_BASE < v
                            && v < T_BASE + T_COUNT
                            && (l - S_BASE) % T_COUNT == 0
                        {
                            self.assign(s, l + v - T_BASE);
                        } else {
                            self.r[k] = self.r[i];
                            k += 1;
                        }
                    }
                    i += 1;
                    continue;
                }
                let ii = self.r[i];
                if props(ii.u).2 {
                    let ccc_b = self.r[k - 1].ccc;
                    let mut blocked = false;
                    if ccc_b == 0 {
                        s = k - 1;
                    } else {
                        blocked = s != k - 1 && ccc_b >= ii.ccc;
                    }
                    if !blocked {
                        if let Some(c) = combine(self.r[s].u, ii.u) {
                            self.assign(s, c);
                            i += 1;
                            continue;
                        }
                    }
                }
                self.r[k] = ii;
                k += 1;
                i += 1;
            }
            self.r.truncate(k);
        }
        out.extend(self.r.iter().map(|i| i.u));
        self.r.clear();
    }
}

/// NFC of `s` as x/text computes it (ill-formed bytes kept as they are).
pub fn nfc(s: &[u8]) -> Vec<u8> {
    if s.iter().all(|&b| b < 0x80) {
        return s.to_vec();
    }
    let mut out: Vec<Unit> = Vec::with_capacity(s.len());
    let mut buf = Buffer {
        r: Vec::with_capacity(8),
    };
    let mut ss: u32 = 0;
    let mut p = 0;
    while p < s.len() {
        let (u, n) = match decode_strict(s, p) {
            Some((cp, n)) => (cp, n),
            None => (BAD | s[p] as u32, 1),
        };
        let (lead, trail, _) = props(u);
        // streamSafe.next
        ss += lead;
        if ss > MAX_NON_STARTERS {
            buf.r.push(info(CGJ));
            buf.flush(&mut out);
            ss = lead;
        } else if lead == 0 {
            ss = trail;
            if !buf.r.is_empty() {
                buf.flush(&mut out);
            }
        }
        buf.insert_flush(u, &mut out);
        p += n;
    }
    buf.flush(&mut out);
    let mut r = Vec::with_capacity(s.len());
    for u in out {
        if u >= BAD {
            r.push((u & 0xFF) as u8);
        } else {
            let ch = char::from_u32(u).expect("scalar");
            let mut b4 = [0u8; 4];
            r.extend_from_slice(ch.encode_utf8(&mut b4).as_bytes());
        }
    }
    r
}
