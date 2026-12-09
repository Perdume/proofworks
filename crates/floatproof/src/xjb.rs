//! An integer model of the decision part of xjb (github.com/xjb714/xjb at
//! commit 455270ae07ebef7e260ea20bc3b626e207bc95c2, 2026-11-19): `xjb64` and
//! `xjb32` in `src/ftoa.cpp`, and the same functions in `src/ftoa_json.cpp`.
//!
//! "Decision part" means everything that chooses the decimal: the lookup
//! tables (transcribed from their `constexpr` constructors, wrapping `u64`
//! arithmetic included), the decimal exponent, the scaled product, `up`,
//! `down`, the last digit `one` and the power-of-two (irregular) branch. The
//! SIMD code in xjb only turns the chosen digits into ASCII and counts
//! trailing zeros; it does not take part in the choice (see
//! research/floatproof/xjb/README.md). [`render`] restates the string layout
//! of both files so the C++ harness can compare whole strings.
//!
//! Every constant and operation follows the C++ source line by line. The
//! research harness (`research/floatproof/xjb-harness`) links the real C++
//! and compares it with this model on all 2^32 f32 bit patterns, on every f64
//! the certificate names and on random inputs, so a transcription slip shows
//! up as a disagreement there.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::reference::Decimal;
pub use crate::zmij::{Raw, interpret};

/// A deliberate defect injected into the model (0 = faithful). See [`MUTATIONS`].
pub static MUTATION: AtomicU8 = AtomicU8::new(0);

/// The injected defects, numbered from 1.
pub const MUTATIONS: [&str; 8] = [
    "f64: `half` = 2^63 (drop xjb's +6)",
    "f64: drop the `dot_one == 2^62 -> one = 2` special case",
    "drop the `+ even` term from half_ulp (both widths)",
    "f32: drop the `- 7` from the digit constant c1",
    "down = half_ulp >= dot_one (both widths)",
    "f64: h7 table one too large",
    "f32: drop the `(dot_one >> 32)` term of the digit",
    "f32 irregular: drop the `++one` for exp_bin 31-150, 214-150, 217-150",
];

fn mutation() -> u8 {
    MUTATION.load(Ordering::Relaxed)
}

/// Which compiled path of xjb is modelled. They differ in the f32 digit
/// formula (and in the k formula, which agrees: see the tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X64,
    Aarch64,
}

/// `src/ftoa.cpp` (general) or `src/ftoa_json.cpp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Ftoa,
    Json,
}

/// `umul128_hi64_fallback`, the constexpr high half of a 64x64 product.
pub const fn umul128_hi64_fallback(x: u64, y: u64) -> u64 {
    let a = x >> 32;
    let b = x as u32 as u64;
    let c = y >> 32;
    let d = y as u32 as u64;
    let ac = a.wrapping_mul(c);
    let bc = b.wrapping_mul(c);
    let ad = a.wrapping_mul(d);
    let bd = b.wrapping_mul(d);
    let cs = (bd >> 32).wrapping_add(ad as u32 as u64).wrapping_add(bc as u32 as u64);
    ac.wrapping_add(ad >> 32).wrapping_add(bc >> 32).wrapping_add(cs >> 32)
}

/// The lookup tables, built exactly as `double_table_t()` and
/// `float_table_t()` build them.
pub struct Tables {
    /// (hi, lo) of the f64 entry for 10^e10, e10 in -293..=323, index e10 + 293.
    pub pow10_64: Vec<(u64, u64)>,
    /// f32 entry for 10^e10, e10 in -32..=44, index e10 + 32.
    pub pow10_32: Vec<u64>,
    pub h7: Vec<u8>,
    pub h37: Vec<u8>,
}

