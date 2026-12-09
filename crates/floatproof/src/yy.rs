//! Integer models of ibireme's yy double-to-decimal conversion, in the two
//! forms that are in use:
//!
//! * [`Target::YyjsonF64`] and [`Target::YyjsonF32`]: yyjson 0.13.0
//!   `f64_bin_to_dec` and `f32_bin_to_dec` (src/yyjson.c lines 7637-7837; the
//!   same code is on yyjson master be9bd74, 2026-11-20). The yy "fast path"
//!   handles almost every input and falls back to a Schubfach implementation
//!   on the few inputs it cannot decide.
//! * [`Target::YyF64`]: `f64_bin_to_dec` of `vendor/yy_double/yy_double.c` in
//!   ibireme/c_numconv_benchmark (commit bdacf33, lines 2457-2563), the form
//!   described in "The fastest double-to-string algorithm you've never heard
//!   of" (2026-08-10). The fast path is the same; its "full path" settles the
//!   undecided inputs with yy's own tie rules instead of Schubfach.
//!
//! Every constant and operation is transcribed with machine-width integers
//! (`u64`/`u32` with C's wrapping where the C code wraps). The research harness
//! (`research/floatproof/harness-c`) compiles the pinned C sources and compares
//! them with this model, so a transcription slip shows up there.
//!
//! The fast path reads a 128-bit (f32: 64-bit) product `s_hi:s_lo` of the
//! significand and a power of ten. All its decisions depend only on
//! `s_hi % 10` and `s_lo` (see [`fast_decide`]), which is what the
//! certificate in [`crate::yycert`] uses.

use core::sync::atomic::{AtomicU8, Ordering};

use crate::zmij::pow10_significand;

/// A deliberate defect injected into the model (0 = faithful). See [`MUTATIONS`].
pub static MUTATION: AtomicU8 = AtomicU8::new(0);

/// The injected defects, numbered from 1. `make verify` requires each one to
/// make the certificate derivation fail.
pub const MUTATIONS: [&str; 8] = [
    "drop yy's one-unit bias: the fast path decides `t0 - t1 == 1` itself (yy_double.c: and the full path no longer treats it as a tie)",
    "drop the exact-tie check `s_lo == 2^63` (the fast path rounds the tie up)",
    "drop the `half_ulp == c` check (the fast path takes the lower end inclusively)",
    "fast path: half_ulp one unit too small (`(p10_hi >> (4 - h)) - 1`)",
    "Schubfach fallback: floor table entry (no `p10 += 1`)",
    "Schubfach fallback: ignore parity at the interval ends (`lower = vbl`, `upper = vbr`)",
    "Schubfach fallback: an exact midpoint always rounds up (`vb >= mid`)",
    "yy_double.c full path: drop the `k == 0` rule for an exact upper end (`t0 == t1`)",
];

/// Changes that look like defects but are not: the certificate still goes
/// through for every target (`floatproof yy-cert variants`). Numbered after
/// [`MUTATIONS`].
pub const VARIANTS: [&str; 3] = [
    "fast path: power of ten rounded up (`p10_lo + 1`, f32 `p10_hi + 1`)",
    "irregular k uses zmij's constant 131072 instead of 131237",
    "Schubfach fallback: sticky bit `y_lo > 0` instead of `y_lo > 1`",
];

const M_BIAS: u8 = 1;
const M_TIE: u8 = 2;
const M_HALF_EQ: u8 = 3;
const M_HALF_ULP: u8 = 4;
const M_SCHUBFACH_FLOOR: u8 = 5;
const M_SCHUBFACH_PARITY: u8 = 6;
const M_SCHUBFACH_MID: u8 = 7;
const M_FULL_K0: u8 = 8;
const V_TABLE_UP: u8 = 9;
const V_IRREGULAR_K: u8 = 10;
const V_SCHUBFACH_STICKY: u8 = 11;
/// The mutation number that makes the Schubfach fallback read the floor table.
pub const MUTATION_SCHUBFACH_FLOOR: u8 = M_SCHUBFACH_FLOOR;
/// The variant number that changes the Schubfach sticky-bit threshold.
pub const MUTATION_SCHUBFACH_STICKY: u8 = V_SCHUBFACH_STICKY;

