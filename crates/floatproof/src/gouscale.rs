//! Integer model of Go's floating-point printing and parsing by fast
//! unrounded scaling (`src/internal/strconv/uscale.go`, Russ Cox, commit
//! 71300e80 of 2026-05-20, first released in go1.27rc1; the file is identical
//! in go1.27.0 through go1.27.5 and on master as of 2026-12-08).
//!
//! Each function follows the Go source line by line with the same integer
//! widths: `uscale`, `prescale`, `shortFloat` and `parseFloat64`/`parseFloat32`
//! with `pack64`/`pack32`, plus the bit handling in `ftoa64`/`ftoa32` that
//! calls `shortFloat`. The power-of-ten table is Go's `pow10Tab`, extracted
//! from the Go source into `data/go_pow10tab.txt` (see
//! `research/floatproof/gouscale/extract_pow10tab.py`); the certificate
//! re-derives every entry it uses.
//!
//! `uscale_w` is the same `uscale` code for a word of `w` bits (`w = 64` is
//! Go's); GOUSCALE.md proves a lemma about it for every `w` and the gate checks
//! the lemma exhaustively for small `w`.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::format::Format;
use crate::reference::Decimal;

/// Injected defect (0 = none). See [`MUTATIONS`].
pub static MUTATION: AtomicU8 = AtomicU8::new(0);

/// The injected defects, numbered from 1.
pub const MUTATIONS: [&str; 8] = [
    "uscale: sticky from `mid-mid2 > 0` instead of `> 1`",
    "uscale: drop the borrow `hi -= mid < mid2`",
    "uscale: fast path returns `hi>>s` without the sticky bit",
    "pow10Tab: round 10^p * 2^be down instead of up",
    "log2Pow10: multiplier 108852 instead of 108853",
    "skewed: offset 261663 dropped",
    "shortFloat: endpoints of odd significands treated as included (no nudge)",
    "parseFloat: unmin(x) = 4x - 1 instead of 4x - 2",
];

fn mutation() -> u8 {
    MUTATION.load(Ordering::Relaxed)
}

/// The table text, `p hi lo be` per line after `#` comments.
pub const TABLE_TEXT: &str = include_str!("../data/go_pow10tab.txt");
pub const POW10_MIN: i32 = -348;
pub const POW10_MAX: i32 = 347;

/// Go's `pow10Tab` as `(hi, lo)` with `pm = hi*2^64 - lo`, indexed by `p - POW10_MIN`.
pub fn table() -> Vec<(u64, u64)> {
    let mut out = Vec::with_capacity((POW10_MAX - POW10_MIN + 1) as usize);
    for line in TABLE_TEXT.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let mut it = line.split_whitespace();
        let p: i32 = it.next().and_then(|s| s.parse().ok()).expect("p");
        assert_eq!(p, POW10_MIN + out.len() as i32, "table out of order");
        let hi = u64::from_str_radix(it.next().expect("hi"), 16).expect("hi hex");
        let lo = u64::from_str_radix(it.next().expect("lo"), 16).expect("lo hex");
        out.push((hi, lo));
    }
    assert_eq!(out.len(), (POW10_MAX - POW10_MIN + 1) as usize);
    if mutation() == 4 {
        // pm - 1 (a floor in place of the ceiling) for every inexact entry:
        // 10^p * 2^(127 - lp) is an integer only for p in 0..=55.
        for (i, (hi, lo)) in out.iter_mut().enumerate() {
            let p = POW10_MIN + i as i32;
            if !(0..=55).contains(&p) {
                *lo = lo.wrapping_add(1);
                if *lo == 0 {
                    *hi -= 1;
                }
            }
        }
    }
    out
}

/// `log10Pow2(x) = floor(x * log10 2)` by Go's formula.
pub fn log10_pow2(x: i64) -> i64 {
    (x * 78913) >> 18
}

/// `log2Pow10(x) = floor(x * log2 10)` by Go's formula.
pub fn log2_pow10(x: i64) -> i64 {
    let k = if mutation() == 5 { 108852 } else { 108853 };
    (x * k) >> 15
}

/// `skewed(e) = floor(log10(3/4 * 2^e))` by Go's formula.
pub fn skewed(e: i64) -> i64 {
    let off = if mutation() == 6 { 0 } else { 261663 };
    (e * 631305 - off) >> 21
}

/// Go's `scaler`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scaler {
    pub pm_hi: u64,
    pub pm_lo: u64,
    pub s: i64,
}

/// Go's `prescale(&pre, e, p, lp)`.
pub fn prescale(tab: &[(u64, u64)], e: i64, p: i64, lp: i64) -> Scaler {
    let (pm_hi, pm_lo) = tab[(p - POW10_MIN as i64) as usize];
    Scaler { pm_hi, pm_lo, s: -(e + lp + 3) }
}

