//! An integer model of zmij 1.0.23's `to_decimal` (src/lib.rs lines
//! 1369-1503), the kernel behind serde_json 1.0.157's float output.
//!
//! Every constant and operation is transcribed from the crate source with the
//! default build configuration (`ExpShiftTable::ENABLE`, uncompressed table,
//! `EXTRA_SHIFT = 6`, `biased_half = 2^63 + 6`). The research harness
//! (`research/floatproof/harness`) runs the real crate on every value the
//! certificate singles out and on random inputs, so a transcription slip
//! shows up as a disagreement there.

use core::sync::atomic::{AtomicU8, Ordering};

use crate::bigint::Big;
use crate::reference::Decimal;

/// A deliberate defect injected into the model, so that `make verify` can
/// show the certificate derivation rejects a wrong formatter (0 = faithful).
/// See [`MUTATIONS`].
pub static MUTATION: AtomicU8 = AtomicU8::new(0);

/// The injected defects: what each one changes in zmij's arithmetic.
pub const MUTATIONS: [&str; 6] = [
    "biased_half = 2^63 (drop zmij's +6)",
    "drop the `fractional == 2^62 -> digit 2` special case",
    "drop the `+ even` from half_ulp",
    "biased_half = 2^63 - 6",
    "round_down = half_ulp >= fractional",
    "shift one too large",
];

fn mutation() -> u8 {
    MUTATION.load(Ordering::Relaxed)
}

/// Which zmij path a value takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    F64,
    F32,
}

impl Width {
    /// Bits of `fractional` (64 for f64, 34 for f32).
    pub const fn frac_bits(self) -> u32 {
        match self {
            Width::F64 => 64,
            Width::F32 => 34,
        }
    }
    /// zmij's EXP_OFFSET: bias + fraction bits.
    pub const fn exp_offset(self) -> i32 {
        match self {
            Width::F64 => 1075,
            Width::F32 => 150,
        }
    }
    pub const fn sig_bits(self) -> u32 {
        match self {
            Width::F64 => 52,
            Width::F32 => 23,
        }
    }
    pub const fn max_raw_exp(self) -> i32 {
        match self {
            Width::F64 => 2046,
            Width::F32 => 254,
        }
    }
    /// The `digit` rounding bias: `biased_half` for f64, `1 << 33` for f32.
    pub fn digit_bias(self) -> u128 {
        match self {
            Width::F64 => (1u128 << 63) + 6,
            Width::F32 => 1u128 << 33,
        }
    }
    /// The `fractional` value zmij maps to digit 2 ("round 2.5 to 2").
    pub const fn special_fraction(self) -> u64 {
        match self {
            Width::F64 => 1 << 62,
            Width::F32 => 1 << 32,
        }
    }
}

/// `compute_dec_exp`: floor(log10(2^e)) if regular, floor(log10(3/4 * 2^e)) otherwise.
pub const fn compute_dec_exp(bin_exp: i32, regular: bool) -> i32 {
    (bin_exp * 315_653 - (!regular as i32) * 131_072) >> 20
}

/// The decimal exponent zmij uses on Apple targets (`USE_UMUL128_HI64`):
/// `umul128_hi64(bin_exp as u64, 78913 << 46) as i32`.
pub fn compute_dec_exp_apple(bin_exp: i32) -> i32 {
    (((bin_exp as i64 as u64 as u128) * ((78_913u128) << 46)) >> 64) as u64 as u32 as i32
}

/// `compute_exp_shift(bin_exp, dec_exp)` before the `as u8` (bin_exp + floor(log2 10^-dec_exp) + 1).
pub const fn compute_exp_shift(bin_exp: i32, dec_exp: i32) -> i32 {
    let pow10_bin_exp = (-dec_exp * 217_707) >> 16;
    bin_exp + pow10_bin_exp + 1
}