impl Tables {
    pub fn new() -> Tables {
        const TEN: u64 = 0xa000_0000_0000_0000;
        let mut pow10_64 = Vec::with_capacity(617);
        let (mut w0, mut w1, mut w2) = (0xb2e2_8ced_d086_d011u64, 0x1e53_ed49_a962_72c8u64, 0xcc5f_c196_fefd_7d0cu64);
        for i in 0..617i32 {
            let e10 = i - 293;
            let hi = if e10 == 0 { 1u64 << 63 } else { w2.wrapping_add((0..=27).contains(&e10) as u64) };
            pow10_64.push((hi, w1.wrapping_add(1)));
            let h0 = umul128_hi64_fallback(w0, TEN);
            let h1 = umul128_hi64_fallback(w1, TEN);
            let c0 = h0.wrapping_add(w1.wrapping_mul(TEN));
            let c1 = ((c0 < h0) as u64).wrapping_add(h1).wrapping_add(w2.wrapping_mul(TEN));
            let c2 = ((c1 < h1) as u64).wrapping_add(umul128_hi64_fallback(w2, TEN));
            if c2 >> 63 != 0 {
                (w0, w1, w2) = (c0, c1, c2);
            } else {
                (w0, w1, w2) = (c0 << 1, (c1 << 1) | (c0 >> 63), (c2 << 1) | (c1 >> 63));
            }
        }
        let mut pow10_32 = Vec::with_capacity(77);
        let (mut v0, mut v1) = (0x67de_18ed_a581_4af3u64, 0xcfb1_1ead_4539_94bau64);
        for i in 0..77i32 {
            let e10 = i - 32;
            pow10_32.push(if e10 == 0 { 1u64 << 63 } else { v1.wrapping_add(1) });
            let h0 = umul128_hi64_fallback(v0, TEN);
            let c0 = h0.wrapping_add(v1.wrapping_mul(TEN));
            let c1 = ((c0 < h0) as u64).wrapping_add(umul128_hi64_fallback(v1, TEN));
            if c1 >> 63 != 0 {
                (v0, v1) = (c0, c1);
            } else {
                (v0, v1) = (c0 << 1, (c1 << 1) | (c0 >> 63));
            }
        }
        let h7 = (0..2048i32)
            .map(|exp| {
                let q = exp - 1075 + (exp == 0) as i32;
                let k = (q * 78913) >> 18;
                let h = q + (((-k - 1) * 217_707) >> 16);
                (h + 1 + 9) as u8
            })
            .collect();
        let h37 = (0..256i32)
            .map(|exp| {
                let exp_bin = exp - 150 + (exp == 0) as i32;
                let k = (exp_bin * 1233) >> 12;
                ((36 + 1) + exp_bin + ((k * -1701 + (-1701)) >> 9)) as u8
            })
            .collect();
        Tables { pow10_64, pow10_32, h7, h37 }
    }

    /// The f64 table entry for 10^e10 (xjb reads it at e10 = -k-1).
    pub fn p64(&self, e10: i32) -> (u64, u64) {
        self.pow10_64[(e10 + 293) as usize]
    }
    /// The f32 table entry for 10^e10.
    pub fn p32(&self, e10: i32) -> u64 {
        self.pow10_32[(e10 + 32) as usize]
    }
    /// `h7[exp]`, with the "one too large" mutation applied.
    pub fn h7(&self, exp: u32) -> u32 {
        self.h7[exp as usize] as u32 + (mutation() == 6) as u32
    }
}

impl Default for Tables {
    fn default() -> Tables {
        Tables::new()
    }
}

/// `compute_k_double`: x64 `(q * 78913) >> 18`; aarch64 the high half of a
/// signed 64 x 128 product.
pub fn compute_k_double(q: i64, arch: Arch) -> i64 {
    match arch {
        Arch::X64 => (q * 78913) >> 18,
        Arch::Aarch64 => ((((q as i128 as u128).wrapping_mul(78913u128 << 46)) >> 64) as u64) as i64,
    }
}

/// xjb32's regular k: x64 `(exp_bin * 1233) >> 12`; aarch64 the same through
/// a 128-bit product.
pub fn compute_k_float(exp_bin: i64, arch: Arch) -> i64 {
    match arch {
        Arch::X64 => (exp_bin * 1233) >> 12,
        Arch::Aarch64 => ((((exp_bin as i128 as u128).wrapping_mul(1233u128 << 52)) >> 64) as u64) as i64,
    }
}

/// The three values xjb derives from the fraction and the parity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub round_up: bool,
    pub round_down: bool,
    pub digit: u8,
}

/// Per-exponent constants of xjb64's regular path (also its subnormals).
#[derive(Clone, Copy, Debug)]
pub struct Regular64 {
    /// The IEEE raw exponent (0 for subnormals).
    pub exp: u32,
    /// Value = c * 2^q.
    pub q: i32,
    /// `k`: the integral part counts units of 10^(k+1).
    pub k: i32,
    /// `h7_precalc`.
    pub h7: u32,
    pub pow10_hi: u64,
    pub pow10_lo: u64,
}