fn mutation() -> u8 {
    MUTATION.load(Ordering::Relaxed)
}

/// Which conversion is modelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// yyjson 0.13.0 `f64_bin_to_dec`: yy fast path, Schubfach fallback.
    YyjsonF64,
    /// yyjson 0.13.0 `f32_bin_to_dec`: yy fast path, Schubfach fallback.
    YyjsonF32,
    /// c_numconv_benchmark `yy_double.c` `f64_bin_to_dec`: yy fast and full path.
    YyF64,
}

impl Target {
    pub const ALL: [Target; 3] = [Target::YyjsonF32, Target::YyjsonF64, Target::YyF64];

    pub const fn name(self) -> &'static str {
        match self {
            Target::YyjsonF64 => "yyjson_f64",
            Target::YyjsonF32 => "yyjson_f32",
            Target::YyF64 => "yy_f64",
        }
    }
    pub const fn is_f32(self) -> bool {
        matches!(self, Target::YyjsonF32)
    }
    /// Bits of `s_lo`, the fraction of the last decimal digit (64 or 32).
    pub const fn frac_bits(self) -> u32 {
        if self.is_f32() { 32 } else { 64 }
    }
    pub const fn sig_bits(self) -> u32 {
        if self.is_f32() { 23 } else { 52 }
    }
    /// exponent bias + fraction bits: value = sig * 2^(raw - offset).
    pub const fn exp_offset(self) -> i32 {
        if self.is_f32() { 150 } else { 1075 }
    }
    pub const fn max_raw_exp(self) -> i32 {
        if self.is_f32() { 254 } else { 2046 }
    }
}

/// `pow10_table_get_sig(exp10)`: the 128-bit significand of 10^exp10 rounded
/// down, normalized to [2^127, 2^128), as (hi, lo). yyjson and yy_double.c
/// store the same table (exp10 in -343..=324, exact for 0..=55).
pub fn pow10_table(exp10: i32) -> (u64, u64) {
    assert!((-343..=324).contains(&exp10), "pow10 index {exp10} outside the table");
    let p = pow10_significand(exp10);
    ((p >> 64) as u64, p as u64)
}

/// The whole power-of-ten table, computed once, for fast repeated evaluation
/// (`to_decimal_with(&|e| table.get(e), ...)`).
pub struct Table(alloc::vec::Vec<(u64, u64)>);

impl Table {
    pub fn new() -> Table {
        Table((-343..=324).map(pow10_table).collect())
    }
    pub fn get(&self, exp10: i32) -> (u64, u64) {
        self.0[(exp10 + 343) as usize]
    }
}

impl Default for Table {
    fn default() -> Table {
        Table::new()
    }
}

/// `k = floor(exp_bin * log10(2) + (irregular ? log10(3/4) : 0))` as the C
/// code computes it (i32 product, arithmetic shift).
pub fn dec_exp(exp_bin: i32, irregular: bool) -> i32 {
    let adj = if irregular { if mutation() == V_IRREGULAR_K { 131_072 } else { 131_237 } } else { 0 };
    (exp_bin * 315_653 - adj) >> 20
}

/// `h = exp_bin + floor(log2(10) * -k)` (the fast path's h; Schubfach adds 1).
pub fn bin_shift(exp_bin: i32, k: i32) -> i32 {
    exp_bin + ((-k * 217_707) >> 16)
}

/// What the fast path decides from `s_hi % 10`, `s_lo` and `half_ulp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastOut {
    /// One of the `unlikely(...) break` conditions: the fallback decides.
    Break,
    /// The last digit is trimmed: `dec` (round down) or `dec + 10` (up).
    Trim { up: bool },
    /// `dec + mod + w1`, i.e. `s_hi` rounded to nearest (0..=10 above `dec`).
    Digit(u8),
}

