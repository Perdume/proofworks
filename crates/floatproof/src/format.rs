//! Binary floating-point formats and bit-pattern decoding.
//!
//! A finite non-zero value decodes to `c * 2^q` with `c` the full integer
//! significand (implicit bit included for normals). The rounding interval of
//! that value, the set of reals that round-to-nearest-even back to it, is
//! `[v - lower, v + upper]` with `upper = 2^(q-1)` and `lower = upper`, except
//! at the bottom of a binade above the smallest normal exponent, where the
//! spacing below halves and `lower = 2^(q-2)`. Both ends belong to the interval
//! exactly when `c` is even. This holds for the largest finite value too: its
//! upper midpoint ties to the (even) next power of two, which overflows.

/// What the all-ones exponent field means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    /// IEEE 754: all-ones exponent is infinity (zero fraction) or NaN.
    Ieee,
    /// OCP 8-bit "FN" encodings (E4M3FN): no infinities, only the all-ones
    /// exponent with all-ones fraction is NaN; the rest of that binade is finite.
    FiniteNan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub name: &'static str,
    /// Stored fraction bits (precision minus one).
    pub frac_bits: u32,
    pub exp_bits: u32,
    pub bias: i32,
    pub special: Special,
}

impl Format {
    pub const fn total_bits(&self) -> u32 {
        1 + self.exp_bits + self.frac_bits
    }
    pub const fn precision(&self) -> u32 {
        self.frac_bits + 1
    }
    /// Exponent `q` of the last significand bit for raw exponent field `raw`.
    pub const fn q_of_raw(&self, raw: u32) -> i32 {
        let r = if raw == 0 { 1 } else { raw as i32 };
        r - self.bias - self.frac_bits as i32
    }
    pub const fn q_min(&self) -> i32 {
        self.q_of_raw(1)
    }
    pub const fn max_raw_exp(&self) -> u32 {
        (1 << self.exp_bits) - 1
    }
}

pub const F64: Format = Format { name: "f64", frac_bits: 52, exp_bits: 11, bias: 1023, special: Special::Ieee };
pub const F32: Format = Format { name: "f32", frac_bits: 23, exp_bits: 8, bias: 127, special: Special::Ieee };
pub const F16: Format = Format { name: "f16", frac_bits: 10, exp_bits: 5, bias: 15, special: Special::Ieee };
pub const BF16: Format = Format { name: "bf16", frac_bits: 7, exp_bits: 8, bias: 127, special: Special::Ieee };
/// OCP 8-bit floating point E4M3 (`float8_e4m3fn`): max 448, no infinities.
pub const E4M3: Format = Format { name: "e4m3", frac_bits: 3, exp_bits: 4, bias: 7, special: Special::FiniteNan };
/// OCP 8-bit floating point E5M2 (`float8_e5m2`): IEEE-style, max 57344.
pub const E5M2: Format = Format { name: "e5m2", frac_bits: 2, exp_bits: 5, bias: 15, special: Special::Ieee };

/// All formats this crate formats exhaustively (16 bits or fewer).
pub const SMALL_FORMATS: [Format; 4] = [F16, BF16, E4M3, E5M2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Nan,
    Inf { neg: bool },
    Zero { neg: bool },
    /// `c * 2^q`; `narrow_below` marks the halved spacing below a binade start.
    Finite { neg: bool, c: u64, q: i32, narrow_below: bool },
}

impl Format {
    pub fn decode(&self, bits: u64) -> Class {
        let fb = self.frac_bits;
        let frac = bits & ((1u64 << fb) - 1);
        let raw = ((bits >> fb) & ((1u64 << self.exp_bits) - 1)) as u32;
        let neg = (bits >> (fb + self.exp_bits)) & 1 == 1;
        if raw == self.max_raw_exp() {
            match self.special {
                Special::Ieee => return if frac == 0 { Class::Inf { neg } } else { Class::Nan },
                Special::FiniteNan => {
                    if frac == (1u64 << fb) - 1 {
                        return Class::Nan;
                    }
                }
            }
        }
        if raw == 0 {
            if frac == 0 {
                return Class::Zero { neg };
            }
            return Class::Finite { neg, c: frac, q: self.q_of_raw(0), narrow_below: false };
        }
        Class::Finite { neg, c: frac | (1u64 << fb), q: self.q_of_raw(raw), narrow_below: frac == 0 && raw > 1 }
    }
}

impl Format {
    /// The exact value of a bit pattern as f64 (every format here of 32 bits
    /// or fewer embeds exactly). NaN patterns give NaN.
    pub fn to_f64(&self, bits: u64) -> f64 {
        match self.decode(bits) {
            Class::Nan => f64::NAN,
            Class::Inf { neg } => {
                if neg {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                }
            }
            Class::Zero { neg } => {
                if neg {
                    -0.0
                } else {
                    0.0
                }
            }
            Class::Finite { neg, c, q, .. } => {
                // c < 2^53 and 2^q, 2^(q - q/2) are exact f64 powers of two.
                let p2 = |e: i32| f64::from_bits(((e + 1023) as u64) << 52);
                let mag = (c as f64) * p2(q / 2) * p2(q - q / 2);
                if neg { -mag } else { mag }
            }
        }
    }