/// The 128-bit significand of 10^i rounded down, normalized to [2^127, 2^128)
/// (zmij's `pow10_significands.get_unchecked(-dec_exp - 1)` with i = -dec_exp - 1).
pub fn pow10_significand(i: i32) -> u128 {
    let v = if i >= 0 {
        let p = Big::pow(10, i as u32);
        let l = p.bits() - 1; // floor(log2 10^i)
        if l <= 127 { p.shl(127 - l) } else { p.shr(l - 127) }
    } else {
        let p = Big::pow(10, (-i) as u32);
        // floor(log2 10^-|i|) = -bits(10^|i|) since 10^|i| is not a power of two.
        Big::pow2(127 + p.bits()).div(&p)
    };
    v.to_u128().expect("128-bit significand")
}

/// Per-exponent constants of the regular path.
#[derive(Clone, Copy, Debug)]
pub struct Regular {
    pub width: Width,
    pub raw_exp: i32,
    /// Value = sig * 2^bin_exp.
    pub bin_exp: i32,
    /// The integral part counts units of 10^(dec_exp + 1).
    pub dec_exp: i32,
    /// `shift` after all adjustments (f64: table value; f32: table value + 28).
    pub shift: u32,
    /// The table entry 10^(-dec_exp-1) (f32 uses only its high half).
    pub pow10: u128,
}

impl Regular {
    pub fn new(width: Width, raw_exp: i32) -> Regular {
        assert!(raw_exp >= 1 && raw_exp <= width.max_raw_exp());
        let bin_exp = raw_exp - width.exp_offset();
        let dec_exp = compute_dec_exp(bin_exp, true);
        // ExpShiftTable entry for f64 index bin_exp + 1075 (f32 indexes the f64
        // table with its own bin_exp, which lands on the same formula).
        let t = compute_exp_shift(bin_exp, dec_exp + 1) + 6 + (mutation() == 6) as i32;
        assert!((0..=255).contains(&t));
        let shift = match width {
            Width::F64 => t as u32,
            Width::F32 => (t + 28) as u32,
        };
        Regular { width, raw_exp, bin_exp, dec_exp, shift, pow10: pow10_significand(-dec_exp - 1) }
    }

    pub fn pow10_hi(&self) -> u64 {
        (self.pow10 >> 64) as u64
    }

    /// `half_ulp` without the `even` term.
    pub fn half_ulp_base(&self) -> u64 {
        match self.width {
            Width::F64 => self.pow10_hi() >> (6 + 1 - self.shift),
            Width::F32 => self.pow10_hi() >> (65 - self.shift),
        }
    }

    /// The product split as zmij reads it: (integral, fractional) before rounding.
    pub fn product(&self, sig: u64) -> (u64, u64) {
        match self.width {
            Width::F64 => {
                let y = sig << self.shift;
                let (hi, lo) = ((self.pow10 >> 64) as u64, self.pow10 as u64);
                // umul192_hi128 = floor((hi*2^64 + lo) * y / 2^64), exactly.
                let p = hi as u128 * y as u128;
                let lo2 = (p as u64).wrapping_add(((lo as u128 * y as u128) >> 64) as u64);
                let phi = (p >> 64) as u64 + (lo2 < p as u64) as u64;
                (phi >> 6, (phi << 58) | (lo2 >> 6))
            }
            Width::F32 => {
                let y = sig << self.shift;
                let p = (((self.pow10_hi() + 1) as u128 * y as u128) >> 64) as u64;
                (p >> 34, p & ((1u64 << 34) - 1))
            }
        }
    }

    /// The three decisions zmij takes from `fractional` and the parity.
    pub fn decide(&self, fractional: u64, even: bool) -> Decision {
        let m = mutation();
        let h = self.half_ulp_base() + (even && m != 3) as u64;
        let (round_up, mut round_down) = match self.width {
            Width::F64 => (fractional.wrapping_add(h) < fractional, h > fractional),
            Width::F32 => (((fractional + h) >> 34) != 0, h > fractional),
        };
        if m == 5 {
            round_down = h >= fractional;
        }
        let fb = self.width.frac_bits();
        let bias = match (m, self.width) {
            (1, Width::F64) => 1u128 << 63,
            (4, Width::F64) => (1u128 << 63) - 6,
            (1 | 4, Width::F32) => (1u128 << 33) - 1,
            _ => self.width.digit_bias(),
        };
        let mut digit = ((fractional as u128 * 10 + bias) >> fb) as u8;
        if fractional == self.width.special_fraction() && m != 2 {
            digit = 2;
        }
        Decision { round_up, round_down, digit }
    }

