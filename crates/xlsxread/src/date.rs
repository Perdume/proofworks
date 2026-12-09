//! Excel serial day numbers and calendar dates.
//!
//! The 1900 system counts 1900-01-01 as day 1 and, copying Lotus 1-2-3, also has a
//! 1900-02-29 (day 60) that never was; day 0 shows as 1900-01-00. From day 61
//! (1900-03-01) on, serials are days since 1899-12-30. The 1904 system (old Mac Excel,
//! `<workbookPr date1904="1"/>`) counts days since 1904-01-01 with no gap.

use alloc::format;
use alloc::string::String;

/// Largest serial Excel shows as a date in the 1900 system: 9999-12-31.
pub const MAX_SERIAL_1900: f64 = 2_958_465.0;
/// Largest serial in the 1904 system: 9999-12-31.
pub const MAX_SERIAL_1904: f64 = 2_957_003.0;

/// Days from 1970-01-01 to a proleptic Gregorian date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date `z` days after 1970-01-01.
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Whether `serial` (whole or fractional) is a date Excel can show: 0 up to 9999-12-31.
pub fn in_range(serial: f64, date1904: bool) -> bool {
    let max = if date1904 { MAX_SERIAL_1904 } else { MAX_SERIAL_1900 };
    serial.is_finite() && serial >= 0.0 && serial < max + 1.0
}

/// The calendar date of whole day `day` as Excel shows it: (year, month, day of month,
/// weekday with 0 = Sunday). Day 0 of the 1900 system is (1900, 1, 0) and day 60 is
/// (1900, 2, 29); weekdays before 1900-03-01 are Excel's (it takes 1900-01-01 for a Sunday).
pub fn ymd(day: i64, date1904: bool) -> (i64, u32, u32, u32) {
    if date1904 {
        let (y, m, d) = civil(day + days_from_civil(1904, 1, 1));
        return (y, m, d, ((day + 5).rem_euclid(7)) as u32);
    }
    let wd = ((day + 6).rem_euclid(7)) as u32;
    match day {
        0 => (1900, 1, 0, wd),
        60 => (1900, 2, 29, wd),
        1..=59 => {
            let (y, m, d) = civil(day - 1 + days_from_civil(1900, 1, 1));
            (y, m, d, wd)
        }
        _ => {
            let (y, m, d) = civil(day + days_from_civil(1899, 12, 30));
            (y, m, d, wd)
        }
    }
}

/// Splits a serial into whole days and units of `1 / per_day` of a day, rounded to the
/// nearest unit (so 23:59:59.6 shown to the second is the next day's 00:00:00).
pub fn split(serial: f64, per_day: i64) -> (i64, i64) {
    let units = crate::dec::round(serial * per_day as f64) as i64;
    (units.div_euclid(per_day), units.rem_euclid(per_day))
}

/// ISO 8601 text of a serial: `YYYY-MM-DD`, with `THH:MM:SS` when the time, rounded to
/// the second, is not midnight. `None` outside [`in_range`].
pub fn iso(serial: f64, date1904: bool) -> Option<String> {
    if !in_range(serial, date1904) {
        return None;
    }
    let (day, secs) = split(serial, 86_400);
    let (y, m, d, _) = ymd(day, date1904);
    let date = format!("{y:04}-{m:02}-{d:02}");
    if secs == 0 {
        Some(date)
    } else {
        Some(format!("{date}T{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60))
    }
}

/// Serial of an ISO 8601 date or date-time (`2024-01-15`, `2024-01-15T13:45:00`,
/// `2024-01-15T13:45:00.250Z`, `13:45:00`), as cells of type `d` hold them.
pub fn from_iso(s: &str, date1904: bool) -> Option<f64> {
    let s = s.trim();
    let (date, time) = match s.find('T') {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None if s.contains(':') => ("", Some(s)),
        None => (s, None),
    };
    let mut serial = 0.0;
    if !date.is_empty() {
        let mut it = date.splitn(3, '-');
        let y: i64 = it.next()?.parse().ok()?;
        let m: i64 = it.next()?.parse().ok()?;
        let d: i64 = it.next()?.parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        let z = days_from_civil(y, m, d);
        serial = if date1904 {
            (z - days_from_civil(1904, 1, 1)) as f64
        } else {
            let n = z - days_from_civil(1899, 12, 30);
            if n < 61 { (n - 1) as f64 } else { n as f64 }
        };
        if serial < 0.0 {
            return None;
        }
    }
    if let Some(t) = time {
        let t = t.trim_end_matches('Z');
        let t = match t.find(['+', '-']) {
            Some(i) => &t[..i],
            None => t,
        };
        let mut it = t.splitn(3, ':');
        let h: f64 = it.next()?.parse().ok()?;
        let mi: f64 = it.next().unwrap_or("0").parse().ok()?;
        let se: f64 = it.next().unwrap_or("0").parse().ok()?;
        if !(0.0..24.0).contains(&h) || !(0.0..60.0).contains(&mi) || !(0.0..61.0).contains(&se) {
            return None;
        }
        serial += (h * 3600.0 + mi * 60.0 + se) / 86_400.0;
    }
    Some(serial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials() {
        assert_eq!(iso(0.0, false).unwrap(), "1900-01-00");
        assert_eq!(iso(1.0, false).unwrap(), "1900-01-01");
        assert_eq!(iso(59.0, false).unwrap(), "1900-02-28");
        assert_eq!(iso(60.0, false).unwrap(), "1900-02-29");
        assert_eq!(iso(61.0, false).unwrap(), "1900-03-01");
        assert_eq!(iso(45306.5, false).unwrap(), "2024-01-15T12:00:00");
        assert_eq!(iso(2_958_465.0, false).unwrap(), "9999-12-31");
        assert_eq!(iso(2_958_466.0, false), None);
        assert_eq!(iso(-1.0, false), None);
        assert_eq!(iso(0.0, true).unwrap(), "1904-01-01");
        assert_eq!(iso(43844.0, true).unwrap(), "2024-01-15");
        assert_eq!(iso(0.999_999_9, false).unwrap(), "1900-01-01");
        // weekdays: Excel's 1900-01-01 is a Sunday, 2024-01-15 a Monday
        assert_eq!(ymd(1, false).3, 0);
        assert_eq!(ymd(45306, false).3, 1);
        assert_eq!(ymd(43844, true).3, 1);
        assert_eq!(from_iso("2024-01-15", false), Some(45306.0));
        assert_eq!(from_iso("1900-01-01", false), Some(1.0));
        assert_eq!(from_iso("1900-03-01", false), Some(61.0));
        assert_eq!(from_iso("2024-01-15T12:00:00Z", false), Some(45306.5));
        assert_eq!(from_iso("2024-01-15", true), Some(43844.0));
        assert_eq!(from_iso("06:00", false), Some(0.25));
    }
}
