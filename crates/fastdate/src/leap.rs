//! Leap-year tests by multiplication, from Ben Joffe's "The fastest Is Leap Year
//! functions" (<https://www.benjoffe.com/fast-leap-year>, updated 2025-12-18) and its
//! repository (`benchmarks/leap_tests.cpp`, revision `e35f46b8`).
//!
//! Two shapes cover all of them:
//!
//! * fuzzy century (Joffe, and Drepper-Neri-Schneider version 3 unrolled):
//!   `v = (y + bias) * mul + add mod 2^w`, `cen = v < cut`, `leap = y & (cen ? 15 : 3) == 0`.
//!   "Century" may be over-reported near centuries; that is harmless as long as the
//!   extra years are not leap years or are multiples of 16.
//! * Hüffner: `leap = ((y + bias) * f mod 2^w) & mask <= t`.
//!
//! [`is_leap_fuzzy64`] is the 64-bit fuzzy-century test with the constants from
//! `leap_tests.cpp` (credited there to reddit user `sporule`); the article calls the
//! technique 32-bit only and gives no range for it. `PROOF.md` section 9 proves it
//! correct for every `i64`.

/// `v = (y + bias)*mul + add mod 2^w; cen = v < cut; leap = y & (cen ? 15 : 3) == 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fuzzy {
    pub width: u8,
    pub mul: u64,
    pub bias: u64,
    pub add: u64,
    pub cut: u64,
}

/// `leap = ((y + bias)*f mod 2^w) & mask <= t`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Huffner {
    pub width: u8,
    pub f: u64,
    pub mask: u64,
    pub t: u64,
    pub bias: u64,
}

const fn mask(width: u8) -> u64 {
    if width >= 64 { u64::MAX } else { (1u64 << width) - 1 }
}

/// The century test value `v` (y given as its 64-bit two's-complement pattern).
#[inline(always)]
pub const fn fuzzy_value(k: &Fuzzy, y: u64) -> u64 {
    y.wrapping_add(k.bias).wrapping_mul(k.mul).wrapping_add(k.add) & mask(k.width)
}

#[inline(always)]
pub const fn fuzzy_eval(k: &Fuzzy, y: u64) -> bool {
    let cen = fuzzy_value(k, y) < k.cut;
    y & if cen { 15 } else { 3 } == 0
}

#[inline(always)]
pub const fn huffner_eval(k: &Huffner, y: u64) -> bool {
    (y.wrapping_add(k.bias).wrapping_mul(k.f) & mask(k.width) & k.mask) <= k.t
}

/// `isleap64_benjoffe` from `leap_tests.cpp`: proved for every `i64`.
pub const FUZZY64: Fuzzy = Fuzzy { width: 64, mul: 1_106_804_644_422_573_097, bias: (1u64 << 63) / 100 * 100, add: 0, cut: 737_869_762_948_382_065 };

/// Gregorian leap year for every `i64` (`PROOF.md` section 9).
#[inline(always)]
pub const fn is_leap_fuzzy64(year: i64) -> bool {
    fuzzy_eval(&FUZZY64, year as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_checks() {
        let textbook = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        for y in [-401i64, -400, -100, -4, -1, 0, 1, 4, 100, 400, 1900, 2000, 2024, 2100, i64::MIN, i64::MAX] {
            assert_eq!(is_leap_fuzzy64(y), textbook(y), "{y}");
        }
    }
}
