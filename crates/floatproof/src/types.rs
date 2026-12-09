//! `F16`, `BF16`, `E4M3` and `E5M2`: bit-pattern wrappers whose formatting
//! traits print exactly what std prints for a native float of that format.
//!
//! * `{}` (Display): shortest round-trip digits, positional (`0.00000006`).
//! * `{:?}` (Debug): positional with at least one fractional digit, switching
//!   to scientific below `1e-4` or from `1e16` (thresholds rounded to the
//!   format, as std compares them in the type itself).
//! * `{:e}` / `{:E}`: shortest digits in scientific notation.
//! * With a precision (`{:.3}`, `{:.2e}`) the output depends only on the exact
//!   value, so it is delegated to f32 (or f64), which holds it exactly.
//!
//! Widths, fill, alignment, `+` and sign-aware zero padding behave like std.
//! Exact ties between two equally short decimals break away from zero, as
//! std's Dragon4/Grisu do (`0.0078125` prints `0.007813`); use
//! [`crate::small`] for ties to even. For f16 all of this is checked byte for
//! byte against nightly std's own `f16` on every bit pattern.

use core::fmt;

use crate::format::{self, Format};
use crate::render::{self, Buf};
use crate::small::{self, Shortest};

macro_rules! small_float {
    ($(#[$doc:meta])* $name:ident, $bits:ty, $fmt:expr, $short:path) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        #[repr(transparent)]
        pub struct $name(pub $bits);

        impl $name {
            pub const FORMAT: Format = $fmt;
            pub const fn from_bits(bits: $bits) -> Self {
                $name(bits)
            }
            pub const fn to_bits(self) -> $bits {
                self.0
            }
            /// Round to nearest, ties to even.
            pub fn from_f64(x: f64) -> Self {
                $name(Self::FORMAT.round_f64(x) as $bits)
            }
            /// Round to nearest, ties to even (exact: an f32 widens to f64 exactly).
            pub fn from_f32(x: f32) -> Self {
                Self::from_f64(x as f64)
            }
            /// The exact value.
            pub fn to_f64(self) -> f64 {
                Self::FORMAT.to_f64(self.0 as u64)
            }
            /// The exact value (every value of this format is an f32).
            pub fn to_f32(self) -> f32 {
                self.to_f64() as f32
            }
            /// Shortest round-trip digits, exact ties broken like std (away
            /// from zero). [`crate::small`] has the ties-to-even variant.
            pub fn shortest(self) -> Shortest {
                $short(self.0)
            }
            fn magnitude_bits(self) -> u64 {
                (self.0 as u64) & ((1u64 << (Self::FORMAT.total_bits() - 1)) - 1)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_std(f, self.shortest(), self.to_f64(), Style::Display, false)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let m = self.magnitude_bits();
                let sci = (m != 0 && m < debug_lo(&Self::FORMAT)) || m >= debug_hi(&Self::FORMAT);
                write_std(f, self.shortest(), self.to_f64(), Style::Debug, sci)
            }
        }

        impl fmt::LowerExp for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_std(f, self.shortest(), self.to_f64(), Style::Exp(false), true)
            }
        }

        impl fmt::UpperExp for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write_std(f, self.shortest(), self.to_f64(), Style::Exp(true), true)
            }
        }

        impl From<$name> for f32 {
            fn from(x: $name) -> f32 {
                x.to_f32()
            }
        }

        impl From<$name> for f64 {
            fn from(x: $name) -> f64 {
                x.to_f64()
            }
        }
    };
}

small_float!(
    /// IEEE 754 binary16.
    F16, u16, format::F16, small::f16_std
);
small_float!(
    /// bfloat16: sign, 8 exponent bits, 7 fraction bits.
    BF16, u16, format::BF16, small::bf16_std
);
small_float!(
    /// OCP FP8 E4M3 (`float8_e4m3fn`): no infinities, max 448.
    E4M3, u8, format::E4M3, small::e4m3_std
);
small_float!(
    /// OCP FP8 E5M2 (`float8_e5m2`): IEEE-like, max 57344.
    E5M2, u8, format::E5M2, small::e5m2_std
);

#[derive(Clone, Copy)]
enum Style {
    Display,
    Debug,
    Exp(bool),
}

/// Magnitude bit pattern of the format's rounding of 1e-4 (std's Debug
/// switches to scientific strictly below it).
fn debug_lo(fmt: &Format) -> u64 {
    fmt.round_f64(1e-4)
}

/// Magnitude bit pattern of the format's rounding of 1e16 (scientific from
/// it up). For formats where 1e16 overflows this is the infinity/NaN pattern,
/// which finite values never reach.
fn debug_hi(fmt: &Format) -> u64 {
    fmt.round_f64(1e16)
}

fn write_std(f: &mut fmt::Formatter<'_>, s: Shortest, exact: f64, style: Style, sci: bool) -> fmt::Result {
    let (neg, digits, exp) = match s {
        Shortest::Finite { neg, digits, exp } if f.precision().is_none() => (neg, digits as u64, exp),
        // Precision given, or NaN / infinity: the text depends only on the
        // exact value, which f64 holds, so std's own code is the answer.
        _ => {
            return match style {
                Style::Display => fmt::Display::fmt(&exact, f),
                Style::Debug => fmt::Debug::fmt(&exact, f),
                Style::Exp(false) => fmt::LowerExp::fmt(&exact, f),
                Style::Exp(true) => fmt::UpperExp::fmt(&exact, f),
            };
        }
    };
    let mut buf = Buf::new();
    match (style, sci) {
        (Style::Exp(upper), _) => render::scientific(&mut buf, digits, exp, upper)?,
        (Style::Debug, true) => render::scientific(&mut buf, digits, exp, false)?,
        (Style::Debug, false) => render::positional(&mut buf, digits, exp, 1)?,
        (Style::Display, _) => render::positional(&mut buf, digits, exp, 0)?,
    }
    f.pad_integral(!neg, "", buf.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn examples() {
        assert_eq!(format!("{}", F16(0x0001)), "0.00000006");
        assert_eq!(format!("{:?}", F16(0x0001)), "6e-8");
        assert_eq!(format!("{:e}", F16(0x7bff)), "6.55e4");
        assert_eq!(format!("{}", F16(0x7bff)), "65500");
        assert_eq!(format!("{:?}", F16(0x3c00)), "1.0");
        assert_eq!(format!("{:?}", F16(0x8000)), "-0.0");
        assert_eq!(format!("{}", F16(0x8000)), "-0");
        assert_eq!(format!("{:?}", F16(0x068e)), "0.0001");
        assert_eq!(format!("{:?}", F16(0x068d)), "9.996e-5");
        assert_eq!(format!("{:+08}", F16(0x3c00)), "+0000001");
        assert_eq!(format!("{:>6}", F16(0xbc00)), "    -1");
        assert_eq!(format!("{:.3}", F16(0x3555)), "0.333");
        assert_eq!(format!("{}", F16(0x7c00)), "inf");
        assert_eq!(format!("{}", F16(0x7e00)), "NaN");
        assert_eq!(format!("{}", BF16(0x0001)), "0.00000000000000000000000000000000000000009");
        assert_eq!(format!("{:?}", BF16(0x5a0e)), "1e16");
        assert_eq!(format!("{}", E4M3(0x7e)), "450");
        assert_eq!(format!("{}", E4M3(0x7f)), "NaN");
        assert_eq!(format!("{}", E5M2(0x7b)), "60000");
        assert_eq!(F16::from_f32(0.1).to_bits(), 0x2e66);
    }
}