/// The fast path of both `f64_bin_to_dec` versions and of yyjson's
/// `f32_bin_to_dec` after the product: `f` = 64 (f64) or 32 (f32), all
/// arithmetic in `f`-bit unsigned integers as in the C code.
pub fn fast_decide(f: u32, modulo: u64, s_lo: u64, half_ulp: u64) -> FastOut {
    let m = mutation();
    let mask = if f == 64 { u64::MAX } else { (1u64 << f) - 1 };
    let half = 1u64 << (f - 1);
    // c = (mod << (f - 4)) | (s_lo >> 4)
    let c = (modulo << (f - 4)) | (s_lo >> 4);
    let w1 = s_lo >= half;
    if s_lo == half && m != M_TIE {
        return FastOut::Break;
    }
    let u0 = half_ulp >= c;
    if half_ulp == c && m != M_HALF_EQ {
        return FastOut::Break;
    }
    let t0 = 10u64 << (f - 4);
    let t1 = c.wrapping_add(half_ulp) & mask;
    let w0 = t1 >= t0;
    let gap = t0.wrapping_sub(t1) & mask;
    let limit = if m == M_BIAS { 0 } else { 1 };
    if gap <= limit {
        return FastOut::Break;
    }
    if u0 || w0 { FastOut::Trim { up: w0 } } else { FastOut::Digit(modulo as u8 + w1 as u8) }
}

/// yy_double.c's full path for a regular significand, from the same product:
/// ties go by parity instead of breaking. `sig_hi & 1` is `mod & 1` because
/// `sig_hi - mod` is a multiple of ten. Never returns `Break`.
pub fn yy_full_decide(modulo: u64, s_lo: u64, half_ulp: u64, even: bool, k: i32) -> FastOut {
    let m = mutation();
    let half = 1u64 << 63;
    let c = (modulo << 60) | (s_lo >> 4);
    let t0 = 10u64 << 60;
    let t1 = c.wrapping_add(half_ulp);
    let mut round_u1 = s_lo >= half;
    if s_lo == half && m != M_TIE {
        round_u1 = modulo & 1 == 1;
    }
    let mut round_d0 = half_ulp >= c;
    if half_ulp == c && m != M_HALF_EQ {
        round_d0 = even;
    }
    let mut round_u0 = (t1 >> 60) >= 10;
    let gap = t0.wrapping_sub(t1);
    let tie = match m {
        M_BIAS => gap == 0 && k == 0,
        M_FULL_K0 => gap == 1,
        _ => gap <= 1 && (k == 0 || gap == 1),
    };
    if tie {
        round_u0 = even;
    }
    if round_d0 || round_u0 { FastOut::Trim { up: round_u0 } } else { FastOut::Digit(modulo as u8 + round_u1 as u8) }
}

/// Constants of the fast path for one binary exponent.
#[derive(Clone, Copy, Debug)]
pub struct Fast {
    pub target: Target,
    /// Value = sig * 2^exp_bin.
    pub exp_bin: i32,
    /// s_hi counts units of 10^k.
    pub k: i32,
    /// 0..=3.
    pub h: i32,
    /// pow10_table(-k) as one 128-bit number (f32 reads only the high half).
    pub pow10: u128,
    pub half_ulp: u64,
}

impl Fast {
    /// The fast path of the regular (or subnormal) significands at `exp_bin`.
    pub fn new(target: Target, exp_bin: i32) -> Fast {
        Fast::with_table(target, exp_bin, &pow10_table)
    }

    /// [`Fast::new`] reading the power-of-ten table through `table`.
    pub fn with_table(target: Target, exp_bin: i32, table: &impl Fn(i32) -> (u64, u64)) -> Fast {
        let k = dec_exp(exp_bin, false);
        let h = bin_shift(exp_bin, k);
        assert!((0..=3).contains(&h), "fast path h = {h}");
        let (hi, lo) = table(-k);
        let pow10 = ((hi as u128) << 64) | lo as u128;
        let mut half_ulp = if target.is_f32() { (hi >> (32 + 4 - h)) as u32 as u64 } else { hi >> (4 - h) };
        if mutation() == M_HALF_ULP {
            half_ulp -= 1;
        }
        Fast { target, exp_bin, k, h, pow10, half_ulp }
    }