    /// Full regular-path result for one significand.
    pub fn to_decimal(&self, sig: u64) -> Raw {
        let (integral, fractional) = self.product(sig);
        let d = self.decide(fractional, sig & 1 == 0);
        Raw {
            sig: integral + d.round_up as u64,
            exp: self.dec_exp,
            last_digit: d.digit,
            has_last_digit: !(d.round_up || d.round_down),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub round_up: bool,
    pub round_down: bool,
    pub digit: u8,
}

/// `ToDecimalResult`: value = sig * 10^(exp+1), or (10*sig + last_digit) * 10^exp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    pub sig: u64,
    pub exp: i32,
    pub last_digit: u8,
    pub has_last_digit: bool,
}

/// What a `Raw` means, and whether zmij's writer prints it in shortest form:
/// a written last digit must be 1..=9 (0 would print a trailing zero, 10 a ':').
pub fn interpret(r: Raw) -> (Decimal, Option<&'static str>) {
    if r.has_last_digit {
        let d = Decimal { digits: r.sig * 10 + r.last_digit as u64, exp: r.exp }.normalized();
        let defect = match r.last_digit {
            0 => Some("trailing zero digit"),
            1..=9 => None,
            _ => Some("last digit above 9"),
        };
        (d, defect)
    } else {
        (Decimal { digits: r.sig, exp: r.exp + 1 }.normalized(), None)
    }
}

/// The irregular path (`!regular`: a power of two above the smallest normal binade,
/// and also zmij's raw_exp 1 with zero fraction).
pub fn irregular(width: Width, raw_exp: i32) -> Raw {
    let bin_exp = raw_exp - width.exp_offset();
    let bin_sig: u64 = 1 << width.sig_bits();
    let dec_exp = compute_dec_exp(bin_exp, false);
    let shift = (compute_exp_shift(bin_exp, dec_exp + 1) + 6) as u32;
    let pow10 = pow10_significand(-dec_exp - 1);
    let y = bin_sig << shift;
    if width == Width::F32 {
        // `bin_sig << shift` happens in u32 before widening.
        assert!(y < 1 << 32);
    }
    let (hi, lo) = ((pow10 >> 64) as u64, pow10 as u64);
    let p = hi as u128 * y as u128;
    let lo2 = (p as u64).wrapping_add(((lo as u128 * y as u128) >> 64) as u64);
    let phi = (p >> 64) as u64 + (lo2 < p as u64) as u64;
    let mut integral = phi >> 6;
    let fractional = (phi << 58) | (lo2 >> 6);
    let half_ulp = hi >> (6 + 1 - shift);
    let round_up = half_ulp > u64::MAX - fractional;
    let round_down = (half_ulp >> 1) > fractional;
    integral += round_up as u64;
    let mut digit = ((fractional as u128 * 10 + (1u128 << 63) - 1) >> 64) as i32;
    let lo_d = ((fractional.wrapping_sub(half_ulp >> 1) as u128 * 10 + u64::MAX as u128) >> 64) as i32;
    if digit < lo_d {
        digit = lo_d;
    }
    Raw { sig: integral, exp: dec_exp, last_digit: digit as u8, has_last_digit: !(round_up || round_down) }
}

/// Per-exponent constants of one width, computed once (the table build uses
/// big integers; evaluating a value afterwards is a few machine operations).
pub struct Model {
    width: Width,
    regular: alloc::vec::Vec<Regular>,
    irregular: alloc::vec::Vec<Raw>,
}

impl Model {
    pub fn new(width: Width) -> Model {
        let regular = (1..=width.max_raw_exp()).map(|r| Regular::new(width, r)).collect();
        let irregular = (1..=width.max_raw_exp()).map(|r| irregular(width, r)).collect();
        Model { width, regular, irregular }
    }

