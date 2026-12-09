//! Shortest round-trip digits for formats of 16 bits or fewer, without
//! allocation, big integers or floating point.
//!
//! For `v = c * 2^q` take `k = floor(log10 W)` where `W` is the width of the
//! rounding interval (`2^q`, or `3/4 * 2^q` below a binade start). Then the
//! grid `10^(k+1)` has at most one member of the interval and the grid `10^k`
//! at least one, so the answer is that coarse member if it exists, else the
//! member of `{floor(v/10^k), floor(v/10^k) + 1}` closest to `v`. All of that
//! needs `X * 2^(q-2) / 10^k` for the three interval points `X` in
//! `{4c - 2 (or 4c - 1), 4c, 4c + 2}`: a number in `[X/4, 3.4 X)`. One 64-bit
//! constant per `(q, narrow)` rounded up, `g = ceil(2^(q-2) / 10^k * 2^62)`,
//! gives it as `X * g / 2^62` with an error in `[0, X)` units of `2^-62`.
//!
//! Exactness: a value whose exact fraction is zero shows a fractional part
//! below `X < 2^15`; one whose exact fraction is non-zero shows at least
//! `2^62 / D` where `D` is the denominator of `2^(q-2) / 10^k`. Comparisons
//! therefore read "fraction below `EPS`" as "exactly an integer". Where
//! `2^62 / D > EPS` this is a proof; `make verify` checks every bit pattern of
//! every format against [`crate::reference`] regardless, which is the proof
//! for the rest (bf16 beyond 1e±21).

use crate::format::{BF16, E4M3, E5M2, F16, Format};
use crate::reference::{Decimal, Ties};

#[derive(Clone, Copy, Debug)]
struct Entry {
    k: i16,
    g: u64,
    k_narrow: i16,
    g_narrow: u64,
}

const EPS: u64 = 1 << 24;
const MASK62: u128 = (1 << 62) - 1;

/// ceil(2^e / d) for d > 0 and a quotient below 2^127, by long division.
const fn ceil_pow2_div(e: u32, d: u128) -> u128 {
    let mut q: u128 = 0;
    let mut r: u128 = 0;
    let mut i = e as i64;
    while i >= 0 {
        // Next dividend bit: 1 at position e, 0 below.
        let bit = if i == e as i64 { 1 } else { 0 };
        r = (r << 1) | bit;
        q <<= 1;
        if r >= d {
            r -= d;
            q |= 1;
        }
        i -= 1;
    }
    if r != 0 { q + 1 } else { q }
}

const fn pow5(n: u32) -> u128 {
    let mut p: u128 = 1;
    let mut i = 0;
    while i < n {
        p *= 5;
        i += 1;
    }
    p
}

/// floor(q * log10 2), or floor(log10(3/4 * 2^q)) when `narrow` (zmij's and
/// Schubfach's fixed-point forms; checked against big integers in the tests).
pub(crate) const fn decimal_exponent(q: i32, narrow: bool) -> i32 {
    (q * 315_653 - if narrow { 131_072 } else { 0 }) >> 20
}

/// ceil(2^(q-2) / 10^k * 2^62) = ceil(2^(60 + q - k) / 5^k).
const fn multiplier(q: i32, k: i32) -> u64 {
    let e2 = 60 + q - k;
    let g = if k >= 0 {
        assert!(e2 >= 0);
        ceil_pow2_div(e2 as u32, pow5(k as u32))
    } else {
        let p = pow5((-k) as u32);
        if e2 >= 0 {
            p << e2
        } else {
            let s = (-e2) as u32;
            (p + (1u128 << s) - 1) >> s
        }
    };
    assert!(g < 1u128 << 64 && g >= 1u128 << 59);
    g as u64
}

const fn build<const N: usize>(fmt: Format) -> [Entry; N] {
    let q0 = fmt.q_min();
    let mut t = [Entry { k: 0, g: 0, k_narrow: 0, g_narrow: 0 }; N];
    let mut i = 0;
    while i < N {
        let q = q0 + i as i32;
        let k = decimal_exponent(q, false);
        let kn = decimal_exponent(q, true);
        t[i] = Entry { k: k as i16, g: multiplier(q, k), k_narrow: kn as i16, g_narrow: multiplier(q, kn) };
        i += 1;
    }
    t
}

const fn table_len(fmt: Format) -> usize {
    // One entry per q from the subnormal/min-normal q to the top binade's q.
    (fmt.max_raw_exp() - 1) as usize + 1
}

