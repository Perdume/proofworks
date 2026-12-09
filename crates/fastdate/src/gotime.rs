//! A step-for-step transcription of the date conversions in Go's `time` package
//! (go1.24.0 through go1.27.5; the arithmetic has not changed in that span).
//!
//! The Go source is pinned in `research/fastdate/gotime/upstream/` (excerpts cut by
//! `extract.py`, SHA-256 checked), and the constants below are the ones that script
//! reads out of it (`upstream/constants.txt`; the test `constants_match_go_source`
//! compares them). Every operation keeps Go's integer width and wraps the way Go
//! wraps: `uint64`, `uint32` and `int` (64-bit) arithmetic, `bits.Mul32`, and the
//! conversions between them. Nothing here is meant to be fast or idiomatic; it is
//! the object of the proof in `PROOF.md` section 11 (`fastdate check-gotime`,
//! `proofs/gotime.cert`), and `research/fastdate/gotime/harness` runs the real Go
//! code on the same inputs to compare.
//!
//! Go names in brackets: `absDays` is a day count since the "absolute zero" March 1,
//! -292277022400; `absSeconds` the corresponding second count; `Time.ext` holds
//! seconds since January 1, year 1 (the "internal" epoch).

/// The arithmetic constants of the Go code, named as in `upstream/constants.txt`.
/// A struct (not `const`s) so that the mutation test can change one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoConsts {
    pub absolute_years: u64,
    pub march_thru_december: u32,
    /// `century = d / 146097` in `absDays.split`.
    pub split_div: u64,
    /// `cd := uint32(d%146097) | 3` in `absDays.split`.
    pub split_mod: u64,
    /// `bits.Mul32(2939745, cd)`.
    pub cyear_mul: u32,
    /// `lo / 2939745 / 4`.
    pub ayday_div: u32,
    /// `d := 2141*uint32(ayday) + 197913` in `absYday.split`.
    pub amonth_mul: u32,
    pub amonth_add: u32,
    /// `d >> 16`.
    pub amonth_shift: u32,
    /// `(d&0xFFFF)/2141`.
    pub mday_div: u32,
    /// `(979*amonth - 2919) >> 5` in `dateToAbsDays`.
    pub ayday_from_amonth_mul: u32,
    pub ayday_from_amonth_sub: u32,
    pub ayday_from_amonth_shift: u32,
    /// `1461 * cyear / 4`.
    pub cday_mul: u32,
    /// `146097 * century / 4`.
    pub centurydays_mul: u64,
    /// `int(ayday) + (1 + 31 + 28)` in `absYday.yday`.
    pub yday_offset: i64,
    /// `(uint64(days) + uint64(Wednesday)) % 7`.
    pub weekday_mod: u64,
    /// `unixToInternal = (1969*365 + 1969/4 - 1969/100 + 1969/400) * secondsPerDay`.
    pub unix_to_internal_years: i64,
}

/// The constants of go1.24.0 .. go1.27.5.
pub const GO: GoConsts = GoConsts {
    absolute_years: 292_277_022_400,
    march_thru_december: 306,
    split_div: 146_097,
    split_mod: 146_097,
    cyear_mul: 2_939_745,
    ayday_div: 2_939_745,
    amonth_mul: 2141,
    amonth_add: 197_913,
    amonth_shift: 16,
    mday_div: 2141,
    ayday_from_amonth_mul: 979,
    ayday_from_amonth_sub: 2919,
    ayday_from_amonth_shift: 5,
    cday_mul: 1461,
    centurydays_mul: 146_097,
    yday_offset: 60,
    weekday_mod: 7,
    unix_to_internal_years: 1969,
};

pub const SECONDS_PER_DAY: i64 = 86_400;
/// `Wednesday` in Go's `Weekday` enumeration (Sunday = 0).
pub const WEDNESDAY: u64 = 3;
pub const THURSDAY: i64 = 4;

