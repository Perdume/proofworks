//! Proleptic Gregorian calendar arithmetic for the timestamp models.

use alloc::format;
use alloc::string::String;

pub(crate) const NANOS_PER_DAY: u64 = 86_400 * 1_000_000_000;

pub(crate) fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub(crate) fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        _ => 28,
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1..=12).
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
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

/// A UTC instant from a total of nanoseconds since the epoch.
pub(crate) fn from_nanos(total: i128) -> (i64, u64) {
    let day = NANOS_PER_DAY as i128;
    let days = total.div_euclid(day);
    let rem = total.rem_euclid(day);
    (days as i64, rem as u64)
}

pub(crate) fn format_date(y: i64, m: u32, d: u32) -> String {
    if (0..=9999).contains(&y) { format!("{y:04}-{m:02}-{d:02}") } else { format!("{y:+07}-{m:02}-{d:02}") }
}

/// `YYYY-MM-DDTHH:MM:SS[.fraction]Z`, fraction without trailing zeros.
pub(crate) fn format_time(days: i64, nanos: u64) -> String {
    let (y, m, d) = civil_from_days(days);
    let secs = nanos / 1_000_000_000;
    let frac = nanos % 1_000_000_000;
    let mut s = format!("{}T{:02}:{:02}:{:02}", format_date(y, m, d), secs / 3600, secs / 60 % 60, secs % 60);
    if frac != 0 {
        let f = format!("{frac:09}");
        s.push('.');
        s.push_str(f.trim_end_matches('0'));
    }
    s.push('Z');
    s
}

/// A local wall-clock time minus a UTC offset in seconds, as an instant.
pub(crate) fn instant(y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32, nanos: u64, offset_secs: i64) -> (i64, u64) {
    let days = days_from_civil(y, m, d);
    let local = days as i128 * NANOS_PER_DAY as i128 + ((hh as i128 * 3600 + mm as i128 * 60 + ss as i128) * 1_000_000_000) + nanos as i128;
    from_nanos(local - offset_secs as i128 * 1_000_000_000)
}

pub(crate) fn num(s: &str) -> u32 {
    s.bytes().fold(0u32, |a, b| a.saturating_mul(10).saturating_add((b - b'0') as u32))
}

/// The parts of a YAML 1.1 timestamp (yaml.org/type/timestamp.html), as the
/// Python, Java and JavaScript readers' constructor patterns capture them:
/// `YYYY-M?M-D?D` then optionally `[Tt]` or blanks, `H?H:MM:SS`, `.fraction`,
/// blanks, and `Z` or `[-+]H?H(:MM)?`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Stamp<'a> {
    pub year: &'a str,
    pub month: &'a str,
    pub day: &'a str,
    /// Set when a time follows.
    pub hour: Option<&'a str>,
    pub minute: &'a str,
    pub second: &'a str,
    pub fraction: Option<&'a str>,
    /// `Z`, or the sign, hours and minutes of an offset.
    pub tz_z: bool,
    pub tz: Option<(char, &'a str, Option<&'a str>)>,
    /// What separated date and time: `T`, `t` or blanks.
    pub sep: char,
}

fn take_digits(s: &str, min: usize, max: usize) -> Option<(&str, &str)> {
    let n = s.bytes().take(max).take_while(|b| b.is_ascii_digit()).count();
    if n < min { None } else { Some((&s[..n], &s[n..])) }
}

/// Match the constructor pattern; `strict_date` requires two-digit month and
/// day when no time follows (the resolvers' first alternative), `two_digit`
/// requires them always.
pub(crate) fn parse_stamp(s: &str, tz_colon_minutes_optional: bool) -> Option<Stamp<'_>> {
    let (year, r) = take_digits(s, 4, 4)?;
    let r = r.strip_prefix('-')?;
    let (month, r) = take_digits(r, 1, 2)?;
    let r = r.strip_prefix('-')?;
    let (day, r) = take_digits(r, 1, 2)?;
    let mut st = Stamp { year, month, day, ..Default::default() };
    if r.is_empty() {
        return Some(st);
    }
    let r = if let Some(x) = r.strip_prefix(['T', 't']) {
        st.sep = r.as_bytes()[0] as char;
        x
    } else {
        let t = r.trim_start_matches([' ', '\t']);
        if t.len() == r.len() {
            return None;
        }
        st.sep = ' ';
        t
    };
    let (hour, r) = take_digits(r, 1, 2)?;
    let r = r.strip_prefix(':')?;
    let (minute, r) = take_digits(r, 2, 2)?;
    let r = r.strip_prefix(':')?;
    let (second, mut r) = take_digits(r, 2, 2)?;
    st.hour = Some(hour);
    st.minute = minute;
    st.second = second;
    if let Some(x) = r.strip_prefix('.') {
        let n = x.bytes().take_while(|b| b.is_ascii_digit()).count();
        st.fraction = Some(&x[..n]);
        r = &x[n..];
    }
    if r.is_empty() {
        return Some(st);
    }
    let t = r.trim_start_matches([' ', '\t']);
    if t == "Z" {
        st.tz_z = true;
        return Some(st);
    }
    let sign = t.chars().next()?;
    if sign != '+' && sign != '-' {
        return None;
    }
    let (h, r) = take_digits(&t[1..], 1, 2)?;
    if r.is_empty() {
        st.tz = Some((sign, h, None));
        return Some(st);
    }
    let r = r.strip_prefix(':')?;
    if r.is_empty() && tz_colon_minutes_optional {
        st.tz = Some((sign, h, None));
        return Some(st);
    }
    let (m, r) = take_digits(r, 2, 2)?;
    if !r.is_empty() {
        return None;
    }
    st.tz = Some((sign, h, Some(m)));
    Some(st)
}