static F16_T: [Entry; table_len(F16)] = build(F16);
static BF16_T: [Entry; table_len(BF16)] = build(BF16);
// E4M3's all-ones exponent still holds finite values (all but the NaN).
static E4M3_T: [Entry; table_len(E4M3) + 1] = build(E4M3);
static E5M2_T: [Entry; table_len(E5M2)] = build(E5M2);

#[inline(always)]
fn split(p: u128) -> (u64, u64) {
    ((p >> 62) as u64, (p & MASK62) as u64)
}

/// Is `L <= m` (or `L < m` when the ends are excluded), given `pl ~ L * 2^62`.
#[inline(always)]
fn above_lower(pl: u128, m: u64, even: bool) -> bool {
    let (i, f) = split(pl);
    i < m || (i == m && f < EPS && even)
}

/// Is `m <= U` (or `m < U`), given `pu ~ U * 2^62`.
#[inline(always)]
fn below_upper(pu: u128, m: u64, even: bool) -> bool {
    let (i, f) = split(pu);
    i > m || (i == m && (f >= EPS || even))
}

#[inline(always)]
fn core<const TIES_UP: bool>(c: u32, narrow: bool, e: &Entry) -> (u32, i32) {
    let (k, g) = if narrow { (e.k_narrow as i32, e.g_narrow) } else { (e.k as i32, e.g) };
    let even = c & 1 == 0;
    let cb = (c as u64) << 2;
    let g = g as u128;
    let pl = (cb - 2 + narrow as u64) as u128 * g;
    let pv = cb as u128 * g;
    let pu = (cb + 2) as u128 * g;
    let inside = |m: u64| above_lower(pl, m, even) && below_upper(pu, m, even);
    let s = (pv >> 62) as u64;
    // Coarse grid 10^(k+1): at most one member. When s <= 9 that member can
    // only be 10, a one-digit decimal like s and s + 1, so the closest of the
    // fine pair (which then includes 10) is the answer.
    let sp = s / 10 * 10;
    let coarse = if sp == 0 {
        None
    } else if inside(sp) {
        Some(sp)
    } else if inside(sp + 10) {
        Some(sp + 10)
    } else {
        None
    };
    if let Some(mut m) = coarse {
        let mut k = k;
        while m % 10 == 0 {
            m /= 10;
            k += 1;
        }
        return (m as u32, k);
    }
    let t = s + 1;
    let m = match (inside(s), inside(t)) {
        (true, true) => {
            // v against the midpoint s + 1/2, i.e. 2v against 2s + 1.
            let (i, f) = split(pv << 1);
            let mid = 2 * s + 1;
            if i < mid {
                s
            } else if i > mid || f >= EPS {
                t
            } else if TIES_UP || s & 1 == 1 {
                t
            } else {
                s
            }
        }
        (true, false) => s,
        _ => t,
    };
    if m == 10 { (1, k + 1) } else { (m as u32, k) }
}

/// Shortest digits of a positive finite `c * 2^q` of `fmt`.
#[inline]
fn shortest_in<const TIES_UP: bool>(fmt: &Format, table: &[Entry], c: u32, q: i32, narrow: bool) -> (u32, i32) {
    core::<TIES_UP>(c, narrow, &table[(q - fmt.q_min()) as usize])
}

/// Result of decoding and formatting one bit pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortest {
    Nan,
    Inf { neg: bool },
    /// `digits * 10^exp` (digits == 0 for zeros).
    Finite { neg: bool, digits: u32, exp: i32 },
}

impl Shortest {
    pub fn decimal(&self) -> Option<(bool, Decimal)> {
        match *self {
            Shortest::Finite { neg, digits, exp } => Some((neg, Decimal { digits: digits as u64, exp })),
            _ => None,
        }
    }
}

#[inline(always)]
fn generic<const TIES_UP: bool>(fmt: &Format, table: &[Entry], bits: u32) -> Shortest {
    let fb = fmt.frac_bits;
    let frac = bits & ((1 << fb) - 1);
    let raw = (bits >> fb) & ((1 << fmt.exp_bits) - 1);
    let neg = (bits >> (fb + fmt.exp_bits)) & 1 == 1;
    if raw == fmt.max_raw_exp() {
        match fmt.special {
            crate::format::Special::Ieee => return if frac == 0 { Shortest::Inf { neg } } else { Shortest::Nan },
            crate::format::Special::FiniteNan => {
                if frac == (1 << fb) - 1 {
                    return Shortest::Nan;
                }
            }
        }
    }
    if raw == 0 {
        if frac == 0 {
            return Shortest::Finite { neg, digits: 0, exp: 0 };
        }
        let (digits, exp) = shortest_in::<TIES_UP>(fmt, table, frac, fmt.q_min(), false);
        return Shortest::Finite { neg, digits, exp };
    }
    let c = frac | (1 << fb);
    let q = raw as i32 - fmt.bias - fb as i32;
    let (digits, exp) = shortest_in::<TIES_UP>(fmt, table, c, q, frac == 0 && raw > 1);
    Shortest::Finite { neg, digits, exp }
}

