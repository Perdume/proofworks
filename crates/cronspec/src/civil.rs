//! Proleptic Gregorian calendar arithmetic on plain integers.
//!
//! Times are `i64` seconds. A *local* time is the wall-clock reading of a
//! zone written as if it were UTC (so `local = utc + offset`).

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
pub const fn weekday(days: i64) -> u32 {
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

/// Broken-down civil time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Civil {
    pub const fn from_secs(t: i64) -> Civil {
        let days = t.div_euclid(86_400);
        let sod = t.rem_euclid(86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        Civil { year, month, day, hour: sod / 3600, minute: sod / 60 % 60, second: sod % 60 }
    }

    pub const fn to_secs(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400 + (self.hour * 3600 + self.minute * 60 + self.second) as i64
    }

    pub const fn weekday(&self) -> u32 {
        weekday(days_from_civil(self.year, self.month, self.day))
    }
}

impl core::fmt::Display for Civil {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute, self.second)
    }
}

/// Parse `YYYY-MM-DDTHH:MM[:SS][Z|±HH:MM]` (also with a space instead of `T`).
/// Returns seconds and the explicit offset if one was written.
pub fn parse_datetime(s: &str) -> Option<(i64, Option<i32>)> {
    let b = s.as_bytes();
    let num = |i: usize, n: usize| -> Option<i64> {
        let mut v = 0i64;
        for k in 0..n {
            let c = *b.get(i + k)?;
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + (c - b'0') as i64;
        }
        Some(v)
    };
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    if !matches!(b.get(10), Some(b'T' | b't' | b' ')) || b.get(13) != Some(&b':') {
        return None;
    }
    let (h, mi) = (num(11, 2)?, num(14, 2)?);
    let mut i = 16;
    let mut sec = 0;
    if b.get(i) == Some(&b':') {
        sec = num(17, 2)?;
        i = 19;
    }
    if !(1..=12).contains(&mo) || d < 1 || d > days_in_month(y, mo as u32) as i64 || h > 23 || mi > 59 || sec > 59 {
        return None;
    }
    let local = days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3600 + mi * 60 + sec;
    let off = match b.get(i) {
        None => None,
        Some(b'Z' | b'z') if i + 1 == b.len() => Some(0),
        Some(&c @ (b'+' | b'-')) if i + 6 == b.len() && b[i + 3] == b':' => {
            let v = (num(i + 1, 2)? * 3600 + num(i + 4, 2)? * 60) as i32;
            Some(if c == b'-' { -v } else { v })
        }
        _ => return None,
    };
    Some((local, off))
}

/// `YYYY-MM-DDTHH:MM:SSZ` for a UTC instant.
pub struct Utc(pub i64);

impl core::fmt::Display for Utc {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}Z", Civil::from_secs(self.0))
    }
}

/// `YYYY-MM-DDTHH:MM:SS±HH:MM` for an instant seen at a given offset.
pub struct Offset(pub i64, pub i32);

impl core::fmt::Display for Offset {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let o = self.1;
        let (sign, a) = if o < 0 { ('-', -o) } else { ('+', o) };
        write!(f, "{}{}{:02}:{:02}", Civil::from_secs(self.0 + o as i64), sign, a / 3600, a / 60 % 60)?;
        if a % 60 != 0 {
            write!(f, ":{:02}", a % 60)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn round_trip_400_years() {
        let mut prev = days_from_civil(1999, 12, 31);
        for y in 2000..2400 {
            for m in 1..=12 {
                for d in 1..=days_in_month(y, m) {
                    let z = days_from_civil(y, m, d);
                    assert_eq!(z, prev + 1);
                    assert_eq!(civil_from_days(z), (y, m, d));
                    prev = z;
                }
            }
        }
        assert_eq!(weekday(days_from_civil(2026, 1, 1)), 4); // Thursday
        assert_eq!(weekday(days_from_civil(1970, 1, 1)), 4);
    }

    #[test]
    fn parse_and_print() {
        let (t, o) = parse_datetime("2026-03-08T02:30").unwrap();
        assert_eq!(o, None);
        assert_eq!(Civil::from_secs(t).to_string(), "2026-03-08T02:30:00");
        assert_eq!(parse_datetime("2026-03-08T07:00:00Z").unwrap().1, Some(0));
        assert_eq!(parse_datetime("2026-03-08T07:00:00+05:30").unwrap().1, Some(19_800));
        assert!(parse_datetime("2026-02-29T00:00").is_none());
        assert_eq!(Offset(0, -18_000).to_string(), "1969-12-31T19:00:00-05:00");
    }
}
