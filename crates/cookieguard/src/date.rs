//! Cookie dates: the parsing algorithm of RFC 6265bis §5.1.1 and the
//! IMF-fixdate form (RFC 9110 §5.6.7) that servers should send.
//!
//! Times are seconds since 1970-01-01T00:00:00Z, as `i64`.

use alloc::string::String;

/// A date the §5.1.1 algorithm found, before any cookie age limit applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CookieDate {
    /// Year after the two-digit-year adjustment (1601 or later).
    pub year: i64,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day of the month, 1 to 31 (and valid for the month).
    pub day: u8,
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
    /// Second, 0 to 59.
    pub second: u8,
}

impl CookieDate {
    /// Seconds since the Unix epoch (UTC).
    pub fn unix(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }
}

/// delimiter = %x09 / %x20-2F / %x3B-40 / %x5B-60 / %x7B-7E
#[inline]
fn is_delimiter(b: u8) -> bool {
    matches!(b, 0x09 | 0x20..=0x2F | 0x3B..=0x40 | 0x5B..=0x60 | 0x7B..=0x7E)
}

/// Leading digits of `t`, and their count.
fn leading_digits(t: &[u8]) -> (usize, u32) {
    let mut n = 0;
    let mut v: u32 = 0;
    while n < t.len() && t[n].is_ascii_digit() {
        if n < 9 {
            v = v * 10 + u32::from(t[n] - b'0');
        }
        n += 1;
    }
    (n, v)
}

/// `min*maxDIGIT [ non-digit *OCTET ]`: the token starts with `min` to `max`
/// digits, followed by nothing or by a non-digit.
fn match_digits(t: &[u8], min: usize, max: usize) -> Option<u32> {
    let (n, v) = leading_digits(t);
    (min <= n && n <= max).then_some(v)
}

/// time = hms-time [ non-digit *OCTET ]; hms-time = time-field ":" time-field ":" time-field;
/// time-field = 1*2DIGIT
fn match_time(t: &[u8]) -> Option<(u32, u32, u32)> {
    let (n1, h) = leading_digits(t);
    if !(1..=2).contains(&n1) || t.get(n1) != Some(&b':') {
        return None;
    }
    let t2 = &t[n1 + 1..];
    let (n2, m) = leading_digits(t2);
    if !(1..=2).contains(&n2) || t2.get(n2) != Some(&b':') {
        return None;
    }
    let t3 = &t2[n2 + 1..];
    let (n3, s) = leading_digits(t3);
    if !(1..=2).contains(&n3) {
        return None;
    }
    Some((h, m, s))
}

