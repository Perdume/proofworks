//! Day counts -> ordinal dates (year, day of year, leap flag), after Ben Joffe's
//! "Faster Ordinal Date Algorithms" (<https://www.benjoffe.com/fast-ordinal-date>,
//! draft of 2026-01-03, repository revision `e35f46b8`).
//!
//! The draft gives a 32-bit version with a stated range and no stated verification;
//! its repository also has a 64-bit version (`ordinal_benjoffe_fast64.hpp`) that takes
//! an `int32_t` day number, with a "Todo: tweak below for balanced range around
//! zero". [`ordinal64_with`] is that 64-bit algorithm with an `i64` input. Its exact
//! range is proved in `PROOF.md` section 8 for the published constants
//! ([`ORDINAL64_PUBLISHED`], `ERAS = 5e9`) and for the balanced shift this crate
//! uses ([`ORDINAL64`]): every day count in [`ORD_MIN_DAYS`]`..=`[`ORD_MAX_DAYS`],
//! which contains every `i64` Unix timestamp.

/// Constants of the 64-bit ordinal algorithm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ordinal64Params {
    /// 400-year eras added before the conversion.
    pub eras: u64,
    /// floor(2^66 / 146097)
    pub cen_mul: u64,
    /// ceil(2^66 / 1461)
    pub jul_mul: u64,
    /// floor(2^64 * 365 / 36525)
    pub cen_cut: u64,
}

impl Ordinal64Params {
    /// `day = days + d_shift` counts days from 0000-01-01 minus `eras` eras.
    pub const fn d_shift(&self) -> u64 {
        146_097u64.wrapping_mul(self.eras).wrapping_add(719_162 + 366)
    }
    pub const fn y_shift(&self) -> u64 {
        400u64.wrapping_mul(self.eras)
    }
}

/// Joffe's constants as published in `ordinal_benjoffe_fast64.hpp`.
pub const ORDINAL64_PUBLISHED: Ordinal64Params =
    Ordinal64Params { eras: 5_000_000_000, cen_mul: 505_054_698_555_331, jul_mul: 50_504_432_782_230_121, cen_cut: 184_341_179_655_139_940 };

/// The same algorithm with `eras` chosen so that the proved range is centred on
/// 1970 (`PROOF.md` section 8.4).
pub const ORDINAL64: Ordinal64Params = Ordinal64Params { eras: 4_726_498_260, ..ORDINAL64_PUBLISHED };

/// First day of the proved range of [`ordinal_from_days`].
pub const ORD_MIN_DAYS: i64 = -690_527_217_010_748;
/// Last day of the proved range of [`ordinal_from_days`].
pub const ORD_MAX_DAYS: i64 = 690_527_216_996_137;

/// Every intermediate value of the 64-bit ordinal algorithm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrdTrace {
    pub day: u64,
    pub cen: u64,
    /// Low 64 bits of `day * cen_mul` (century part).
    pub cpt: u64,
    pub ijy: bool,
    /// High 64 bits of `jul * jul_mul` (years since the shifted epoch).
    pub yrs: u64,
    /// Low 64 bits of `jul * jul_mul` (year part).
    pub ypt: u64,
    pub year: i64,
    pub ordinal: u16,
    pub leap: bool,
}

/// Joffe's 64-bit ordinal algorithm with explicit constants; all arithmetic wraps.
#[inline(always)]
pub const fn ordinal64_with(k: &Ordinal64Params, days: i64) -> OrdTrace {
    let day = (days as u64).wrapping_add(k.d_shift());
    let c_n = day as u128 * k.cen_mul as u128;
    let cen = (c_n >> 64) as u64;
    let cpt = c_n as u64;
    let ijy = cen.is_multiple_of(4) || cpt > k.cen_cut;
    let jul = day.wrapping_sub(cen / 4).wrapping_add(cen);
    let y_n = jul as u128 * k.jul_mul as u128;
    let yrs = (y_n >> 64) as u64;
    let ypt = y_n as u64;
    let year = yrs.wrapping_sub(k.y_shift()) as i64;
    let ordinal = ((ypt as u128 * 1461) >> 66) as u16 + ijy as u16;
    let leap = yrs.is_multiple_of(4) && ijy;
    OrdTrace { day, cen, cpt, ijy, yrs, ypt, year, ordinal, leap }
}

/// `(year, day of year 1..=366, leap year)` of a day count since 1970-01-01.
///
/// Proved for every `days` in [`ORD_MIN_DAYS`]`..=`[`ORD_MAX_DAYS`]; outside it the
/// result is unspecified (the function never panics).
#[inline(always)]
pub const fn ordinal_from_days(days: i64) -> (i64, u16, bool) {
    let t = ordinal64_with(&ORDINAL64, days);
    (t.year, t.ordinal, t.leap)
}