impl Regular64 {
    pub fn new(t: &Tables, exp: u32, arch: Arch) -> Regular64 {
        assert!(exp <= 2046);
        let q = if exp == 0 { -1074 } else { exp as i32 - 1075 };
        // xjb64 passes `exp - 1075` here even for exp == 0 (q is -1074 then).
        let k = compute_k_double(exp as i64 - 1075, arch) as i32;
        let (pow10_hi, pow10_lo) = t.p64(-k - 1);
        Regular64 { exp, q, k, h7: t.h7(exp), pow10_hi, pow10_lo }
    }

    /// `half_ulp` without the parity term: `pow10_hi >> ((1 + offset) - h7)`.
    pub fn half_ulp_base(&self) -> u64 {
        self.pow10_hi >> (10 - self.h7)
    }

    /// `mul_u128_u64_high128(pow10_hi, pow10_lo, c << h7)` split as xjb reads
    /// it: (integral = hi64 >> 9, dot_one).
    pub fn product(&self, c: u64) -> (u64, u64) {
        let y = c << self.h7;
        let hi128 = y as u128 * self.pow10_hi as u128 + ((y as u128 * self.pow10_lo as u128) >> 64);
        let (hi64, lo64) = ((hi128 >> 64) as u64, hi128 as u64);
        (hi64 >> 9, (hi64 << 55) | (lo64 >> 9))
    }

    pub fn decide(&self, dot_one: u64, even: bool) -> Decision {
        let m = mutation();
        let half_ulp = self.half_ulp_base() + (even && m != 3) as u64;
        let round_up = half_ulp > !dot_one;
        let round_down = if m == 5 { half_ulp >= dot_one } else { half_ulp > dot_one };
        let c4 = if m == 1 { 1u64 << 63 } else { (1u64 << 63) + 6 };
        let half = if dot_one == 1 << 62 && m != 2 { 0 } else { c4 };
        let one = ((dot_one as u128 * 10 + half as u128) >> 64) as u8;
        Decision { round_up, round_down, digit: one }
    }

    pub fn to_decimal(&self, c: u64) -> Raw {
        let (integral, dot_one) = self.product(c);
        let d = self.decide(dot_one, c & 1 == 0);
        Raw { sig: integral + d.round_up as u64, exp: self.k, last_digit: d.digit, has_last_digit: !(d.round_up || d.round_down) }
    }
}

/// xjb64's irregular branch (`sig == 0`, exp in 1..=2046). `Json` reads the
/// `dot_one == 2^62` test after the branch, where `dot_one` is the regular
/// path's variable (the branch declares its own).
pub fn irregular64(t: &Tables, exp: u32, arch: Arch, variant: Variant) -> Raw {
    assert!((1..=2046).contains(&exp));
    let q = exp as i64 - 1075;
    let k = (q * 315_653 - 131_072) >> 20;
    let h = q + ((k * -217_707 - 217_707) >> 16);
    assert!((-63..=0).contains(&h), "irregular h = {h}");
    let pow10_hi = t.p64((-k - 1) as i32).0;
    let half_ulp = pow10_hi >> (-h);
    let dot_one = pow10_hi << (53 + h);
    let up = half_ulp > !dot_one;
    let down = (half_ulp >> 1) > dot_one;
    let m_up = (pow10_hi >> (11 - h)) + up as u64;
    let mut one = ((dot_one >> (53 + h)) * 5 + (1u64 << (9 - h))) >> (10 - h);
    if (((dot_one >> 54) * 5) & ((1 << 9) - 1)) > ((half_ulp >> 55) * 5) {
        one = (((dot_one >> 54) * 5) >> 9) + 1;
    }
    let special = match variant {
        Variant::Ftoa => dot_one,
        Variant::Json => Regular64::new(t, exp, arch).product(1 << 52).1,
    };
    if special == 1 << 62 && mutation() != 2 {
        one = 2;
    }
    Raw { sig: m_up, exp: k as i32, last_digit: one as u8, has_last_digit: !(up || down) }
}

/// The f32 digit (`one - '0'`) of xjb32 as a function of the 36-bit fraction.
pub fn digit32(dot: u64, arch: Arch) -> u8 {
    let m = mutation();
    let t = if m == 7 { 0 } else { dot >> 32 };
    let seven = if m == 4 { 0 } else { 7 };
    let one = match arch {
        Arch::X64 => (dot * 5 + ((0x3030u64 << 35) + ((1u64 << 34) - seven)) + t) >> 35,
        Arch::Aarch64 => (dot * 10 + ((0x3030u64 << 36) + ((1u64 << 35) - seven)) + t) >> 36,
    } as u32;
    // `one` holds '0' + digit in its low byte and '0' above it.
    (one - 0x3030) as u8
}

