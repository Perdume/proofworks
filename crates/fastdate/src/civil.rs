//! Day counts <-> proleptic Gregorian civil dates.
//!
//! `civil_from_days` is Ben Joffe's 64-bit "Julian map" algorithm
//! (<https://benjoffe.com/fast-date-64>, 2025) with the published x64 constants:
//! four 64x64 multiplications, no division instructions. Its author states the
//! range +-1.89e12 years without a proof. This crate proves it: for every day count
//! in `MIN_DAYS..=MAX_DAYS` (1,381,054,434,006,886 days) the result equals the
//! proleptic Gregorian calendar, and both neighbours of that interval are
//! counterexamples, so the published range is exactly the maximal one. The argument
//! is in `PROOF.md`; `fastdate check-cert` re-checks it in a few seconds.
//!
//! `days_from_civil` is the Neri-Schneider style inverse with exact integer
//! division, shifted so that every year of the range is non-negative.

/// First day of the proved range: -1,890,599,303,900-03-01.
pub const MIN_DAYS: i64 = -690_527_216_974_164;
/// Last day of the proved range: +1,890,599,308,000-02-29.
pub const MAX_DAYS: i64 = 690_527_217_032_721;
/// The proved range as civil dates.
pub const MIN_DATE: Date = Date { year: -1_890_599_303_900, month: 3, day: 1 };
pub const MAX_DATE: Date = Date { year: 1_890_599_308_000, month: 2, day: 29 };

/// Days from 0000-03-01 to 1970-01-01.
pub(crate) const EPOCH_FROM_MARCH0: i64 = 719_468;

/// The constants of the algorithm. The production function instantiates
/// [`joffe64_with`] with [`JOFFE64`]; the proof module uses the same function, so
/// the proof is about the code that runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Joffe64Params {
    /// Number of 400-year eras between the reversal point and year 0.
    pub eras: u64,
    /// floor(2^66 / 146097)
    pub c1: u64,
    /// ceil(2^66 / 1461)
    pub c2: u64,
    /// floor(2^64 / 2140)
    pub c3: u64,
    /// Year-fraction scale (days are ~2142 units apart).
    pub ypt_mul: u64,
    /// Below this year-fraction value the date is in Jan/Feb of the next year.
    pub bump_lim: u64,
    pub shift_lo: u64,
    pub shift_hi: u64,
}

/// Joffe's published x64 constants.
pub const JOFFE64: Joffe64Params = Joffe64Params {
    eras: 4_726_498_270,
    c1: 505_054_698_555_331,
    c2: 50_504_432_782_230_121,
    c3: 8_619_973_866_219_416,
    ypt_mul: 782_432,
    bump_lim: 126_464,
    shift_lo: 191_360,
    shift_hi: 977_792,
};

impl Joffe64Params {
    /// Reversal point: `rev = d_shift - days`.
    pub const fn d_shift(&self) -> u64 {
        146_097u64.wrapping_mul(self.eras).wrapping_sub(EPOCH_FROM_MARCH0 as u64 + 1)
    }
    pub const fn y_shift(&self) -> u64 {
        400u64.wrapping_mul(self.eras).wrapping_sub(1)
    }
}

/// Every intermediate value the proof talks about, plus the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    pub rev: u64,
    pub cen: u64,
    /// High 64 bits of `jul * c2` (whole years counted backwards).
    pub hi: u64,
    pub ypt: u64,
    pub year: i64,
    pub month: u8,
    pub day: u8,
}

#[inline(always)]
const fn mul_hi(a: u64, b: u64) -> u64 {
    ((a as u128 * b as u128) >> 64) as u64
}

/// Joffe's algorithm with explicit constants. Never panics; all arithmetic wraps.
/// Correct exactly on `MIN_DAYS..=MAX_DAYS` for [`JOFFE64`] (see `PROOF.md`).
#[inline(always)]
pub const fn joffe64_with(k: &Joffe64Params, days: i64) -> Trace {
    let rev = k.d_shift().wrapping_sub(days as u64);
    let cen = mul_hi(rev, k.c1);
    let jul = rev.wrapping_add(cen).wrapping_sub(cen / 4);
    let num = jul as u128 * k.c2 as u128;
    let hi = (num >> 64) as u64;
    let yrs = k.y_shift().wrapping_sub(hi);
    let low = num as u64;
    let ypt = mul_hi(k.ypt_mul, low);
    let bump = ypt < k.bump_lim;
    let shift = if bump { k.shift_lo } else { k.shift_hi };
    let n = ((yrs % 4) * 512).wrapping_add(shift).wrapping_sub(ypt);
    let d = mul_hi(n % 65_536, k.c3);
    Trace { rev, cen, hi, ypt, year: yrs.wrapping_add(bump as u64) as i64, month: (n / 65_536) as u8, day: d as u8 + 1 }
}