    /// The product as the C code forms it: (s_hi, s_lo). With the multiplier
    /// `M` and shift `S` of [`Fast::multiplier`], `s_hi * 2^f + s_lo =
    /// floor(sig * M / 2^S)` exactly.
    pub fn product(&self, sig: u64) -> (u64, u64) {
        let (mut hi, mut lo) = ((self.pow10 >> 64) as u64, self.pow10 as u64);
        if self.target.is_f32() {
            if mutation() == V_TABLE_UP {
                hi = hi.wrapping_add(1);
            }
            let cb = (sig as u32) << (self.h + 1);
            let p = cb as u64 as u128 * hi as u128;
            (((p >> 64) as u64) as u32 as u64, ((p as u64) >> 32) as u32 as u64)
        } else {
            if mutation() == V_TABLE_UP {
                let (l, c) = lo.overflowing_add(1);
                lo = l;
                hi += c as u64;
            }
            let cb = sig << (self.h + 1);
            let x = cb as u128 * lo as u128;
            let y = cb as u128 * hi as u128 + (x >> 64);
            ((y >> 64) as u64, y as u64)
        }
    }

    /// `(M, S)` with `floor(sig * M / 2^S) = s_hi * 2^f + s_lo`.
    pub fn multiplier(&self) -> (u128, u32) {
        let up = (mutation() == V_TABLE_UP) as u128;
        if self.target.is_f32() {
            ((((self.pow10 >> 64) + up) << (self.h + 1)), 32)
        } else {
            // (pow10 << (h+1)) can exceed 128 bits; the caller widens it.
            (self.pow10 + up, 64 - (self.h as u32 + 1))
        }
    }

    /// The fast path for one significand: `Some(sig_dec)` or `None` (fallback).
    pub fn run(&self, sig: u64) -> Option<u64> {
        let (s_hi, s_lo) = self.product(sig);
        let modulo = s_hi % 10;
        let dec = s_hi - modulo;
        match fast_decide(self.target.frac_bits(), modulo, s_lo, self.half_ulp) {
            FastOut::Break => None,
            FastOut::Trim { up } => Some(dec + if up { 10 } else { 0 }),
            FastOut::Digit(d) => Some(dec + d as u64),
        }
    }
}

/// yyjson's `u128_round_to_odd(hi, lo, cp)`.
fn round_to_odd_128(hi: u64, lo: u64, cp: u64) -> u64 {
    let x = cp as u128 * lo as u128;
    let y = cp as u128 * hi as u128 + (x >> 64);
    let min = if mutation() == V_SCHUBFACH_STICKY { 0 } else { 1 };
    (y >> 64) as u64 | ((y as u64) > min) as u64
}

/// yyjson's `u64_round_to_odd(u, cp)`.
fn round_to_odd_64(u: u64, cp: u32) -> u32 {
    let p = cp as u64 as u128 * u as u128;
    let y_hi = (p >> 64) as u64 as u32;
    let y_lo = ((p as u64) >> 32) as u32;
    let min = if mutation() == V_SCHUBFACH_STICKY { 0 } else { 1 };
    y_hi | (y_lo > min) as u32
}

/// The Schubfach part of yyjson's `f64_bin_to_dec` / `f32_bin_to_dec`.
pub fn schubfach(target: Target, sig_raw: u64, exp_raw: u32, sig_bin: u64, exp_bin: i32) -> (u64, i32) {
    schubfach_with(&pow10_table, target, sig_raw, exp_raw, sig_bin, exp_bin)
}