/// Per-exponent constants of xjb32's regular path (also its subnormals).
#[derive(Clone, Copy, Debug)]
pub struct Regular32 {
    pub exp: u32,
    pub q: i32,
    pub k: i32,
    /// `h37_precalc`.
    pub h37: u32,
    pub pow10: u64,
    pub arch: Arch,
}

impl Regular32 {
    pub fn new(t: &Tables, exp: u32, arch: Arch) -> Regular32 {
        assert!(exp <= 254);
        let q = if exp == 0 { -149 } else { exp as i32 - 150 };
        let k = compute_k_float(q as i64, arch) as i32;
        Regular32 { exp, q, k, h37: t.h37[exp as usize] as u32, pow10: t.p32(-k - 1), arch }
    }

    pub fn half_ulp_base(&self) -> u64 {
        self.pow10 >> (65 - self.h37)
    }

    /// `hi64 = umul128_hi64(sig_bin << h37, pow10_hi)`.
    pub fn hi64(&self, c: u64) -> u64 {
        (((c << self.h37) as u128 * self.pow10 as u128) >> 64) as u64
    }

    pub fn product(&self, c: u64) -> (u64, u64) {
        let p = self.hi64(c);
        (p >> 36, p & ((1u64 << 36) - 1))
    }

    /// The decisions as functions of the fraction; valid when `hi64 >=
    /// half_ulp` (no wrap in `hi64 - half_ulp`), which the certificate checks.
    pub fn decide(&self, dot: u64, even: bool) -> Decision {
        let m = mutation();
        let half_ulp = self.half_ulp_base() + (even && m != 3) as u64;
        let round_up = (dot + half_ulp) >> 36 != 0;
        let round_down = if m == 5 { half_ulp >= dot } else { half_ulp > dot };
        Decision { round_up, round_down, digit: digit32(dot, self.arch) }
    }

    /// The full regular path, with xjb32's own expressions for `m_up` and
    /// `up_down` (wrapping arithmetic as in C++).
    pub fn to_decimal(&self, c: u64) -> Raw {
        let m = mutation();
        let hi64 = self.hi64(c);
        let half_ulp = self.half_ulp_base() + (c & 1 == 0 && m != 3) as u64;
        let dot = hi64 & ((1u64 << 36) - 1);
        let m_up = (hi64.wrapping_add(half_ulp) >> 36) as u32;
        let up_down = if m == 5 { m_up > (hi64.wrapping_sub(half_ulp + 1) >> 36) as u32 } else { m_up > (hi64.wrapping_sub(half_ulp) >> 36) as u32 };
        Raw { sig: m_up as u64, exp: self.k, last_digit: digit32(dot, self.arch), has_last_digit: !up_down }
    }
}

/// xjb32's irregular branch (`sig == 0`, exp in 1..=254).
pub fn irregular32(t: &Tables, exp: u32, arch: Arch) -> Raw {
    assert!((1..=254).contains(&exp));
    let exp_bin = exp as i64 - 150;
    let k = (exp_bin * 1233 - 512) >> 12;
    let h37 = ((36 + 1) + exp_bin + ((k * -1701 + (-1701)) >> 9)) as u32;
    let pow10 = t.p32((-k - 1) as i32);
    let hi64 = ((((1u64 << 23) << h37) as u128 * pow10 as u128) >> 64) as u64;
    let half_ulp = (pow10 >> (65 - h37)) + 1; // sig == 0 is even
    let dot = hi64 & ((1u64 << 36) - 1);
    let m_up = (hi64.wrapping_add(half_ulp) >> 36) as u32;
    let mut digit = digit32(dot, arch);
    if [31 - 150, 214 - 150, 217 - 150].contains(&exp_bin) && mutation() != 8 {
        digit += 1;
    }
    let up_down = m_up > (hi64.wrapping_sub(half_ulp >> 1) >> 36) as u32;
    Raw { sig: m_up as u64, exp: k as i32, last_digit: digit, has_last_digit: !up_down }
}

/// The model of one width, configuration and tables (cheap per value).
pub struct Model {
    pub arch: Arch,
    pub variant: Variant,
    r64: Vec<Regular64>,
    r32: Vec<Regular32>,
    i64_: Vec<Raw>,
    i32_: Vec<Raw>,
}