/// Converts days since 1970-01-01 to `(year, month, day)`.
///
/// Proved correct for every `days` in [`MIN_DAYS`]`..=`[`MAX_DAYS`], which contains
/// every `i64` Unix timestamp. Outside that range the result is unspecified (but the
/// function never panics). Use [`Date::from_days`] for a checked version.
#[inline(always)]
pub const fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let t = joffe64_with(&JOFFE64, days);
    (t.year, t.month, t.day)
}

const YEAR_SHIFT: u64 = 1_890_599_308_000; // 400 * 4_726_498_270
const DAY_SHIFT: i64 = 690_527_218_471_659; // makes 1970-01-01 day 0

/// Converts a valid civil date to days since 1970-01-01.
///
/// Exact for every valid date in [`MIN_DATE`]`..=`[`MAX_DATE`] (all integer divisions
/// are exact; see `PROOF.md` section 3). The date itself is not validated: use
/// [`Date::new`] first if it comes from untrusted input.
#[inline(always)]
pub const fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
    let jf = (month <= 2) as u64;
    let y = (year as u64).wrapping_add(YEAR_SHIFT).wrapping_sub(jf);
    let m = month as u64 + 12 * jf; // 3..=14, March-based
    let c = y / 100;
    let ystar = (1461u64.wrapping_mul(y) / 4).wrapping_sub(c).wrapping_add(c / 4);
    let mstar = (979 * m).wrapping_sub(2919) / 32;
    (ystar.wrapping_add(mstar).wrapping_add(day as u64) as i64).wrapping_sub(DAY_SHIFT)
}

/// `days_from_civil` for years 0..=9999 in 32-bit arithmetic (the RFC 3339 range).
/// Checked against [`days_from_civil`] on every valid date of the range in the tests.
#[inline(always)]
pub(crate) const fn days_from_civil_0_9999(year: u32, month: u32, day: u32) -> i64 {
    let jf = (month <= 2) as u32;
    let y = year + 400 - jf; // 399..=10399
    let m = month + 12 * jf; // 3..=14
    let c = y / 100;
    let ystar = 1461 * y / 4 - c + c / 4;
    let mstar = (979 * m - 2919) / 32;
    (ystar + mstar + day) as i64 - 865_566
}

/// Days in a month for years 0..=9999, month 1..=12.
#[inline(always)]
pub(crate) const fn days_in_month_u32(year: u32, month: u32) -> u32 {
    const DIM: [u8; 16] = [0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31, 0, 0, 0];
    let leap = if !year.is_multiple_of(100) { year.is_multiple_of(4) } else { year.is_multiple_of(16) };
    DIM[(month & 15) as usize] as u32 + (month == 2 && leap) as u32
}

/// `true` for Gregorian leap years, every `i64`.
///
/// The 64-bit fuzzy-century test from Joffe's leap-year article repository
/// ([`crate::leap::is_leap_fuzzy64`]): one multiply-add, one compare, one mask.
/// Proved for all 2^64 years by residue classes (`PROOF.md` section 9).
#[inline]
pub const fn is_leap_year(year: i64) -> bool {
    crate::leap::is_leap_fuzzy64(year)
}

/// Number of days in `month` (1..=12) of `year`; 0 for an invalid month.
#[inline]
pub const fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Weekday {
    Monday = 0,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    pub const ALL: [Weekday; 7] =
        [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday, Weekday::Saturday, Weekday::Sunday];
    /// Weekday of a day count (1970-01-01 was a Thursday). Valid for every `i64`:
    /// Joffe's `get_weekday_64e3` ([`crate::dow::weekday_index`]), proved for all
    /// 2^64 inputs (`PROOF.md` section 6).
    #[inline]
    pub const fn from_days(days: i64) -> Weekday {
        // 8 entries so the 3-bit index needs no bounds check; index 7 never occurs.
        const BY_INDEX: [Weekday; 8] =
            [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday, Weekday::Saturday, Weekday::Sunday, Weekday::Sunday];
        BY_INDEX[crate::dow::weekday_index(days) as usize]
    }
    /// Monday = 0 .. Sunday = 6.
    #[inline]
    pub const fn index(self) -> u8 {
        self as u8
    }
    /// "Mon", "Tue", ...
    pub const fn short_name(self) -> &'static str {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][self as usize]
    }
    /// "Monday", "Tuesday", ...
    pub const fn long_name(self) -> &'static str {
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][self as usize]
    }
}

