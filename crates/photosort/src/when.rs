//! Wall-clock date and time: parsing the forms cameras, phones and video
//! containers write (EXIF `YYYY:MM:DD HH:MM:SS`, ISO 8601 with or without an
//! offset), and conversion to and from Unix seconds (proleptic Gregorian, no
//! leap seconds, the same arithmetic as `date -u`).

use std::fmt;

/// A calendar date and time of day, without a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime {
    /// Year, 1800..=2999.
    pub year: u16,
    /// Month, 1..=12.
    pub month: u8,
    /// Day of the month, 1..=31 (checked against the month).
    pub day: u8,
    /// Hour, 0..=23.
    pub hour: u8,
    /// Minute, 0..=59.
    pub minute: u8,
    /// Second, 0..=59 (a leap second 60 is read as 59).
    pub second: u8,
}

/// Years outside this range are treated as unset (cameras with a flat clock
/// battery write 0000 or 1970; 1800 still covers scans of old prints that a
/// person dated by hand).
pub const YEARS: core::ops::RangeInclusive<u16> = 1800..=2999;

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days in `month` of `year`.
pub fn month_days(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(year as i64) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The civil date of a day count since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl DateTime {
    /// A checked date and time; `None` when a field is out of range.
    pub fn new(
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
    ) -> Option<DateTime> {
        let second = if second == 60 { 59 } else { second };
        if !YEARS.contains(&year)
            || !(1..=12).contains(&month)
            || day == 0
            || day > month_days(year, month)
            || hour > 23
            || minute > 59
            || second > 59
        {
            return None;
        }
        Some(DateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// Seconds since 1970-01-01 00:00:00, reading this wall time as UTC.
    pub fn to_unix(self) -> i64 {
        days_from_civil(self.year as i64, self.month as i64, self.day as i64) * 86400
            + self.hour as i64 * 3600
            + self.minute as i64 * 60
            + self.second as i64
    }

    /// The UTC wall time of Unix seconds; `None` outside [`YEARS`].
    pub fn from_unix(secs: i64) -> Option<DateTime> {
        let (y, m, d) = civil_from_days(secs.div_euclid(86400));
        let s = secs.rem_euclid(86400);
        if y < *YEARS.start() as i64 || y > *YEARS.end() as i64 {
            return None;
        }
        DateTime::new(
            y as u16,
            m as u8,
            d as u8,
            (s / 3600) as u8,
            (s % 3600 / 60) as u8,
            (s % 60) as u8,
        )
    }

    /// This wall time moved by `minutes`.
    pub fn plus_minutes(self, minutes: i64) -> Option<DateTime> {
        DateTime::from_unix(self.to_unix() + minutes * 60)
    }

    /// EXIF form: `YYYY:MM:DD HH:MM:SS` (also `-` or `/` between date parts,
    /// `T` between date and time, and a missing `:SS`); trailing NUL bytes and
    /// spaces are ignored. All-zero, blank or out-of-range values give `None`.
    pub fn parse_exif(s: &[u8]) -> Option<DateTime> {
        let s = trim(s);
        if s.len() < 16 {
            return None;
        }
        let num = |a: usize, n: usize| -> Option<u32> {
            let b = s.get(a..a + n)?;
            let mut v = 0u32;
            for &c in b {
                if !c.is_ascii_digit() {
                    return None;
                }
                v = v * 10 + (c - b'0') as u32;
            }
            Some(v)
        };
        let dsep = |c: u8| matches!(c, b':' | b'-' | b'/' | b'.');
        if !dsep(s[4]) || s[7] != s[4] || !matches!(s[10], b' ' | b'T') || s[13] != b':' {
            return None;
        }
        let sec = match s.len() {
            16 => 0,
            n if n >= 19 && s[16] == b':' => num(17, 2)?,
            _ => return None,
        };
        DateTime::new(
            num(0, 4)? as u16,
            num(5, 2)? as u8,
            num(8, 2)? as u8,
            num(11, 2)? as u8,
            num(14, 2)? as u8,
            sec as u8,
        )
    }

    /// `YYYY-MM-DD HH:MM:SS`, the form shown to people and used in JSON.
    pub fn display(self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// Parse [`DateTime::display`]'s form back.
    pub fn parse_display(s: &str) -> Option<DateTime> {
        let b = s.as_bytes();
        if b.len() != 19 || b[4] != b'-' || b[10] != b' ' {
            return None;
        }
        DateTime::parse_exif(b)
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}

fn trim(mut s: &[u8]) -> &[u8] {
    while let Some((&l, rest)) = s.split_last() {
        if l == 0 || l == b' ' {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&f, rest)) = s.split_first() {
        if f == b' ' {
            s = rest;
        } else {
            break;
        }
    }
    s
}

/// An EXIF offset (`+09:00`, `-05:30`; also `+0900`, `Z`) in minutes east of
/// UTC. Blank or `   :  ` values and offsets beyond ±14:00 give `None`.
pub fn parse_offset(s: &[u8]) -> Option<i16> {
    let s = trim(s);
    if s == b"Z" {
        return Some(0);
    }
    let sign = match s.first()? {
        b'+' => 1i16,
        b'-' => -1,
        _ => return None,
    };
    let d: Vec<u8> = s[1..].iter().copied().filter(|c| *c != b':').collect();
    let digits = match (s.len(), d.len()) {
        (6, 4) if s[3] == b':' => d,
        (5, 4) => d,
        (3, 2) => [d[0], d[1], b'0', b'0'].to_vec(),
        _ => return None,
    };
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let h = ((digits[0] - b'0') * 10 + digits[1] - b'0') as i16;
    let m = ((digits[2] - b'0') * 10 + digits[3] - b'0') as i16;
    if m > 59 || h * 60 + m > 14 * 60 {
        return None;
    }
    Some(sign * (h * 60 + m))
}

/// EXIF SubSecTime digits as milliseconds (`5` = 500, `12` = 120, `1234` = 123).
pub fn parse_subsec(s: &[u8]) -> Option<u16> {
    let s = trim(s);
    if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut ms = 0u16;
    for i in 0..3 {
        ms = ms * 10 + s.get(i).map_or(0, |c| (c - b'0') as u16);
    }
    Some(ms)
}

/// ISO 8601 / RFC 3339 date-time as written by QuickTime (`com.apple.quicktime.creationdate`,
/// `©day`) and XMP: `YYYY-MM-DDTHH:MM[:SS[.fff]][Z|±HH:MM|±HHMM]`, also with
/// a space for `T`. A date without a time gives `None`.
pub fn parse_iso(s: &[u8]) -> Option<(DateTime, Option<u16>, Option<i16>)> {
    let s = trim(s);
    if s.len() < 16 || s[4] != b'-' || s[7] != b'-' {
        return None;
    }
    let dt = DateTime::parse_exif(
        &s[..if s.len() >= 19 && s[16] == b':' {
            19
        } else {
            16
        }],
    )?;
    let mut i = if s.len() >= 19 && s[16] == b':' {
        19
    } else {
        16
    };
    let mut ms = None;
    if s.get(i) == Some(&b'.') || s.get(i) == Some(&b',') {
        let start = i + 1;
        let mut j = start;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        ms = parse_subsec(&s[start..j]);
        i = j;
    }
    let rest = &s[i..];
    let off = if rest.is_empty() {
        None
    } else {
        Some(parse_offset(rest)?)
    };
    Some((dt, ms, off))
}

/// `+09:00` form of an offset in minutes.
pub fn offset_text(min: i16) -> String {
    let a = min.unsigned_abs();
    format!(
        "{}{:02}:{:02}",
        if min < 0 { '-' } else { '+' },
        a / 60,
        a % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exif_forms() {
        let d = DateTime::parse_exif(b"2026:03:02 14:30:15\0").unwrap();
        assert_eq!(d.display(), "2026-03-02 14:30:15");
        assert_eq!(DateTime::parse_exif(b"2026-03-02 14:30:15").unwrap(), d);
        assert_eq!(DateTime::parse_exif(b"2026:03:02T14:30:15").unwrap(), d);
        assert_eq!(DateTime::parse_exif(b"2026:03:02 14:30").unwrap().second, 0);
        for bad in [
            &b"0000:00:00 00:00:00"[..],
            b"                   ",
            b"2026:02:29 10:00:00",
            b"2026:13:01 10:00:00",
            b"2026:03:02 24:00:00",
            b"2026:03:02 14:30:1",
            b"2026:03-02 14:30:15",
            b"1700:01:01 00:00:00",
        ] {
            assert_eq!(
                DateTime::parse_exif(bad),
                None,
                "{:?}",
                core::str::from_utf8(bad)
            );
        }
        assert!(DateTime::parse_exif(b"2024:02:29 10:00:00").is_some());
        assert_eq!(
            DateTime::parse_exif(b"2016:12:31 23:59:60").unwrap().second,
            59
        );
    }

    #[test]
    fn unix_round_trip() {
        for s in [
            -5_000_000_000i64,
            -1,
            0,
            1,
            951_782_400,
            1_772_461_815,
            4_102_444_800,
        ] {
            let d = DateTime::from_unix(s).unwrap();
            assert_eq!(d.to_unix(), s);
        }
        assert_eq!(
            DateTime::from_unix(1_772_461_815).unwrap().display(),
            "2026-03-02 14:30:15"
        );
        assert_eq!(
            DateTime::from_unix(0).unwrap().display(),
            "1970-01-01 00:00:00"
        );
        // every day of 1800..3000 round-trips through the civil conversion
        let mut z = days_from_civil(1800, 1, 1);
        for y in 1800..3000i64 {
            for m in 1..=12i64 {
                for d in 1..=month_days(y as u16, m as u8) as i64 {
                    assert_eq!(days_from_civil(y, m, d), z);
                    assert_eq!(civil_from_days(z), (y, m, d));
                    z += 1;
                }
            }
        }
    }

    #[test]
    fn offsets_and_subseconds() {
        assert_eq!(parse_offset(b"+09:00"), Some(540));
        assert_eq!(parse_offset(b"-05:30\0"), Some(-330));
        assert_eq!(parse_offset(b"+0900"), Some(540));
        assert_eq!(parse_offset(b"Z"), Some(0));
        assert_eq!(parse_offset(b"+15:00"), None);
        assert_eq!(parse_offset(b"   :  "), None);
        assert_eq!(parse_offset(b""), None);
        assert_eq!(offset_text(-330), "-05:30");
        assert_eq!(parse_subsec(b"5"), Some(500));
        assert_eq!(parse_subsec(b"12\0"), Some(120));
        assert_eq!(parse_subsec(b"1234"), Some(123));
        assert_eq!(parse_subsec(b"  "), None);
    }

    #[test]
    fn iso_forms() {
        let (d, ms, off) = parse_iso(b"2026-03-02T14:31:00+0900").unwrap();
        assert_eq!(
            (d.display().as_str(), ms, off),
            ("2026-03-02 14:31:00", None, Some(540))
        );
        let (_, ms, off) = parse_iso(b"2026-03-02T05:31:00.25Z").unwrap();
        assert_eq!((ms, off), (Some(250), Some(0)));
        assert_eq!(parse_iso(b"2026-03-02 14:31").unwrap().0.second, 0);
        assert_eq!(parse_iso(b"2026-03-02"), None);
        assert_eq!(parse_iso(b"2026"), None);
        assert_eq!(parse_iso(b"2026-03-02T14:31:00 junk"), None);
    }
}