fn schubfach_with(table: &impl Fn(i32) -> (u64, u64), target: Target, sig_raw: u64, exp_raw: u32, sig_bin: u64, exp_bin: i32) -> (u64, i32) {
    let m = mutation();
    let irregular = sig_raw == 0 && exp_raw > 1;
    let is_even = sig_bin & 1 == 0;
    let k = dec_exp(exp_bin, irregular);
    let h = bin_shift(exp_bin, k) + 1;
    let (p_hi, p_lo) = table(-k);
    let (vbl, vb, vbr) = if target.is_f32() {
        let sb = sig_bin as u32;
        let (cbl, cb, cbr) = (4 * sb - 2 + irregular as u32, 4 * sb, 4 * sb + 2);
        let p = if m == M_SCHUBFACH_FLOOR { p_hi } else { p_hi.wrapping_add(1) };
        (round_to_odd_64(p, cbl << h) as u64, round_to_odd_64(p, cb << h) as u64, round_to_odd_64(p, cbr << h) as u64)
    } else {
        let (cbl, cb, cbr) = (4 * sig_bin - 2 + irregular as u64, 4 * sig_bin, 4 * sig_bin + 2);
        let lo = if m == M_SCHUBFACH_FLOOR { p_lo } else { p_lo.wrapping_add(1) };
        (round_to_odd_128(p_hi, lo, cbl << h), round_to_odd_128(p_hi, lo, cb << h), round_to_odd_128(p_hi, lo, cbr << h))
    };
    let odd = (!is_even && m != M_SCHUBFACH_PARITY) as u64;
    let lower = vbl + odd;
    let upper = vbr - odd;
    let s = vb / 4;
    if s >= 10 {
        let sp = s / 10;
        let u0 = lower <= 40 * sp;
        let w0 = upper >= 40 * sp + 40;
        if u0 != w0 {
            return (sp * 10 + if w0 { 10 } else { 0 }, k);
        }
    }
    let u1 = lower <= 4 * s;
    let w1 = upper >= 4 * s + 4;
    let mid = 4 * s + 2;
    let round_up = vb > mid || (vb == mid && (s & 1 != 0 || m == M_SCHUBFACH_MID));
    (s + if u1 != w1 { w1 as u64 } else { round_up as u64 }, k)
}

/// yy_double.c's full path (any significand; irregular = `sig_bin == 2^52`).
pub fn yy_full(sig_bin: u64, exp_bin: i32) -> (u64, i32) {
    yy_full_with(&pow10_table, sig_bin, exp_bin)
}

fn yy_full_with(table: &impl Fn(i32) -> (u64, u64), sig_bin: u64, exp_bin: i32) -> (u64, i32) {
    let irregular = sig_bin == 1 << 52;
    let k = dec_exp(exp_bin, irregular);
    let h = bin_shift(exp_bin, k);
    assert!((0..=4).contains(&h), "full path h = {h}");
    let (p_hi, p_lo) = table(-k);
    let cb = sig_bin << (h + 1);
    let x = cb as u128 * p_lo as u128;
    let y = cb as u128 * p_hi as u128 + (x >> 64);
    let (sig_hi, sig_lo) = ((y >> 64) as u64, y as u64);
    let one = sig_hi % 10;
    let ten = sig_hi - one;
    let half_ulp = p_hi >> (4 - h);
    if !irregular {
        let out = yy_full_decide(one, sig_lo, half_ulp, sig_bin & 1 == 0, k);
        return match out {
            FastOut::Trim { up } => (ten + if up { 10 } else { 0 }, k),
            FastOut::Digit(d) => (ten + d as u64, k),
            FastOut::Break => unreachable!(),
        };
    }
    let c = (one << 60) | (sig_lo >> 4);
    let t0 = 10u64 << 60;
    let t1 = c.wrapping_add(half_ulp);
    let mut round_u1 = sig_lo > 1 << 63;
    let round_d1 = half_ulp / 2 >= (sig_lo >> 4);
    if !round_d1 {
        round_u1 = true;
    }
    let round_d0 = half_ulp / 2 >= c;
    let mut round_u0 = (t1 >> 60) >= 10;
    let gap = t0.wrapping_sub(t1);
    let tie = match mutation() {
        M_BIAS => gap == 0 && k == 0,
        M_FULL_K0 => gap == 1,
        _ => gap <= 1 && (k == 0 || gap == 1),
    };
    if tie {
        round_u0 = sig_bin & 1 == 0;
    }
    let trim = round_d0 || round_u0;
    (if trim { ten + if round_u0 { 10 } else { 0 } } else { sig_hi + round_u1 as u64 }, k)
}