macro_rules! entry_points {
    ($even:ident, $up:ident, $bits:ty, $fmt:expr, $table:expr, $doc:literal) => {
        #[doc = concat!($doc, ": shortest digits, exact ties to the even digit (Ryu, serde_json, ECMAScript).")]
        #[inline]
        pub fn $even(bits: $bits) -> Shortest {
            generic::<false>(&$fmt, &$table, bits as u32)
        }
        #[doc = concat!($doc, ": shortest digits, exact ties away from zero (Rust std's float formatting).")]
        #[inline]
        pub fn $up(bits: $bits) -> Shortest {
            generic::<true>(&$fmt, &$table, bits as u32)
        }
    };
}

entry_points!(f16, f16_std, u16, F16, F16_T, "IEEE binary16");
entry_points!(bf16, bf16_std, u16, BF16, BF16_T, "bfloat16");
entry_points!(e4m3, e4m3_std, u8, E4M3, E4M3_T, "OCP FP8 E4M3 (float8_e4m3fn)");
entry_points!(e5m2, e5m2_std, u8, E5M2, E5M2_T, "OCP FP8 E5M2 (float8_e5m2)");

/// Dispatch on a format by name (for the CLI and the exhaustive gate).
pub fn by_format(fmt: &Format, bits: u32, ties: Ties) -> Shortest {
    match (fmt.name, ties) {
        ("f16", Ties::Even) => f16(bits as u16),
        ("bf16", Ties::Even) => bf16(bits as u16),
        ("e4m3", Ties::Even) => e4m3(bits as u8),
        ("e5m2", Ties::Even) => e5m2(bits as u8),
        ("f16", Ties::Up) => f16_std(bits as u16),
        ("bf16", Ties::Up) => bf16_std(bits as u16),
        ("e4m3", Ties::Up) => e4m3_std(bits as u8),
        ("e5m2", Ties::Up) => e5m2_std(bits as u8),
        _ => panic!("no fast formatter for {}", fmt.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bigint::Big;
    use crate::format::SMALL_FORMATS;
    use crate::reference::{ratio, shortest_bits_with};

    /// Every bit pattern of every small format against the big-integer
    /// reference: this test is the proof that the formatters are exact.
    #[test]
    fn exhaustive_against_reference() {
        for fmt in SMALL_FORMATS {
            for ties in [Ties::Even, Ties::Up] {
                let n = 1u32 << fmt.total_bits();
                let mut finite = 0;
                for bits in 0..n {
                    let got = by_format(&fmt, bits, ties).decimal();
                    let want = shortest_bits_with(&fmt, bits as u64, ties);
                    assert_eq!(got, want, "{} bits {bits:#x} {ties:?}", fmt.name);
                    finite += want.is_some() as u32;
                }
                assert!(finite > n / 2);
            }
        }
    }

    /// The decimal exponents used are the true floor(log10 W).
    #[test]
    fn decimal_exponents_are_exact() {
        for fmt in SMALL_FORMATS {
            for raw in 1..=fmt.max_raw_exp() {
                let q = fmt.q_of_raw(raw);
                for narrow in [false, true] {
                    let k = decimal_exponent(q, narrow);
                    // W = 2^q or 3 * 2^(q-2); check 10^k <= W < 10^(k+1).
                    let w = if narrow { Big::from_u64(3) } else { Big::from_u64(4) };
                    let (wn, wd) = ratio(&w, q - 2, 0);
                    let (lo_n, lo_d) = ratio(&Big::one(), 0, k);
                    let (hi_n, hi_d) = ratio(&Big::one(), 0, k + 1);
                    assert!(lo_n.mul(&wd) <= wn.mul(&lo_d), "{} q={q}", fmt.name);
                    assert!(wn.mul(&hi_d) < hi_n.mul(&wd), "{} q={q}", fmt.name);
                }
            }
        }
    }
}