impl GoConsts {
    /// `internalToAbsolute = (absoluteYears*365.2425 + marchThruDecember) * secondsPerDay`.
    /// Go evaluates the untyped constant exactly; it is an integer because
    /// `absoluteYears` is a multiple of 400 (otherwise the Go code does not compile).
    pub const fn internal_to_absolute(&self) -> i64 {
        ((self.absolute_years / 400 * 146_097 + self.march_thru_december as u64) as i64) * SECONDS_PER_DAY
    }
    /// `unixToInternal`.
    pub const fn unix_to_internal(&self) -> i64 {
        let y = self.unix_to_internal_years;
        (y * 365 + y / 4 - y / 100 + y / 400) * SECONDS_PER_DAY
    }
    /// `unixToAbsolute = unixToInternal + internalToAbsolute`.
    pub const fn unix_to_absolute(&self) -> i64 {
        self.unix_to_internal() + self.internal_to_absolute()
    }
    /// `absoluteToUnix = -unixToAbsolute`.
    pub const fn absolute_to_unix(&self) -> i64 {
        -self.unix_to_absolute()
    }
}

/// `absDays.split`: (century, cyear, ayday).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    pub century: u64,
    pub cyear: i64,
    pub ayday: i64,
    /// The intermediate `cd` (for the proof's invariant).
    pub cd: u32,
}

/// `func (days absDays) split() (century absCentury, cyear absCyear, ayday absYday)`.
pub fn split(c: &GoConsts, days: u64) -> Split {
    let d = 4u64.wrapping_mul(days).wrapping_add(3);
    let century = d / c.split_div;
    let cd = ((d % c.split_mod) as u32) | 3;
    // hi, lo := bits.Mul32(2939745, cd)
    let prod = c.cyear_mul as u64 * cd as u64;
    let (hi, lo) = ((prod >> 32) as u32, prod as u32);
    Split { century, cyear: hi as i64, ayday: (lo / c.ayday_div / 4) as i64, cd }
}

/// `func (ayday absYday) split() (m absMonth, mday int)`: (amonth 3..=14, day 1..).
pub fn ayday_split(c: &GoConsts, ayday: i64) -> (i64, i64) {
    let d = c.amonth_mul.wrapping_mul(ayday as u32).wrapping_add(c.amonth_add);
    ((d >> c.amonth_shift) as i64, 1 + ((d & 0xFFFF) / c.mday_div) as i64)
}

/// `func (ayday absYday) janFeb() absJanFeb`.
pub fn jan_feb(c: &GoConsts, ayday: i64) -> i64 {
    (ayday >= c.march_thru_december as i64) as i64
}

/// `func (century absCentury) leap(cyear absCyear) absLeap`.
pub fn leap(century: u64, cyear: i64) -> i64 {
    let y4ok = (cyear % 4 == 0) as i64;
    let y100ok = (cyear != 0) as i64;
    let y400ok = century.is_multiple_of(4) as i64;
    y4ok & (y100ok | y400ok)
}

/// `func (century absCentury) year(cyear absCyear, janFeb absJanFeb) int`.
pub fn year(c: &GoConsts, century: u64, cyear: i64, jf: i64) -> i64 {
    (century.wrapping_mul(100).wrapping_sub(c.absolute_years) as i64).wrapping_add(cyear).wrapping_add(jf)
}

/// `func (ayday absYday) yday(janFeb absJanFeb, leap absLeap) int`.
pub fn yday(c: &GoConsts, ayday: i64, jf: i64, lp: i64) -> i64 {
    ayday + c.yday_offset + (lp & !jf) - 365 * jf
}

/// `func (days absDays) date() (year int, month Month, day int)`.
pub fn date(c: &GoConsts, days: u64) -> (i64, i64, i64) {
    let s = split(c, days);
    let (amonth, day) = ayday_split(c, s.ayday);
    let jf = jan_feb(c, s.ayday);
    (year(c, s.century, s.cyear, jf), amonth - jf * 12, day)
}

/// `func (days absDays) yearYday() (year, yday int)`.
pub fn year_yday(c: &GoConsts, days: u64) -> (i64, i64) {
    let s = split(c, days);
    let jf = jan_feb(c, s.ayday);
    (year(c, s.century, s.cyear, jf), yday(c, s.ayday, jf, leap(s.century, s.cyear)))
}

/// `func (days absDays) weekday() Weekday` (Sunday = 0).
pub fn weekday(c: &GoConsts, days: u64) -> i64 {
    (days.wrapping_add(WEDNESDAY) % c.weekday_mod) as i64
}

/// The day arithmetic of `func (t Time) ISOWeek() (year, week int)`.
pub fn iso_week(c: &GoConsts, days: u64) -> (i64, i64) {
    let wd = weekday(c, days.wrapping_sub(1));
    let thu = days.wrapping_add((THURSDAY - (wd + 1)) as u64);
    let (y, yd) = year_yday(c, thu);
    (y, (yd - 1) / 7 + 1)
}