/// Go's `uscale` for a word of `w` bits (2 <= w <= 64): `x`, `pm_hi`, `pm_lo`
/// are below `2^w`, the shift is `s mod w`, products are `w x w -> 2w`.
pub fn uscale_w(w: u32, x: u64, pm_hi: u64, pm_lo: u64, s: i64) -> u64 {
    let mask: u128 = if w == 64 { u64::MAX as u128 } else { (1u128 << w) - 1 };
    let mul = |a: u64, b: u64| -> (u64, u64) {
        let p = a as u128 * b as u128;
        ((p >> w) as u64, (p & mask) as u64)
    };
    let (mut hi, mid) = mul(x, pm_hi);
    // Go: `s := c.s & 63` (the identity for s in [0, 63]); s mod w in general.
    let s = s.rem_euclid(w as i64) as u32;
    if hi >> s << s != hi {
        return hi >> s | (mutation() != 3) as u64;
    }
    let (mid2, _) = mul(x, pm_lo);
    if mutation() != 2 {
        hi = hi.wrapping_sub((mid < mid2) as u64) & mask as u64;
    }
    let diff = (mid.wrapping_sub(mid2)) & mask as u64;
    let sticky = if mutation() == 1 { diff > 0 } else { diff > 1 };
    hi >> s | sticky as u64
}

/// Go's `uscale(x, &pre)`.
#[inline]
pub fn uscale(x: u64, c: &Scaler) -> u64 {
    uscale_w(64, x, c.pm_hi, c.pm_lo, c.s)
}

// The `unrounded` methods.
pub fn u_floor(u: u64) -> u64 {
    u >> 2
}
pub fn u_round(u: u64) -> u64 {
    (u.wrapping_add(1).wrapping_add((u >> 2) & 1)) >> 2
}
pub fn u_ceil(u: u64) -> u64 {
    u.wrapping_add(3) >> 2
}
pub fn u_nudge(u: u64, delta: i64) -> u64 {
    u.wrapping_add(delta as u64)
}
/// Go's `unmin(x) = x<<2 - 2`.
pub fn unmin(x: u64) -> u64 {
    if mutation() == 8 { (x << 2) - 1 } else { (x << 2) - 2 }
}

/// Go's per-type constants: `mantBits`, `minExp = (1 + bias) - 63`, plus the
/// exponent width and the IEEE bias (positive) for packing.
#[derive(Clone, Copy, Debug)]
pub struct GoFloat {
    pub mant_bits: u32,
    pub exp_bits: u32,
    pub bias: i64,
    pub min_exp: i64,
}

impl GoFloat {
    pub const fn of(f: &Format) -> GoFloat {
        GoFloat { mant_bits: f.frac_bits, exp_bits: f.exp_bits, bias: f.bias as i64, min_exp: 1 - f.bias as i64 - 63 }
    }
}

pub const GO_F64: GoFloat = GoFloat::of(&crate::format::F64);
pub const GO_F32: GoFloat = GoFloat::of(&crate::format::F32);

/// Go's `shortFloat[F](m, e)`: shortest decimal `d * 10^p` of `m * 2^e`, `m`
/// left-justified (bit 63 set).
pub fn short_float(tab: &[(u64, u64)], g: &GoFloat, m: u64, e: i64) -> (u64, i64) {
    let mant_bits = g.mant_bits as i64;
    let min_exp = g.min_exp;
    let (min, max, odd, p);
    let mut z = 63 - mant_bits;
    if m == 1 << 63 && e > min_exp {
        p = -skewed(e + z);
        min = m - (1u64 << (z - 2));
        max = m + (1u64 << (z - 1));
        odd = ((m >> z) & 1) as i64;
    } else if e >= min_exp {
        p = -log10_pow2(e + z);
        min = m - (1u64 << (z - 1));
        max = m + (1u64 << (z - 1));
        odd = ((m >> z) & 1) as i64;
    } else {
        z += min_exp - e;
        p = -log10_pow2(e + z);
        min = m - (1u64 << (z - 1));
        max = m + (1u64 << (z - 1));
        odd = ((m >> z) & 1) as i64;
    }
    let pre = prescale(tab, e, p, log2_pow10(p));
    let nud = if mutation() == 7 { 0 } else { odd };
    let dmin = u_ceil(u_nudge(uscale(min, &pre), nud));
    let dmax = u_floor(u_nudge(uscale(max, &pre), -nud));
    let d = dmax / 10;
    if d * 10 >= dmin {
        return (d, -(p - 1));
    }
    let mut d = dmin;
    if d < dmax {
        d = u_round(uscale(m, &pre));
    }
    (d, -p)
}

