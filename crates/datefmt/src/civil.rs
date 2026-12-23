//! Proleptic Gregorian calendar arithmetic and the broken-down local time
//! (`Moment`) every formatter reads its fields from.

use alloc::string::String;

use crate::tz::Zone;

/// Days since 1970-01-01 for a civil date (Hinnant's `days_from_civil`).
pub const fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date for days since 1970-01-01.
pub const fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Day of week, Sunday = 0.
pub const fn weekday0(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

pub const fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

pub const fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub const fn days_in_year(y: i64) -> u32 {
    if is_leap(y) { 366 } else { 365 }
}

/// An instant: seconds since the Unix epoch plus nanoseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant {
    pub secs: i64,
    pub nanos: u32,
}

/// Earliest instant `render` accepts: 1583-01-01T00:00:00Z, the first full
/// year of the Gregorian calendar (SimpleDateFormat and ICU switch to the
/// Julian calendar before 1582-10-15).
pub const MIN_SECS: i64 = days_from_civil(1583, 1, 1) * 86_400;
/// Latest instant `render` accepts: 9999-12-31T23:59:59.999999999Z.
pub const MAX_SECS: i64 = days_from_civil(10_000, 1, 1) * 86_400 - 1;

impl Instant {
    pub const fn new(secs: i64, nanos: u32) -> Instant {
        Instant { secs, nanos }
    }

    /// Parse an RFC 3339 timestamp (`2025-12-29T13:05:09.123Z`,
    /// `2025-12-29 13:05:09+09:00`; up to nine fraction digits). A missing
    /// offset is an error: an instant needs one.
    pub fn parse_rfc3339(s: &str) -> Option<Instant> {
        let b = s.as_bytes();
        let num = |r: core::ops::Range<usize>| -> Option<i64> {
            let d = b.get(r)?;
            if d.iter().all(u8::is_ascii_digit) { Some(d.iter().fold(0, |a, &c| a * 10 + (c - b'0') as i64)) } else { None }
        };
        if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
            return None;
        }
        let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
        if !(1..=12).contains(&mo) || d < 1 || d > days_in_month(y, mo as u32) as i64 || h > 23 || mi > 59 || se > 60 {
            return None;
        }
        let mut i = 19;
        let mut nanos: u32 = 0;
        if b.get(i) == Some(&b'.') {
            i += 1;
            let start = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            let n = i - start;
            if n == 0 || n > 9 {
                return None;
            }
            nanos = num(start..i)? as u32 * 10u32.pow(9 - n as u32);
        }
        let off = match b.get(i)? {
            b'Z' | b'z' if i + 1 == b.len() => 0,
            &c @ (b'+' | b'-') if b.len() == i + 6 && b[i + 3] == b':' => {
                let (oh, om) = (num(i + 1..i + 3)?, num(i + 4..i + 6)?);
                if oh > 23 || om > 59 {
                    return None;
                }
                let v = oh * 3600 + om * 60;
                if c == b'-' { -v } else { v }
            }
            _ => return None,
        };
        // A leap second is read as the last second of the minute.
        let se = se.min(59);
        let secs = days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3600 + mi * 60 + se - off;
        Some(Instant { secs, nanos })
    }

    /// RFC 3339 in UTC with as many fraction digits as needed.
    pub fn to_rfc3339(&self) -> String {
        let (y, m, d) = civil_from_days(self.secs.div_euclid(86_400));
        let s = self.secs.rem_euclid(86_400);
        let mut out = alloc::format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", y, m, d, s / 3600, s / 60 % 60, s % 60);
        if self.nanos != 0 {
            let mut f = alloc::format!("{:09}", self.nanos);
            while f.ends_with('0') {
                f.pop();
            }
            out.push('.');
            out.push_str(&f);
        }
        out.push('Z');
        out
    }
}

/// First day of the week and minimal days in the first week, as
/// `java.time.temporal.WeekFields`, `java.util.Calendar` and ICU define them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WeekRule {
    /// 1 = Monday .. 7 = Sunday.
    pub first: u8,
    pub min_days: u8,
}