/// `func dateToAbsDays(year int64, month Month, day int) absDays`.
pub fn date_to_abs_days(c: &GoConsts, year: i64, month: i64, day: i64) -> u64 {
    let mut amonth = month as u32;
    let jf = (amonth < 3) as u32;
    amonth = amonth.wrapping_add(12 * jf);
    let y = (year as u64).wrapping_sub(jf as u64).wrapping_add(c.absolute_years);
    let ayday = c.ayday_from_amonth_mul.wrapping_mul(amonth).wrapping_sub(c.ayday_from_amonth_sub) >> c.ayday_from_amonth_shift;
    let century = y / 100;
    let cyear = (y % 100) as u32;
    let cday = c.cday_mul.wrapping_mul(cyear) / 4;
    let centurydays = c.centurydays_mul.wrapping_mul(century) / 4;
    centurydays.wrapping_add(((cday.wrapping_add(ayday) as i64).wrapping_add(day).wrapping_sub(1)) as u64)
}

/// A `time.Time` without a monotonic reading: `ext` is seconds since January 1,
/// year 1 (`wall` holds only the nanoseconds), and the location is reduced to a
/// fixed offset (`None` is `time.UTC`, which adds no offset at all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoTime {
    pub ext: i64,
    pub nsec: i32,
    pub offset: Option<i64>,
}

/// `func norm(hi, lo, base int) (nhi, nlo int)`.
pub fn norm(hi: i64, lo: i64, base: i64) -> (i64, i64) {
    let (mut hi, mut lo) = (hi, lo);
    if lo < 0 {
        let n = (lo.wrapping_neg().wrapping_sub(1)) / base + 1;
        hi = hi.wrapping_sub(n);
        lo = lo.wrapping_add(n.wrapping_mul(base));
    }
    if lo >= base {
        let n = lo / base;
        hi = hi.wrapping_add(n);
        lo = lo.wrapping_sub(n.wrapping_mul(base));
    }
    (hi, lo)
}

impl GoTime {
    /// `time.Unix(sec, nsec)` followed by `.In(loc)`.
    pub fn unix(c: &GoConsts, sec: i64, nsec: i64, offset: Option<i64>) -> GoTime {
        let (mut sec, mut nsec) = (sec, nsec);
        if !(0..1_000_000_000).contains(&nsec) {
            let n = nsec / 1_000_000_000;
            sec = sec.wrapping_add(n);
            nsec -= n * 1_000_000_000;
            if nsec < 0 {
                nsec += 1_000_000_000;
                sec = sec.wrapping_sub(1);
            }
        }
        // unixTime: Time{uint64(nsec), sec + unixToInternal, Local}
        GoTime { ext: sec.wrapping_add(c.unix_to_internal()), nsec: nsec as i32, offset }
    }

    /// `time.Date(year, month, day, hour, min, sec, nsec, loc)` for a fixed-offset
    /// location (or `time.UTC` when `offset` is `None`).
    #[allow(clippy::too_many_arguments)]
    pub fn date(c: &GoConsts, year: i64, month: i64, day: i64, hour: i64, min: i64, sec: i64, nsec: i64, offset: Option<i64>) -> GoTime {
        let (year, m) = norm(year, month.wrapping_sub(1), 12);
        let month = m + 1;
        let (sec, nsec) = norm(sec, nsec, 1_000_000_000);
        let (min, sec) = norm(min, sec, 60);
        let (hour, min) = norm(hour, min, 60);
        let (day, hour) = norm(day, hour, 24);
        let mut unix = (date_to_abs_days(c, year, month, day) as i64)
            .wrapping_mul(SECONDS_PER_DAY)
            .wrapping_add(hour.wrapping_mul(3600).wrapping_add(min.wrapping_mul(60)).wrapping_add(sec))
            .wrapping_add(c.absolute_to_unix());
        // A fixed zone's lookup returns its one offset for every instant.
        let off = offset.unwrap_or(0);
        if off != 0 {
            unix = unix.wrapping_sub(off);
        }
        GoTime::unix(c, unix, nsec, offset)
    }

    /// `t.Unix()`.
    pub fn unix_sec(&self, c: &GoConsts) -> i64 {
        self.ext.wrapping_sub(c.unix_to_internal())
    }