/// The conversion for a positive finite nonzero bit pattern: `(sig_dec,
/// exp_dec)` with value `sig_dec * 10^exp_dec` (trailing zeros allowed; the
/// writers strip them).
pub fn to_decimal(target: Target, bits: u64) -> (u64, i32) {
    to_decimal_with(&pow10_table, target, bits)
}

/// [`to_decimal`] with the power-of-ten table read through `table` (see [`Table`]).
pub fn to_decimal_with(table: &impl Fn(i32) -> (u64, u64), target: Target, bits: u64) -> (u64, i32) {
    let sb = target.sig_bits();
    let sig_raw = bits & ((1u64 << sb) - 1);
    let exp_raw = ((bits >> sb) & if target.is_f32() { 0xff } else { 0x7ff }) as u32;
    assert!(bits != 0 && exp_raw as i32 <= target.max_raw_exp());
    let (sig_bin, exp_bin) = if exp_raw != 0 { (sig_raw | 1 << sb, exp_raw as i32 - target.exp_offset()) } else { (sig_raw, 1 - target.exp_offset()) };
    match target {
        Target::YyjsonF64 | Target::YyjsonF32 => {
            if sig_raw != 0 {
                let fast = Fast::with_table(target, exp_bin, table);
                if let Some(d) = fast.run(sig_bin) {
                    return (d, fast.k);
                }
            }
            schubfach_with(table, target, sig_raw, exp_raw, sig_bin, exp_bin)
        }
        Target::YyF64 => {
            if sig_bin != 1 << 52 {
                let fast = Fast::with_table(target, exp_bin, table);
                if let Some(d) = fast.run(sig_bin) {
                    return (d, fast.k);
                }
            }
            yy_full_with(table, sig_bin, exp_bin)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Class, F32, F64};
    use crate::reference::{Decimal, shortest};

    fn check(target: Target, bits: u64) {
        let fmt = if target.is_f32() { F32 } else { F64 };
        let Class::Finite { c, q, narrow_below, .. } = fmt.decode(bits) else { return };
        let (d, e) = to_decimal(target, bits);
        let got = Decimal { digits: d, exp: e }.normalized();
        assert_eq!(got, shortest(c, q, narrow_below), "{target:?} {bits:#x}");
    }

    #[test]
    fn table_entries_match_the_c_source() {
        // First, exact and last rows of pow10_sig_table in yyjson.c / yy_double.c.
        assert_eq!(pow10_table(-343), (0xBF29DCABA82FDEAE, 0x7432EE873880FC33));
        assert_eq!(pow10_table(0), (0x8000000000000000, 0x0000000000000000));
        assert_eq!(pow10_table(55), (0xD0CF4B50CFE20765, 0xFFF4B4E3F741CF6D));
        assert_eq!(pow10_table(324), (0x9E19DB92B4E31BA9, 0x6C07A2C26A8346D1));
    }

    #[test]
    fn known_values() {
        // 1.3076622631878654e65: yy's verify.py reports that it takes a wrong
        // branch of the fast path and still prints the right digits.
        for t in [Target::YyjsonF64, Target::YyF64] {
            check(t, 1.3076622631878654e65f64.to_bits());
            check(t, 5e-324f64.to_bits());
            check(t, 1e23f64.to_bits());
            check(t, f64::MAX.to_bits());
            check(t, 2.2250738585072014e-308f64.to_bits());
        }
        check(Target::YyjsonF32, 1e-45f32.to_bits() as u64);
        check(Target::YyjsonF32, f32::MAX.to_bits() as u64);
    }

    #[test]
    fn random_inputs_match_the_reference() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        for i in 0..60_000u64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            match i % 3 {
                0 => check(Target::YyjsonF32, (s >> 33) & 0x7fff_ffff),
                1 => check(Target::YyjsonF64, s >> 1),
                _ => check(Target::YyF64, s >> 1),
            }
        }
    }
}
