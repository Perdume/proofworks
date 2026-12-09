//! Zero-dependency HTTP-date parsing and formatting
//! ([RFC 9110 §5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)).
//!
//! HTTP dates (`Date`, `Expires`, `Last-Modified`, `If-Modified-Since`, …) come
//! in three forms: the preferred **IMF-fixdate** (`Sun, 06 Nov 1994 08:49:37
//! GMT`), the obsolete **RFC 850** form (`Sunday, 06-Nov-94 08:49:37 GMT`), and
//! the C **asctime** form (`Sun Nov  6 08:49:37 1994`). [`parse`] reads all
//! three into a Unix timestamp; [`format`] writes the preferred form, which is
//! what a server should always send.
//!
//! Parsing is strict and matches Go `net/http.ParseTime`: the only accepted
//! zone is `GMT`, fields have their fixed widths, the calendar date must be
//! real (Gregorian leap years), and an RFC 850 two-digit year pivots at 69
//! (`00..68` → `2000..2068`, `69..99` → `1969..1999`). The weekday name must be
//! valid but need not match the date.
//!
//! The crate is `#![no_std]`, forbids non-memory-safe code, and has zero
//! external dependencies.
//!
//! # Example
//! ```
//! use httpdate::{parse, format};
//! assert_eq!(parse("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777));
//! assert_eq!(parse("Sunday, 06-Nov-94 08:49:37 GMT"), Some(784111777));
//! assert_eq!(parse("Sun Nov  6 08:49:37 1994"), Some(784111777));
//! assert_eq!(format(784111777), "Sun, 06 Nov 1994 08:49:37 GMT");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use core::fmt::Write as _;

const DOW3: [&[u8; 3]; 7] = [b"Sun", b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat"];
const DOW_LONG: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];
const MON: [&[u8; 3]; 12] = [
    b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct", b"Nov", b"Dec",
];

fn is_dow3(s: &[u8]) -> bool {
    DOW3.iter().any(|d| d.as_slice() == s)
}

fn month_num(s: &[u8]) -> Option<i64> {
    MON.iter().position(|m| m.as_slice() == s).map(|i| i as i64 + 1)
}

fn d2(b: &[u8]) -> Option<i64> {
    if b.len() == 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit() {
        Some(((b[0] - b'0') * 10 + (b[1] - b'0')) as i64)
    } else {
        None
    }
}

fn d4(b: &[u8]) -> Option<i64> {
    if b.len() == 4 && b.iter().all(|c| c.is_ascii_digit()) {
        Some(b.iter().fold(0i64, |a, &c| a * 10 + (c - b'0') as i64))
    } else {
        None
    }
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// days since 1970-01-01 for a proleptic-Gregorian date (Howard Hinnant).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m, d)
}

fn assemble(y: i64, mo: i64, d: i64, hh: i64, mm: i64, ss: i64) -> Option<i64> {
    if !(0..=9999).contains(&y) || !(1..=12).contains(&mo) {
        return None;
    }
    if d < 1 || d > days_in_month(y, mo) {
        return None;
    }
    if hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86400 + hh * 3600 + mm * 60 + ss)
}

fn time3(b: &[u8]) -> Option<(i64, i64, i64)> {
    // "HH:MM:SS"
    if b.len() != 8 || b[2] != b':' || b[5] != b':' {
        return None;
    }
    Some((d2(&b[0..2])?, d2(&b[3..5])?, d2(&b[6..8])?))
}

fn parse_imf(b: &[u8]) -> Option<i64> {
    // "Dow, DD Mon YYYY HH:MM:SS GMT" (length 29)
    if b.len() != 29 {
        return None;
    }
    if !is_dow3(&b[0..3]) || &b[3..5] != b", " || b[7] != b' ' || b[11] != b' ' || b[16] != b' ' {
        return None;
    }
    if &b[25..29] != b" GMT" {
        return None;
    }
    let d = d2(&b[5..7])?;
    let mo = month_num(&b[8..11])?;
    let y = d4(&b[12..16])?;
    let (hh, mm, ss) = time3(&b[17..25])?;
    assemble(y, mo, d, hh, mm, ss)
}

fn parse_rfc850(b: &[u8]) -> Option<i64> {
    // "Weekday, DD-Mon-YY HH:MM:SS GMT"
    let comma = b.iter().position(|&c| c == b',')?;
    let name = core::str::from_utf8(&b[..comma]).ok()?;
    if !DOW_LONG.contains(&name) {
        return None;
    }
    let rest = b.get(comma + 1..)?;
    if rest.first() != Some(&b' ') {
        return None;
    }
    let r = &rest[1..];
    // "DD-Mon-YY HH:MM:SS GMT" (length 22)
    if r.len() != 22 || r[2] != b'-' || r[6] != b'-' || r[9] != b' ' {
        return None;
    }
    if &r[18..22] != b" GMT" {
        return None;
    }
    let d = d2(&r[0..2])?;
    let mo = month_num(&r[3..6])?;
    let yy = d2(&r[7..9])?;
    let y = if yy <= 68 { 2000 + yy } else { 1900 + yy };
    let (hh, mm, ss) = time3(&r[10..18])?;
    assemble(y, mo, d, hh, mm, ss)
}

fn parse_asctime(b: &[u8]) -> Option<i64> {
    // "Dow Mon _D HH:MM:SS YYYY" — day is 1 or 2 digits with 1 or 2 leading spaces.
    if b.len() < 8 || !is_dow3(&b[0..3]) || b[3] != b' ' {
        return None;
    }
    let mo = month_num(&b[4..7])?;
    if b[7] != b' ' {
        return None;
    }
    let mut i = 8;
    if b.get(i) == Some(&b' ') {
        i += 1; // the "_2" optional leading space
    }
    // 1 or 2 day digits
    let dstart = i;
    while i < b.len() && i < dstart + 2 && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == dstart {
        return None;
    }
    let d = core::str::from_utf8(&b[dstart..i]).ok()?.parse::<i64>().ok()?;
    if b.get(i) != Some(&b' ') {
        return None;
    }
    i += 1;
    let tend = i + 8;
    let (hh, mm, ss) = time3(b.get(i..tend)?)?;
    if b.get(tend) != Some(&b' ') {
        return None;
    }
    let y = d4(b.get(tend + 1..)?)?;
    assemble(y, mo, d, hh, mm, ss)
}

/// Parse an HTTP date (any of the three RFC 9110 formats) into a Unix timestamp
/// (seconds since 1970-01-01T00:00:00 GMT). Returns `None` if it is not a valid
/// HTTP date.
pub fn parse(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    parse_imf(b).or_else(|| parse_rfc850(b)).or_else(|| parse_asctime(b))
}

/// Format a Unix timestamp as the preferred IMF-fixdate form (what servers
/// should send). The timestamp's year must be in `0..=9999`.
pub fn format(unix: i64) -> String {
    let days = unix.div_euclid(86400);
    let secs = unix.rem_euclid(86400);
    let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let (y, mo, d) = civil_from_days(days);
    let dow = ((days.rem_euclid(7)) + 4) % 7; // 1970-01-01 is Thursday
    let mut s = String::with_capacity(29);
    let _ = write!(
        s,
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} GMT",
        core::str::from_utf8(DOW3[dow as usize]).unwrap(),
        d,
        core::str::from_utf8(MON[(mo - 1) as usize]).unwrap(),
        y,
        hh,
        mm,
        ss
    );
    s
}

/// Parse any HTTP-date form and re-emit it as the canonical IMF-fixdate.
pub fn canonical(s: &str) -> Option<String> {
    parse(s).map(format)
}