    /// Round an f64 to this format, to nearest with ties to even. Overflow
    /// gives infinity for IEEE formats and NaN for E4M3FN (OCP non-saturating
    /// conversion). Only for formats narrower than f64.
    pub fn round_f64(&self, x: f64) -> u64 {
        let fb = self.frac_bits;
        let sign = (x.is_sign_negative() as u64) << (fb + self.exp_bits);
        let max_raw = self.max_raw_exp() as u64;
        let nan = sign | (max_raw << fb) | ((1u64 << fb) - 1);
        if x.is_nan() {
            return nan;
        }
        let inf_or_nan = match self.special {
            Special::Ieee => sign | (max_raw << fb),
            Special::FiniteNan => nan,
        };
        if x.is_infinite() {
            return inf_or_nan;
        }
        let b = x.to_bits();
        let (mut m, mut e) = ((b & ((1 << 52) - 1)), ((b >> 52) & 0x7ff) as i32);
        if e == 0 {
            if m == 0 {
                return sign;
            }
            e = 1;
        } else {
            m |= 1 << 52;
        }
        let e = e - 1075; // x = m * 2^e
        let top = 63 - m.leading_zeros() as i32 + e; // floor(log2 |x|)
        let q = (top - fb as i32).max(self.q_min());
        let (mut c, mut q) = if e >= q {
            (m << (e - q), q)
        } else {
            let s = (q - e) as u32;
            if s > 54 {
                (0, q)
            } else {
                let c = m >> s;
                let rem = m & ((1u64 << s) - 1);
                let half = 1u64 << (s - 1);
                let up = rem > half || (rem == half && c & 1 == 1);
                (c + up as u64, q)
            }
        };
        if c >> (fb + 1) != 0 {
            c >>= 1;
            q += 1;
        }
        if c == 0 {
            return sign;
        }
        let raw = if c >> fb == 0 { 0 } else { (q - self.q_min() + 1) as u64 };
        let frac = c & ((1u64 << fb) - 1);
        let finite_top = match self.special {
            Special::Ieee => raw >= max_raw,
            Special::FiniteNan => raw > max_raw || (raw == max_raw && frac == (1u64 << fb) - 1),
        };
        if finite_top {
            return inf_or_nan;
        }
        sign | (raw << fb) | frac
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_matches_native_f32_and_f64() {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..100_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            for (fmt, bits, native) in [(F64, s, f64::from_bits(s)), (F32, s & 0xffff_ffff, f32::from_bits(s as u32) as f64)] {
                match fmt.decode(bits) {
                    Class::Nan => assert!(native.is_nan()),
                    Class::Inf { neg } => assert!(native.is_infinite() && native.is_sign_negative() == neg),
                    Class::Zero { neg } => assert!(native == 0.0 && native.is_sign_negative() == neg),
                    Class::Finite { neg, c, q, .. } => {
                        // c * 2^q exactly, through two f64 multiplications by powers of two.
                        let mag = (c as f64) * 2f64.powi(q / 2) * 2f64.powi(q - q / 2);
                        assert_eq!(if neg { -mag } else { mag }, native);
                    }
                }
            }
        }
    }

    #[test]
    fn rounding_matches_native_f32_and_roundtrips() {
        let mut s = 0x0123_4567_89ab_cdefu64;
        for _ in 0..200_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let x = f64::from_bits(s);
            let r = F32.round_f64(x) as u32;
            let n = x as f32;
            assert!(r == n.to_bits() || (n.is_nan() && f32::from_bits(r).is_nan()), "{x:e}");
            let y = (s >> 40) as f32 as f64 * 2f64.powi((s % 80) as i32 - 40);
            assert_eq!(F32.round_f64(y) as u32, (y as f32).to_bits());
        }
        for fmt in [F16, BF16, E4M3, E5M2] {
            for bits in 0..1u64 << fmt.total_bits() {
                let x = fmt.to_f64(bits);
                if x.is_nan() {
                    continue;
                }
                assert_eq!(fmt.round_f64(x), bits, "{} {bits:#x}", fmt.name);
            }
        }
        assert_eq!(E4M3.round_f64(464.0), 0x7e); // tie to the even 448
        assert_eq!(E4M3.round_f64(464.1), 0x7f); // past it: NaN
        assert_eq!(F16.round_f64(65520.0), 0x7c00); // tie to the even 2^16: inf
        assert_eq!(F16.round_f64(65519.9), 0x7bff);
        assert_eq!(BF16.round_f64(f32::from_bits(0x3f80_8000) as f64), 0x3f80); // tie, even
        assert_eq!(BF16.round_f64(f32::from_bits(0x3f81_8000) as f64), 0x3f82);
    }

    #[test]
    fn e4m3_specials() {
        assert_eq!(E4M3.decode(0x7f), Class::Nan);
        assert_eq!(E4M3.decode(0xff), Class::Nan);
        // 0x7e = 1.75 * 2^8 = 448, the largest finite value.
        assert_eq!(E4M3.decode(0x7e), Class::Finite { neg: false, c: 14, q: 5, narrow_below: false });
        assert_eq!(E4M3.decode(0x78), Class::Finite { neg: false, c: 8, q: 5, narrow_below: true });
        assert_eq!(E5M2.decode(0x7c), Class::Inf { neg: false });
        assert_eq!(E5M2.decode(0x7b), Class::Finite { neg: false, c: 7, q: 13, narrow_below: false });
    }
}