impl WeekRule {
    /// ISO 8601: weeks start on Monday, week 1 has at least four days.
    pub const ISO: WeekRule = WeekRule { first: 1, min_days: 4 };
    /// United States (and `en` without a region in CLDR's likely-subtags
    /// sense): Sunday, at least one day.
    pub const US: WeekRule = WeekRule { first: 7, min_days: 1 };
}

/// The broken-down local time of an instant in a zone.
#[derive(Clone, Debug)]
pub struct Moment {
    pub secs: i64,
    pub nanos: u32,
    pub offset: i32,
    /// The zone data's daylight-saving flag (Europe/Dublin: winter).
    pub dst: bool,
    /// Daylight saving in the usual sense: the offset is the larger of the
    /// zone's two offsets half a year apart (Europe/Dublin: summer). This is
    /// what Python's `zoneinfo` and PHP put in `tm_isdst`, except that for
    /// Europe/Dublin it depends on how the tz database was built: summer in
    /// the rearguard form, winter in IANA's main form.
    pub summer: bool,
    pub abbr: String,
    pub zone_id: String,
    /// Local days since 1970-01-01.
    pub days: i64,
    pub year: i64,
    pub month: u32,
    pub day: u32,
    /// 1-based day of year.
    pub yday: u32,
    /// ISO weekday, 1 = Monday .. 7 = Sunday.
    pub wday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Moment {
    pub fn new(at: Instant, zone: &Zone) -> Moment {
        let st = zone.state_at(at.secs);
        // The smallest offset within half a year either side is standard time.
        let mut least = st.offset;
        let mut varies = false;
        for k in [-6i64, -4, -2, 2, 4, 6] {
            let o = zone.state_at(at.secs.saturating_add(k * 30 * 86_400)).offset;
            varies |= o != st.offset;
            least = least.min(o);
        }
        let summer = if varies { st.offset > least } else { st.dst };
        let mut m = Moment::at_days(0);
        m.secs = at.secs;
        m.nanos = at.nanos;
        m.dst = st.dst;
        m.summer = summer;
        m.abbr = st.abbr;
        m.zone_id = zone.id().into();
        m.with_offset(st.offset)
    }

    /// The same instant with the local fields recomputed for `offset`
    /// (zone, abbreviation and DST flags kept): for libraries that apply
    /// a different offset than the tz database's, such as .NET rounding
    /// local mean time to whole minutes.
    pub fn with_offset(&self, offset: i32) -> Moment {
        let local = self.secs + offset as i64;
        let days = local.div_euclid(86_400);
        let sod = local.rem_euclid(86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        let w0 = weekday0(days);
        Moment {
            offset,
            days,
            year,
            month,
            day,
            yday: (days - days_from_civil(year, 1, 1)) as u32 + 1,
            wday: if w0 == 0 { 7 } else { w0 },
            hour: sod / 3600,
            minute: sod / 60 % 60,
            second: sod % 60,
            abbr: self.abbr.clone(),
            zone_id: self.zone_id.clone(),
            ..*self
        }
    }

    /// The instant in UTC (offset 0, zone `UTC`, no daylight saving).
    pub fn in_utc(&self) -> Moment {
        let mut m = self.with_offset(0);
        m.dst = false;
        m.summer = false;
        m.abbr = String::from("UTC");
        m.zone_id = String::from("UTC");
        m
    }

    /// Seconds since local midnight.
    pub fn second_of_day(&self) -> u32 {
        self.hour * 3600 + self.minute * 60 + self.second
    }

    /// Day of week counted from the rule's first day, 1..=7.
    pub fn local_wday(&self, r: WeekRule) -> u32 {
        (self.wday as i32 - r.first as i32).rem_euclid(7) as u32 + 1
    }

    /// `WeekFields.weekOfMonth()` / `Calendar.WEEK_OF_MONTH`: 0..=6.
    pub fn week_of_month(&self, r: WeekRule) -> u32 {
        let off = start_of_week_offset(self.day as i32, self.local_wday(r) as i32, r.min_days as i32);
        compute_week(off, self.day as i32) as u32
    }

    /// `(week-based year, week of week-based year)` under rule `r`.
    pub fn week_date(&self, r: WeekRule) -> (i64, u32) {
        let dow = self.local_wday(r) as i32;
        let doy = self.yday as i32;
        let off = start_of_week_offset(doy, dow, r.min_days as i32);
        let week = compute_week(off, doy);
        if week == 0 {
            // The last week of the previous year: recompute from its last day.
            let prev = Moment::at_days(self.days - doy as i64);
            return prev.week_date(r);
        }
        let len = days_in_year(self.year) as i32;
        let new_year_week = compute_week(off, len + r.min_days as i32);
        if week >= new_year_week { (self.year + 1, (week - new_year_week + 1) as u32) } else { (self.year, week as u32) }
    }

    fn at_days(days: i64) -> Moment {
        let (year, month, day) = civil_from_days(days);
        let w0 = weekday0(days);
        Moment {
            secs: days * 86_400,
            nanos: 0,
            offset: 0,
            dst: false,
            summer: false,
            abbr: String::new(),
            zone_id: String::new(),
            days,
            year,
            month,
            day,
            yday: (days - days_from_civil(year, 1, 1)) as u32 + 1,
            wday: if w0 == 0 { 7 } else { w0 },
            hour: 0,
            minute: 0,
            second: 0,
        }
    }

    /// C `%U`: week of the year, weeks start on Sunday, days before the
    /// first Sunday are week 0.
    pub fn week_sunday0(&self) -> u32 {
        let w0 = self.wday % 7; // Sunday = 0
        (self.yday + 6 - w0) / 7
    }

    /// C `%W`: as `%U` with Monday.
    pub fn week_monday0(&self) -> u32 {
        let w0 = (self.wday + 6) % 7; // Monday = 0
        (self.yday + 6 - w0) / 7
    }
}

fn start_of_week_offset(day: i32, dow: i32, min_days: i32) -> i32 {
    let week_start = (day - dow).rem_euclid(7);
    if week_start + 1 > min_days { 7 - week_start } else { -week_start }
}

fn compute_week(offset: i32, day: i32) -> i32 {
    (7 + offset + (day - 1)) / 7
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Moment {
        Moment::new(Instant::parse_rfc3339(s).unwrap(), &Zone::utc())
    }

    #[test]
    fn iso_and_us_weeks() {
        // 2025-12-29 (Monday) is ISO 2026-W01 and US week 1 of 2026.
        assert_eq!(m("2025-12-29T00:00:00Z").week_date(WeekRule::ISO), (2026, 1));
        assert_eq!(m("2025-12-29T00:00:00Z").week_date(WeekRule::US), (2026, 1));
        // 2021-01-01 (Friday) is ISO 2020-W53.
        assert_eq!(m("2021-01-01T00:00:00Z").week_date(WeekRule::ISO), (2020, 53));
        assert_eq!(m("2010-01-03T00:00:00Z").week_date(WeekRule::ISO), (2009, 53));
        assert_eq!(m("2024-12-29T00:00:00Z").week_date(WeekRule::US), (2025, 1));
        assert_eq!(m("2024-12-29T00:00:00Z").week_date(WeekRule::ISO), (2024, 52));
    }

    #[test]
    fn rfc3339() {
        let i = Instant::parse_rfc3339("2025-12-29T13:05:09.123456789Z").unwrap();
        assert_eq!(i, Instant::new(1_767_013_509, 123_456_789));
        assert_eq!(Instant::parse_rfc3339("2025-12-29T22:05:09+09:00").unwrap().secs, 1_767_013_509);
        assert_eq!(i.to_rfc3339(), "2025-12-29T13:05:09.123456789Z");
        assert!(Instant::parse_rfc3339("2025-02-29T00:00:00Z").is_none());
        assert!(Instant::parse_rfc3339("2025-12-29T13:05:09").is_none());
    }
}