/// Joffe's "Fast Month & Day from Year/Ordinal/Leap", x86 constants (`SCALE = 2`):
/// `(month, day)` of day `ordinal` (1..=365, or 1..=366 when `leap`). Checked on all
/// 731 valid inputs for both `SCALE`s (`fastdate series`). This is the repository
/// version (`benjoffe_ordinal_alternative.hpp`: `ordinal <= 59 + leap`); the article's
/// pseudo-code has `ordinal < 59 + leap`, which returns February 30 for the last day of February
/// (`PROOF.md` section 7, `FINDINGS.md`).
#[inline(always)]
pub const fn month_day_from_ordinal(ordinal: u16, leap: bool) -> (u8, u8) {
    month_day_scaled(ordinal as u32, leap, 2)
}

/// The same with an explicit `SCALE` (1 on ARM, 2 elsewhere in the article).
/// [`month_day_article`] is the article's text, kept for the record.
#[inline(always)]
pub const fn month_day_scaled(ordinal: u32, leap: bool, scale: u32) -> (u8, u8) {
    let step = 1071 * scale;
    let divisor = scale << 15;
    let shift0 = divisor - 439 * scale;
    let shift1 = shift0 + step;
    let shift2 = shift1 + step;
    let shift = if ordinal <= 59 + leap as u32 {
        shift0
    } else if leap {
        shift1
    } else {
        shift2
    };
    let num = ordinal * step + shift;
    ((num / divisor) as u8, ((num % divisor) / step + 1) as u8)
}

/// The article's pseudo-code as printed (`ordinal < 59 + leap`): wrong for
/// ordinal 59 of a common year and ordinal 60 of a leap year.
pub const fn month_day_article(ordinal: u32, leap: bool, scale: u32) -> (u8, u8) {
    let step = 1071 * scale;
    let divisor = scale << 15;
    let shift0 = divisor - 439 * scale;
    let shift1 = shift0 + step;
    let shift2 = shift1 + step;
    let shift = if ordinal < 59 + leap as u32 {
        shift0
    } else if leap {
        shift1
    } else {
        shift2
    };
    let num = ordinal * step + shift;
    ((num / divisor) as u8, ((num % divisor) / step + 1) as u8)
}

/// Joffe's 32-bit ordinal algorithm (`ordinal_benjoffe_fast32.hpp`), `i32` input.
/// Its stated range is -869,850,215..=869,848,022; see `PROOF.md` section 7.
#[inline(always)]
pub const fn ordinal32(days: i32) -> (i32, u32, bool) {
    const ERAS: u32 = 5949;
    const D_SHIFT: u32 = 146_097 * ERAS + 719_162 + 366;
    const Y_SHIFT: u32 = 400 * ERAS;
    const CEN_MUL: u32 = ((4u64 << 47) / 146_097) as u32;
    const JUL_MUL: u32 = ((4u64 << 40) / 1461 + 1) as u32;
    const CEN_CUT: u32 = ((365u64 << 32) / 36_525) as u32;
    let day = (days as u32).wrapping_add(D_SHIFT);
    let c_n = (day as u64 * CEN_MUL as u64) >> 15;
    let cen = (c_n >> 32) as u32;
    let cpt = c_n as u32;
    let ijy = cen.is_multiple_of(4) || cpt > CEN_CUT;
    let jul = day.wrapping_sub(cen / 4).wrapping_add(cen);
    let y_n = (jul as u64 * JUL_MUL as u64) >> 8;
    let yrs = (y_n >> 32) as u32;
    let ypt = y_n as u32;
    let year = yrs.wrapping_sub(Y_SHIFT) as i32;
    let ordinal = ((ypt as u64 * 1461) >> 34) as u32 + ijy as u32;
    let leap = yrs.is_multiple_of(4) & ijy;
    (year, ordinal, leap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_checks() {
        assert_eq!(ordinal_from_days(0), (1970, 1, false));
        assert_eq!(ordinal_from_days(-1), (1969, 365, false));
        assert_eq!(ordinal_from_days(10_957 + 365), (2000, 366, true));
        assert_eq!(ordinal32(0), (1970, 1, false));
        assert_eq!(month_day_from_ordinal(60, true), (2, 29));
        assert_eq!(month_day_from_ordinal(60, false), (3, 1));
        assert_eq!(month_day_scaled(366, true, 1), (12, 31));
        assert_eq!(month_day_article(60, true, 2), (2, 30));
        assert_eq!(month_day_article(59, false, 2), (2, 30));
    }
}