impl Model {
    pub fn new(arch: Arch, variant: Variant) -> Model {
        let t = Tables::new();
        Model {
            arch,
            variant,
            r64: (0..=2046).map(|e| Regular64::new(&t, e, arch)).collect(),
            r32: (0..=254).map(|e| Regular32::new(&t, e, arch)).collect(),
            i64_: (1..=2046).map(|e| irregular64(&t, e, arch, variant)).collect(),
            i32_: (1..=254).map(|e| irregular32(&t, e, arch)).collect(),
        }
    }

    /// xjb64's decimal for a positive finite nonzero bit pattern, `None` for
    /// the values it prints from a fixed string (only 2^-1074, "5e-324").
    pub fn f64(&self, bits: u64) -> Option<Raw> {
        let sig = bits & ((1u64 << 52) - 1);
        let exp = ((bits >> 52) & 0x7ff) as u32;
        assert!(exp < 2047 && (exp, sig) != (0, 0));
        if exp == 0 {
            if sig == 1 {
                return None;
            }
            Some(self.r64[0].to_decimal(sig))
        } else if sig == 0 {
            Some(self.i64_[exp as usize - 1])
        } else {
            Some(self.r64[exp as usize].to_decimal(sig | (1u64 << 52)))
        }
    }

    /// xjb32's decimal for a positive finite nonzero bit pattern.
    pub fn f32(&self, bits: u32) -> Raw {
        let sig = (bits & ((1 << 23) - 1)) as u64;
        let exp = (bits >> 23) & 0xff;
        assert!(exp < 255 && bits & 0x7fff_ffff != 0);
        if exp == 0 {
            self.r32[0].to_decimal(sig)
        } else if sig == 0 {
            self.i32_[exp as usize - 1]
        } else {
            self.r32[exp as usize].to_decimal(sig | (1 << 23))
        }
    }
}

/// The string layouts of xjb's two files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// `ftoa.cpp` f64: Python `repr` (fixed for 1e-4 <= |x| < 1e16, `.0` on
    /// integers, exponent `e+XX` / `e-XX` with at least two digits).
    Ftoa64,
    /// `ftoa.cpp` f32: fixed for 1e-3 <= |x| < 1e7, otherwise as Ftoa64.
    Ftoa32,
    /// `ftoa_json.cpp`, both widths: ECMAScript's thresholds (fixed for
    /// 1e-7 < |x| < 1e21) and exponent (`e+21`, `e-7`), but `.0` on integers.
    Json,
}

impl Style {
    /// Fixed notation for scientific exponents in this range.
    pub const fn fixed(self) -> (i32, i32) {
        match self {
            Style::Ftoa64 => (-4, 15),
            Style::Ftoa32 => (-3, 6),
            Style::Json => (-6, 20),
        }
    }
}

/// What xjb writes for a finite value with the given decimal (`None` for zero).
pub fn render(style: Style, neg: bool, d: Option<Decimal>) -> String {
    let mut s = String::new();
    render_into(&mut s, style, neg, d);
    s
}