/// The arguments `ftoa64`/`ftoa32` pass to `shortFloat` for a finite nonzero
/// bit pattern (sign ignored): `(m, e - mantBits)`.
pub fn ftoa_args(g: &GoFloat, bits: u64) -> (u64, i64) {
    let mb = g.mant_bits;
    let mut exp = ((bits >> mb) & ((1u64 << g.exp_bits) - 1)) as i64;
    let mut mant = bits & ((1u64 << mb) - 1);
    if exp == 0 {
        exp += 1;
    } else {
        mant |= 1 << mb;
    }
    exp -= g.bias;
    let s = mant.leading_zeros() as i64;
    (mant << s, exp - s - mb as i64)
}

/// `strconv.FormatFloat(x, 'e', -1, bits)` digits for a finite nonzero
/// pattern, as a normalized decimal (setDigits strips trailing zeros).
pub fn shortest(tab: &[(u64, u64)], g: &GoFloat, bits: u64) -> Decimal {
    let (m, e) = ftoa_args(g, bits);
    let (d, p) = short_float(tab, g, m, e);
    Decimal { digits: d, exp: p as i32 }.normalized()
}

/// Go's `pack64`/`pack32`: bits of `m * 2^e` for a mantissa of at most
/// `mantBits + 1` bits; `true` when the result overflowed to infinity.
pub fn pack(g: &GoFloat, m: u64, e: i64) -> (u64, bool) {
    let mb = g.mant_bits;
    let k = g.bias + mb as i64; // 1075 or 150
    let inf = (1i64 << g.exp_bits) - 1;
    if m & (1 << mb) == 0 {
        return (m, false);
    }
    if e >= inf - k {
        return (m & (1 << (mb + g.exp_bits)) | (inf as u64) << mb, true);
    }
    ((m & !(1u64 << mb)) | ((k + e) as u64) << mb, false)
}

/// Go's `parseFloat64(d, p, 0)` / `parseFloat32`: bits of `d * 10^p` rounded
/// to nearest even, for `d` in `[1, 2^64)`; `true` on overflow (ErrRange).
pub fn parse_float(tab: &[(u64, u64)], g: &GoFloat, d: u64, p: i64) -> (u64, bool) {
    let b = 64 - d.leading_zeros() as i64;
    let lp = log2_pow10(p);
    let cap = g.bias - 1 + g.mant_bits as i64; // 1074 or 149
    let mut e = cap.min(g.mant_bits as i64 + 1 - b - lp);
    let pre = prescale(tab, e - (64 - b), p, lp);
    if pre.s >= 64 {
        return (0, false);
    }
    let mut u = uscale(d << (64 - b), &pre);
    let s = (u >= unmin(1 << (g.mant_bits + 1))) as u32;
    u = u >> s | u & 1;
    e -= s as i64;
    pack(g, u_round(u), -e)
}

/// The `s` of `prescale` for a parse call (the zero shortcut is `s >= 64`).
pub fn parse_shift(g: &GoFloat, b: i64, p: i64) -> (i64, i64) {
    let lp = log2_pow10(p);
    let cap = g.bias - 1 + g.mant_bits as i64;
    let e = cap.min(g.mant_bits as i64 + 1 - b - lp);
    (e, -(e - (64 - b) + lp + 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_parses_and_known_values_print() {
        let t = table();
        // 10^0 is exactly 2^127 scaled: hi = 2^63, lo = 0.
        assert_eq!(t[(0 - POW10_MIN) as usize], (1 << 63, 0));
        for (bits, want) in [
            (1.0f64.to_bits(), (1, 0)),
            (0.1f64.to_bits(), (1, -1)),
            (5e-324f64.to_bits(), (5, -324)),
            (1e23f64.to_bits(), (1, 23)),
            (f64::MAX.to_bits(), (17976931348623157, 292)),
            (2f64.powi(-1022).to_bits(), (22250738585072014, -324)),
        ] {
            let d = shortest(&t, &GO_F64, bits);
            assert_eq!((d.digits, d.exp), want);
        }
        for (s, want) in [(1u64, 0i64), (1, -1), (5, -324), (1, 23), (17976931348623157, 292), (2, -324)] {
            let (bits, ovf) = parse_float(&t, &GO_F64, s, want);
            let x = format!("{s}e{want}").parse::<f64>().unwrap();
            assert_eq!((bits, ovf), (x.to_bits(), false), "{s}e{want}");
        }
        assert!(parse_float(&t, &GO_F64, 18, 307).1);
    }
}