    /// Same as [`to_decimal_bits`].
    pub fn to_decimal(&self, bits: u64) -> Raw {
        let sb = self.width.sig_bits();
        let sig = bits & ((1u64 << sb) - 1);
        let raw = ((bits >> sb) & if self.width == Width::F64 { 0x7ff } else { 0xff }) as usize;
        if raw == 0 {
            self.regular[0].to_decimal(sig)
        } else if sig == 0 {
            self.irregular[raw - 1]
        } else {
            self.regular[raw - 1].to_decimal(sig | (1u64 << sb))
        }
    }
}

/// zmij's `to_decimal` result for a positive finite bit pattern, as zmij's
/// `write` calls it (subnormals go through the regular path at raw_exp 1).
pub fn to_decimal_bits(width: Width, bits: u64) -> Raw {
    let sb = width.sig_bits();
    let sig = bits & ((1u64 << sb) - 1);
    let raw = ((bits >> sb) & if width == Width::F64 { 0x7ff } else { 0xff }) as i32;
    if raw == 0 {
        Regular::new(width, 1).to_decimal(sig)
    } else if sig == 0 {
        irregular(width, raw)
    } else {
        Regular::new(width, raw).to_decimal(sig | (1u64 << sb))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Class, F32, F64};
    use crate::reference::shortest;

    #[test]
    fn decimal_exponent_formulas_agree() {
        for e in -1200..1100 {
            assert_eq!(compute_dec_exp(e, true), compute_dec_exp_apple(e), "e={e}");
        }
    }

    /// zmij's write() takes the hundreds digit of |E| (0..=324) with
    /// `(e * DIV100_SIG) >> 19` (DIV100_SIG = 2^19 / 100 + 1), or on Apple
    /// targets with `umul128_hi64(e, 0x290000000000000)`. The Apple build is not
    /// run (PROOF.md section 7), so both formulas are checked here.
    #[test]
    fn exponent_hundreds_digit_formulas() {
        const DIV100_SIG: u32 = (1 << 19) / 100 + 1;
        for e in 0u32..=400 {
            assert_eq!((e * DIV100_SIG) >> 19, e / 100, "e={e}");
            assert_eq!(((e as u128 * 0x290000000000000u128) >> 64) as u32, e / 100, "e={e}");
        }
    }

    #[test]
    fn known_pow10_entries() {
        // 10^0 = 2^127 exactly; 10^1 = 0xa000.. normalized.
        assert_eq!(pow10_significand(0), 1u128 << 127);
        assert_eq!(pow10_significand(1) >> 124, 0xa);
        // zmij's POW10_MAJOR rows are inputs to Dougall Johnson's compression,
        // not table entries; its own test asserts the final table is the floor,
        // which is what pow10_significand computes. An exact row agrees:
        assert_eq!(pow10_significand(33), 0xc5371912364ce305_6c28000000000000);
    }

    #[test]
    fn model_matches_reference_on_random_and_edge_inputs() {
        let mut s = 0x0bad_5eed_1234_5678u64;
        for i in 0..200_000u64 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let (width, fmt, bits) =
                if i % 4 == 0 { (Width::F32, F32, (s >> 33) & 0x7fff_ffff) } else { (Width::F64, F64, s >> 1) };
            let Class::Finite { c, q, narrow_below, .. } = fmt.decode(bits) else { continue };
            let (got, defect) = interpret(to_decimal_bits(width, bits));
            assert_eq!(defect, None, "{bits:#x}");
            assert_eq!(got, shortest(c, q, narrow_below), "{:?} {bits:#x}", width);
        }
        for width in [Width::F64, Width::F32] {
            for raw in 1..=width.max_raw_exp() {
                let fmt = if width == Width::F64 { F64 } else { F32 };
                let bits = (raw as u64) << width.sig_bits();
                let Class::Finite { c, q, narrow_below, .. } = fmt.decode(bits) else { panic!() };
                let (got, defect) = interpret(irregular(width, raw));
                assert_eq!(defect, None);
                assert_eq!(got, shortest(c, q, narrow_below), "{:?} raw {raw}", width);
            }
        }
    }
}
