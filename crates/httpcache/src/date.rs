//! HTTP-date ([RFC 9110 §5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7))
//! as a cache reads it ([RFC 9111 §4.2](https://www.rfc-editor.org/rfc/rfc9111#section-4.2)):
//! the three forms, matched case-insensitively, `GMT` the only zone, a real
//! calendar date, and the RFC 850 two-digit year read relative to the
//! cache's clock (more than 50 years ahead → the previous century).

use crate::js::days_from_civil;

const MONTHS: [&[u8; 3]; 12] = [b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov", b"dec"];
const DAY3: [&[u8]; 7] = [b"mon", b"tue", b"wed", b"thu", b"fri", b"sat", b"sun"];
const DAYL: [&[u8]; 7] = [b"monday", b"tuesday", b"wednesday", b"thursday", b"friday", b"saturday", b"sunday"];

fn month(b: &[u8]) -> Option<i64> {
    MONTHS.iter().position(|m| m.as_slice() == b).map(|i| i as i64 + 1)
}

fn num(b: &[u8]) -> Option<i64> {
    if b.is_empty() || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(b.iter().fold(0i64, |a, &c| a * 10 + (c - b'0') as i64))
}

fn time(b: &[u8]) -> Option<i64> {
    // hour ":" minute ":" second, 00:00:00 – 23:59:60
    if b.len() != 8 || b[2] != b':' || b[5] != b':' {
        return None;
    }
    let (h, m, s) = (num(&b[0..2])?, num(&b[3..5])?, num(&b[6..8])?);
    if h > 23 || m > 59 || s > 60 {
        return None;
    }
    Some(h * 3600 + m * 60 + s)
}

fn days_in(y: i64, m: i64) -> i64 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

fn instant(y: i64, m: i64, d: i64, t: i64) -> Option<i64> {
    if d < 1 || d > days_in(y, m) {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400 + t)
}

/// Parses an HTTP-date into Unix seconds. `now` (Unix seconds, the cache's
/// clock) places an RFC 850 two-digit year. Leading and trailing white space
/// is ignored; anything else that is not one of the three forms is `None`.
pub fn parse(value: &str, now: i64) -> Option<i64> {
    let lower = value.trim_matches([' ', '\t']).to_ascii_lowercase();
    let b = lower.as_bytes();
    // IMF-fixdate: Sun, 06 Nov 1994 08:49:37 GMT
    if b.len() == 29 && b[3] == b',' && b[4] == b' ' && b[7] == b' ' && b[11] == b' ' && b[16] == b' ' && b[25] == b' ' {
        if !DAY3.contains(&&b[0..3]) || &b[26..29] != b"gmt" {
            return None;
        }
        return instant(num(&b[12..16])?, month(&b[8..11])?, num(&b[5..7])?, time(&b[17..25])?);
    }
    // asctime: Sun Nov  6 08:49:37 1994
    if b.len() == 24 && b[3] == b' ' && b[7] == b' ' && b[10] == b' ' && b[19] == b' ' {
        if !DAY3.contains(&&b[0..3]) {
            return None;
        }
        let day = if b[8] == b' ' { num(&b[9..10])? } else { num(&b[8..10])? };
        return instant(num(&b[20..24])?, month(&b[4..7])?, day, time(&b[11..19])?);
    }
    // RFC 850: Sunday, 06-Nov-94 08:49:37 GMT
    let comma = b.iter().position(|&c| c == b',')?;
    if !DAYL.contains(&&b[..comma]) {
        return None;
    }
    let r = &b[comma..];
    if r.len() != 24 || r[1] != b' ' || r[4] != b'-' || r[8] != b'-' || r[11] != b' ' || r[20] != b' ' || &r[21..24] != b"gmt" {
        return None;
    }
    let yy = num(&r[9..11])?;
    let (mo, d, t) = (month(&r[5..8])?, num(&r[2..4])?, time(&r[12..20])?);
    // RFC 9110 §5.6.7: a two-digit year that appears to be more than 50
    // years in the future is the most recent past year with those digits.
    let limit = civil(now.div_euclid(86_400)).0 + 50;
    let y = limit - (limit - yy).rem_euclid(100);
    instant(y, mo, d, t)
}

/// (year, month, day) of a day count since 1970-01-01 (Howard Hinnant).
pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Formats Unix seconds as an IMF-fixdate.
pub fn format(t: i64) -> alloc::string::String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    let (y, m, d) = civil(days);
    const DN: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    alloc::format!(
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        DN[days.rem_euclid(7) as usize],
        d,
        MN[(m - 1) as usize],
        y,
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_767_225_600; // 2026-01-01

    #[test]
    fn forms() {
        assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 GMT", NOW), Some(784111777));
        assert_eq!(parse("sun, 06 nov 1994 08:49:37 gmt", NOW), Some(784111777));
        assert_eq!(parse("Sunday, 06-Nov-94 08:49:37 GMT", NOW), Some(784111777));
        assert_eq!(parse("Sun Nov  6 08:49:37 1994", NOW), Some(784111777));
        assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 UTC", NOW), None);
        assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 +0000", NOW), None);
        assert_eq!(parse("Sun, 6 Nov 1994 08:49:37 GMT", NOW), None);
        assert_eq!(parse("Sun, 31 Feb 1994 08:49:37 GMT", NOW), None);
        assert_eq!(parse("0", NOW), None);
        assert_eq!(parse("", NOW), None);
        assert_eq!(format(784111777), "Sun, 06 Nov 1994 08:49:37 GMT");
        assert_eq!(format(NOW), "Thu, 01 Jan 2026 00:00:00 GMT");
    }

    #[test]
    fn rfc850_years() {
        let y = |yy: &str| parse(&alloc::format!("Thursday, 01-Jan-{yy} 00:00:00 GMT"), NOW).map(|t| format(t)[12..16].parse::<i64>().unwrap());
        assert_eq!(y("26"), Some(2026));
        assert_eq!(y("76"), Some(2076)); // 50 years ahead: not "more than 50"
        assert_eq!(y("77"), Some(1977));
        assert_eq!(y("94"), Some(1994));
        assert_eq!(y("49"), Some(2049));
        assert_eq!(y("50"), Some(2050));
    }
}