/// [`render`] into a reused string (cleared first).
pub fn render_into(s: &mut String, style: Style, neg: bool, d: Option<Decimal>) {
    s.clear();
    if neg {
        s.push('-');
    }
    let Some(d) = d else {
        s.push_str("0.0");
        return;
    };
    let d = d.normalized();
    let mut buf = [0u8; 20];
    let mut n = 0;
    let mut v = d.digits;
    loop {
        buf[19 - n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let digits = core::str::from_utf8(&buf[20 - n..]).unwrap();
    let n = n as i32;
    let sci = d.exp + n - 1;
    let (lo, hi) = style.fixed();
    if (lo..=hi).contains(&sci) {
        if sci < 0 {
            s.push_str("0.");
            for _ in 0..(-sci - 1) {
                s.push('0');
            }
            s.push_str(digits);
        } else if d.exp >= 0 {
            s.push_str(digits);
            for _ in 0..d.exp {
                s.push('0');
            }
            s.push_str(".0");
        } else {
            let (a, b) = digits.split_at((sci + 1) as usize);
            s.push_str(a);
            s.push('.');
            s.push_str(b);
        }
    } else {
        let (a, rest) = digits.split_at(1);
        s.push_str(a);
        if !rest.is_empty() {
            s.push('.');
            s.push_str(rest);
        }
        let sign = if sci < 0 { '-' } else { '+' };
        let _ = match style {
            Style::Json => write!(s, "e{sign}{}", sci.abs()),
            _ => write!(s, "e{sign}{:02}", sci.abs()),
        };
    }
}

/// The certified decimal of a positive finite nonzero f64 as xjb prints it:
/// the model's choice, or the fixed string's value for 2^-1074.
pub fn decimal64(model: &Model, bits: u64) -> (Decimal, Option<&'static str>) {
    match model.f64(bits) {
        Some(raw) => interpret(raw),
        None => (Decimal { digits: 5, exp: -324 }, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Class, F32, F64};
    use crate::reference::shortest;

    #[test]
    fn k_formulas_agree_across_architectures() {
        for exp in 0..2048i64 {
            assert_eq!(compute_k_double(exp - 1075, Arch::X64), compute_k_double(exp - 1075, Arch::Aarch64));
        }
        for exp_bin in -149..=104i64 {
            assert_eq!(compute_k_float(exp_bin, Arch::X64), compute_k_float(exp_bin, Arch::Aarch64));
        }
    }

    #[test]
    fn fallback_multiply_is_exact() {
        let mut s = 0x1234_5678_9abc_def0u64;
        for _ in 0..100_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let t = s.rotate_left(29) ^ 0x9e37_79b9_7f4a_7c15;
            assert_eq!(umul128_hi64_fallback(s, t), ((s as u128 * t as u128) >> 64) as u64);
        }
    }

    #[test]
    fn small_powers_are_exact_in_the_f64_table() {
        let t = Tables::new();
        // 10^e10 for 0 <= e10 <= 27 has at most 63 significant bits after the
        // twos are removed, so its normalized 128-bit form ends in zeros.
        for e10 in 0..=27u32 {
            let p = 10u128.pow(e10.min(38));
            let (hi, lo) = t.p64(e10 as i32);
            let want = p << p.leading_zeros();
            assert_eq!(((hi as u128) << 64) | lo as u128, want, "10^{e10}");
        }
    }

    #[test]
    fn model_matches_reference_on_random_and_edge_inputs() {
        for arch in [Arch::X64, Arch::Aarch64] {
            let m = Model::new(arch, Variant::Ftoa);
            let mut s = 0x0bad_5eed_1234_5678u64;
            for i in 0..100_000u64 {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                if i % 4 == 0 {
                    let bits = ((s >> 33) & 0x7fff_ffff) as u32;
                    let Class::Finite { c, q, narrow_below, .. } = F32.decode(bits as u64) else { continue };
                    let (got, defect) = interpret(m.f32(bits));
                    assert_eq!(defect, None, "{bits:#x}");
                    assert_eq!(got, shortest(c, q, narrow_below), "f32 {bits:#x}");
                } else {
                    let bits = s >> 1;
                    let Class::Finite { c, q, narrow_below, .. } = F64.decode(bits) else { continue };
                    let (got, defect) = decimal64(&m, bits);
                    assert_eq!(defect, None, "{bits:#x}");
                    assert_eq!(got, shortest(c, q, narrow_below), "f64 {bits:#x}");
                }
            }
        }
    }

    #[test]
    fn render_examples() {
        let d = |digits, exp| Some(Decimal { digits, exp });
        assert_eq!(render(Style::Ftoa64, false, d(12345, -2)), "123.45");
        assert_eq!(render(Style::Ftoa64, false, d(1, 3)), "1000.0");
        assert_eq!(render(Style::Ftoa64, false, d(12, 22)), "1.2e+23");
        assert_eq!(render(Style::Ftoa64, false, d(1, 100)), "1e+100");
        assert_eq!(render(Style::Ftoa64, false, d(123, -6)), "0.000123");
        assert_eq!(render(Style::Ftoa64, false, d(12, -9)), "1.2e-08");
        assert_eq!(render(Style::Ftoa64, true, None), "-0.0");
        assert_eq!(render(Style::Ftoa64, false, d(1, 16)), "1e+16");
        assert_eq!(render(Style::Ftoa64, false, d(5, -324)), "5e-324");
        assert_eq!(render(Style::Ftoa32, false, d(1, 7)), "1e+07");
        assert_eq!(render(Style::Ftoa32, false, d(1, -3)), "0.001");
        assert_eq!(render(Style::Json, false, d(1, 20)), "100000000000000000000.0");
        assert_eq!(render(Style::Json, false, d(1, 21)), "1e+21");
        assert_eq!(render(Style::Json, false, d(15, -8)), "1.5e-7");
        assert_eq!(render(Style::Json, false, d(1, -6)), "0.000001");
    }
}