    /// `t.absSec()`.
    pub fn abs_sec(&self, c: &GoConsts) -> u64 {
        let mut sec = self.unix_sec(c);
        if let Some(o) = self.offset {
            sec = sec.wrapping_add(o);
        }
        sec.wrapping_add(c.unix_to_absolute()) as u64
    }

    /// `absSeconds.days()`.
    pub fn abs_days(&self, c: &GoConsts) -> u64 {
        self.abs_sec(c) / SECONDS_PER_DAY as u64
    }

    /// `t.Date()`.
    pub fn ymd(&self, c: &GoConsts) -> (i64, i64, i64) {
        date(c, self.abs_days(c))
    }

    /// `t.YearDay()`.
    pub fn year_day(&self, c: &GoConsts) -> i64 {
        year_yday(c, self.abs_days(c)).1
    }

    /// `t.Weekday()`.
    pub fn weekday(&self, c: &GoConsts) -> i64 {
        weekday(c, self.abs_days(c))
    }

    /// `t.ISOWeek()`.
    pub fn iso_week(&self, c: &GoConsts) -> (i64, i64) {
        iso_week(c, self.abs_days(c))
    }

    /// `t.Clock()`.
    pub fn clock(&self, c: &GoConsts) -> (i64, i64, i64) {
        let sec = (self.abs_sec(c) % SECONDS_PER_DAY as u64) as i64;
        (sec / 3600, sec % 3600 / 60, sec % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constants compiled in here are the ones `extract.py` read out of the Go source.
    #[test]
    fn constants_match_go_source() {
        let text = include_str!("../../../research/fastdate/gotime/upstream/constants.txt");
        let want = [
            ("absolute_years", GO.absolute_years as i64),
            ("march_thru_december", GO.march_thru_december as i64),
            ("split_div", GO.split_div as i64),
            ("split_mod", GO.split_mod as i64),
            ("cyear_mul", GO.cyear_mul as i64),
            ("ayday_div", GO.ayday_div as i64),
            ("amonth_mul", GO.amonth_mul as i64),
            ("amonth_add", GO.amonth_add as i64),
            ("amonth_shift", GO.amonth_shift as i64),
            ("mday_div", GO.mday_div as i64),
            ("ayday_from_amonth_mul", GO.ayday_from_amonth_mul as i64),
            ("ayday_from_amonth_sub", GO.ayday_from_amonth_sub as i64),
            ("ayday_from_amonth_shift", GO.ayday_from_amonth_shift as i64),
            ("cday_mul", GO.cday_mul as i64),
            ("centurydays_mul", GO.centurydays_mul as i64),
            ("yday_offset", GO.yday_offset),
            ("weekday_mod", GO.weekday_mod as i64),
            ("unix_to_internal_years", GO.unix_to_internal_years),
        ];
        let mut n = 0;
        for line in text.lines() {
            let (k, v) = line.split_once(" = ").expect("key = value");
            let v: i64 = v.parse().expect("integer");
            let w = want.iter().find(|w| w.0 == k).unwrap_or_else(|| panic!("constant {k} not transcribed"));
            assert_eq!(w.1, v, "{k}");
            n += 1;
        }
        assert_eq!(n, want.len());
    }

    #[test]
    fn known_values() {
        let c = &GO;
        assert_eq!(c.unix_to_internal(), 62_135_596_800);
        assert_eq!(c.internal_to_absolute(), 9_223_371_966_606_163_200);
        assert_eq!(c.unix_to_absolute(), 9_223_372_028_741_760_000);
        // 1970-01-01 is a Thursday, day 1 of the year.
        let t = GoTime::unix(c, 0, 0, None);
        assert_eq!(t.ymd(c), (1970, 1, 1));
        assert_eq!(t.weekday(c), 4);
        assert_eq!(t.year_day(c), 1);
        assert_eq!(t.iso_week(c), (1970, 1));
        let t = GoTime::date(c, 2000, 2, 29, 12, 34, 56, 0, None);
        assert_eq!(t.unix_sec(c), 951_827_696);
        assert_eq!(t.ymd(c), (2000, 2, 29));
        assert_eq!(t.clock(c), (12, 34, 56));
        // the absolute zero is March 1, -292277022400
        assert_eq!(date(c, 0), (-292_277_022_400, 3, 1));
    }
}