/// month = ( "jan" / ... / "dec" ) *OCTET, case-insensitive.
fn match_month(t: &[u8]) -> Option<u8> {
    const MONTHS: [&[u8; 3]; 12] =
        [b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov", b"dec"];
    if t.len() < 3 {
        return None;
    }
    MONTHS.iter().position(|m| t[..3].eq_ignore_ascii_case(&m[..])).map(|i| i as u8 + 1)
}

/// Parse a cookie-date with the algorithm of RFC 6265bis §5.1.1.
///
/// Returns `None` where the algorithm says "fail to parse the cookie-date".
pub fn parse(input: &[u8]) -> Option<CookieDate> {
    let mut time = None;
    let mut day = None;
    let mut month = None;
    let mut year = None;
    // Step 1: date-tokens are the maximal runs of non-delimiters.
    for token in input.split(|&b| is_delimiter(b)).filter(|t| !t.is_empty()) {
        // Step 2, in order; the first production that matches takes the token.
        if time.is_none() {
            if let Some(hms) = match_time(token) {
                time = Some(hms);
                continue;
            }
        }
        if day.is_none() {
            if let Some(d) = match_digits(token, 1, 2) {
                day = Some(d);
                continue;
            }
        }
        if month.is_none() {
            if let Some(m) = match_month(token) {
                month = Some(m);
                continue;
            }
        }
        if year.is_none() {
            if let Some(y) = match_digits(token, 2, 4) {
                year = Some(y);
                continue;
            }
        }
    }
    let (hour, minute, second) = time?;
    let (day, month, year) = (day?, month?, year?);
    // Steps 3 and 4.
    let year = match year {
        70..=99 => year + 1900,
        0..=69 => year + 2000,
        y => y,
    };
    // Step 5.
    if !(1..=31).contains(&day) || year < 1601 || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let year = i64::from(year);
    // Step 6: "If no such date exists".
    if day > u32::from(days_in_month(year, month)) {
        return None;
    }
    Some(CookieDate { year, month, day: day as u8, hour: hour as u8, minute: minute as u8, second: second as u8 })
}

/// Parse a cookie-date and return seconds since the Unix epoch.
pub fn parse_unix(input: &[u8]) -> Option<i64> {
    parse(input).map(|d| d.unix())
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days in `month` of `year` (proleptic Gregorian).
pub fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: u8, d: u8) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day number from [`days_from_civil`].
pub fn civil_from_days(z: i64) -> (i64, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Format `unix` as an IMF-fixdate, e.g. `Sun, 06 Nov 1994 08:49:37 GMT`.
///
/// Returns `None` for years outside 1601 to 9999 (sane-cookie-date needs four
/// digits, and the §5.1.1 parser rejects years before 1601).
pub fn imf_fixdate(unix: i64) -> Option<String> {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    if !(1601..=9999).contains(&y) {
        return None;
    }
    let mut s = String::with_capacity(29);
    s.push_str(DAYS[days.rem_euclid(7) as usize]);
    s.push_str(", ");
    push2(&mut s, i64::from(d));
    s.push(' ');
    s.push_str(MONTHS[usize::from(m) - 1]);
    s.push(' ');
    push2(&mut s, y / 100);
    push2(&mut s, y % 100);
    s.push(' ');
    push2(&mut s, secs / 3600);
    s.push(':');
    push2(&mut s, secs / 60 % 60);
    s.push(':');
    push2(&mut s, secs % 60);
    s.push_str(" GMT");
    Some(s)
}

fn push2(s: &mut String, v: i64) {
    s.push(char::from(b'0' + (v / 10) as u8));
    s.push(char::from(b'0' + (v % 10) as u8));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        let d = |s: &str| parse_unix(s.as_bytes());
        assert_eq!(d("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784_111_777));
        assert_eq!(d("Sunday, 06-Nov-94 08:49:37 GMT"), Some(784_111_777));
        assert_eq!(d("Sun Nov  6 08:49:37 1994"), Some(784_111_777));
        // Two-digit years: 70..99 -> 19xx, 0..69 -> 20xx.
        assert_eq!(d("1 Jan 70 00:00:00"), Some(0));
        assert_eq!(d("1 Jan 69 00:00:00"), d("1 Jan 2069 00:00:00"));
        // Every field must be found; out-of-range values fail.
        assert_eq!(d("06 Nov 1994"), None);
        assert_eq!(d("31 Apr 2000 00:00:00"), None);
        assert_eq!(d("29 Feb 2001 00:00:00"), None);
        assert_eq!(d("29 Feb 2000 00:00:00").is_some(), true);
        assert_eq!(d("1 Jan 1600 00:00:00"), None);
        assert_eq!(d("1 Jan 2000 24:00:00"), None);
        // Trailing junk after a production is allowed; a third digit is not.
        assert_eq!(d("1st January 2000 00:00:00z"), d("1 Jan 2000 00:00:00"));
        assert_eq!(d("123 Jan 2000 00:00:00"), None);
    }

    #[test]
    fn civil_roundtrip() {
        for z in -200_000..200_000 {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn fixdate_roundtrip() {
        let mut t = days_from_civil(1601, 1, 1) * 86_400;
        let end = days_from_civil(9999, 12, 31) * 86_400;
        while t < end {
            let s = imf_fixdate(t).unwrap();
            assert_eq!(parse_unix(s.as_bytes()), Some(t), "{s}");
            t += 86_400 * 37 + 3_607;
        }
    }
}