/// A validated proleptic Gregorian date in [`MIN_DATE`]`..=`[`MAX_DATE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i64,
    month: u8,
    day: u8,
}

impl Date {
    /// Validates the date and the range. `None` for Feb 30, month 13, etc.
    #[inline]
    pub const fn new(year: i64, month: u8, day: u8) -> Option<Date> {
        if month == 0 || month > 12 || day == 0 || day > days_in_month(year, month) {
            return None;
        }
        let d = Date { year, month, day };
        if d.lt(&MIN_DATE) || MAX_DATE.lt(&d) {
            return None;
        }
        Some(d)
    }
    /// For callers that already validated a date of years 0..=9999.
    #[inline(always)]
    pub(crate) const fn from_valid(year: i64, month: u8, day: u8) -> Date {
        Date { year, month, day }
    }
    const fn lt(&self, o: &Date) -> bool {
        self.year < o.year || (self.year == o.year && (self.month < o.month || (self.month == o.month && self.day < o.day)))
    }
    /// Checked conversion from days since 1970-01-01.
    #[inline]
    pub const fn from_days(days: i64) -> Option<Date> {
        if days < MIN_DAYS || days > MAX_DAYS {
            return None;
        }
        let (year, month, day) = civil_from_days(days);
        Some(Date { year, month, day })
    }
    /// Days since 1970-01-01.
    #[inline]
    pub const fn to_days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }
    #[inline]
    pub const fn year(self) -> i64 {
        self.year
    }
    #[inline]
    pub const fn month(self) -> u8 {
        self.month
    }
    #[inline]
    pub const fn day(self) -> u8 {
        self.day
    }
    #[inline]
    pub const fn weekday(self) -> Weekday {
        Weekday::from_days(self.to_days())
    }
    /// Day of the year, 1..=366.
    #[inline]
    pub const fn ordinal(self) -> u16 {
        (self.to_days() - days_from_civil(self.year, 1, 1) + 1) as u16
    }
    /// Checked ordinal date `(year, day of year, leap)` of a day count since
    /// 1970-01-01, `None` outside `MIN_DAYS..=MAX_DAYS` (the range of [`Date`]).
    ///
    /// Runs [`crate::ordinal::ordinal_from_days`] on its proved range. That range has
    /// the same length as `MIN_DAYS..=MAX_DAYS` but starts on January 1 of a year
    /// `= 0 (mod 400)`, so it ends 36,584 days before `MAX_DAYS`; those last days go
    /// through [`civil_from_days`] instead.
    #[inline]
    pub const fn ordinal_from_days(days: i64) -> Option<(i64, u16, bool)> {
        use crate::ordinal::{ORD_MAX_DAYS, ORD_MIN_DAYS};
        if days >= ORD_MIN_DAYS && days <= ORD_MAX_DAYS && days >= MIN_DAYS {
            return Some(crate::ordinal::ordinal_from_days(days));
        }
        if days < MIN_DAYS || days > MAX_DAYS {
            return None;
        }
        let (y, _, _) = civil_from_days(days);
        Some((y, (days - days_from_civil(y, 1, 1) + 1) as u16, is_leap_year(y)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference: walk the calendar one day at a time from 1970-01-01.
    #[test]
    fn walk_400_years_each_way() {
        let (mut y, mut m, mut d) = (1970i64, 1u8, 1u8);
        for days in 0..146_097 * 2 {
            assert_eq!(civil_from_days(days), (y, m, d), "days {days}");
            assert_eq!(days_from_civil(y, m, d), days);
            d += 1;
            if d > days_in_month(y, m) {
                d = 1;
                m += 1;
                if m > 12 {
                    m = 1;
                    y += 1;
                }
            }
        }
        let (mut y, mut m, mut d) = (1970i64, 1u8, 1u8);
        for days in (-146_097 * 2..=0).rev() {
            assert_eq!(civil_from_days(days), (y, m, d), "days {days}");
            assert_eq!(days_from_civil(y, m, d), days);
            if d == 1 {
                if m == 1 {
                    m = 12;
                    y -= 1;
                } else {
                    m -= 1;
                }
                d = days_in_month(y, m);
            } else {
                d -= 1;
            }
        }
    }

    #[test]
    fn range_ends() {
        assert_eq!(civil_from_days(MIN_DAYS), (MIN_DATE.year, MIN_DATE.month, MIN_DATE.day));
        assert_eq!(civil_from_days(MAX_DAYS), (MAX_DATE.year, MAX_DATE.month, MAX_DATE.day));
        assert_eq!(days_from_civil(MIN_DATE.year, 3, 1), MIN_DAYS);
        assert_eq!(days_from_civil(MAX_DATE.year, 2, 29), MAX_DAYS);
        // Both neighbours are wrong: the published range is exactly maximal.
        assert_eq!(civil_from_days(MIN_DAYS - 1), (-1_890_599_303_900, 2, 29)); // not a leap year
        assert!(!is_leap_year(-1_890_599_303_900));
        assert_ne!(civil_from_days(MAX_DAYS + 1), (1_890_599_308_000, 3, 1));
        assert!(Date::from_days(MIN_DAYS - 1).is_none() && Date::from_days(MAX_DAYS + 1).is_none());
        assert_eq!(Date::new(-1_890_599_303_900, 2, 28), None);
        assert_eq!(Date::new(1_890_599_308_000, 3, 1), None);
    }

    #[test]
    fn unix_extremes() {
        for s in [i64::MIN, i64::MAX] {
            let days = s.div_euclid(86_400);
            assert!((MIN_DAYS..=MAX_DAYS).contains(&days));
        }
        assert_eq!(civil_from_days(i64::MAX.div_euclid(86_400)), (292_277_026_596, 12, 4));
        assert_eq!(civil_from_days(i64::MIN.div_euclid(86_400)), (-292_277_022_657, 1, 27));
    }

    #[test]
    fn small_year_kernels_cover_0000_to_9999() {
        let mut n = 0;
        for y in 0..=9999u32 {
            for m in 1..=12u32 {
                assert_eq!(days_in_month_u32(y, m), days_in_month(y as i64, m as u8) as u32);
                for d in 1..=days_in_month_u32(y, m) {
                    assert_eq!(days_from_civil_0_9999(y, m, d), days_from_civil(y as i64, m as u8, d as u8));
                    n += 1;
                }
            }
        }
        assert_eq!(n, 3_652_425);
    }

    #[test]
    fn weekday_and_ordinal() {
        assert_eq!(Weekday::from_days(0), Weekday::Thursday);
        assert_eq!(Date::new(1994, 11, 6).unwrap().weekday(), Weekday::Sunday);
        assert_eq!(Date::new(2000, 12, 31).unwrap().ordinal(), 366);
        assert_eq!(Weekday::from_days(i64::MIN).index(), (i64::MIN as i128 + 3).rem_euclid(7) as u8);
        assert_eq!(Weekday::from_days(i64::MAX).index(), (i64::MAX as i128 + 3).rem_euclid(7) as u8);
        let textbook = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        for y in [-2000i64, -400, -100, 0, 1900, 2000, 2023, 2024, 2100, i64::MIN, i64::MAX] {
            assert_eq!(is_leap_year(y), textbook(y), "{y}");
        }
        // around zero and at both ends of i64 (PROOF.md section 9 covers the rest)
        for y in (-1_000_000..=1_000_000).chain(i64::MIN..=i64::MIN + 1_000_000).chain(i64::MAX - 1_000_000..=i64::MAX) {
            assert_eq!(is_leap_year(y), textbook(y), "{y}");
        }
        assert_eq!(Date::ordinal_from_days(10_957 + 59), Some((2000, 60, true)));
        assert_eq!(Date::ordinal_from_days(MAX_DAYS + 1), None);
        assert_eq!(Date::ordinal_from_days(MIN_DAYS - 1), None);
        // both ends of the Date range, across the end of the ordinal algorithm's range
        let ord_ref = |days: i64| {
            let (y, _, _) = civil_from_days(days);
            (y, (days - days_from_civil(y, 1, 1) + 1) as u16, is_leap_year(y))
        };
        assert_eq!(crate::ordinal::ORD_MAX_DAYS, MAX_DAYS - 36_584);
        for days in (MAX_DAYS - 40_000..=MAX_DAYS).chain(MIN_DAYS..MIN_DAYS + 40_000) {
            assert_eq!(Date::ordinal_from_days(days), Some(ord_ref(days)), "{days}");
        }
        assert_eq!(Date::ordinal_from_days(MIN_DAYS), Some((-1_890_599_303_900, 60, false))); // March 1
        assert_eq!(Date::ordinal_from_days(MAX_DAYS), Some((1_890_599_308_000, 60, true))); // February 29
    }
}
