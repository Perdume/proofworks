//! Zero-dependency parser for the email **`Date:`** header
//! ([RFC 5322 §3.3](https://www.rfc-editor.org/rfc/rfc5322#section-3.3), with
//! the obsolete forms of §4.3), matching Python's `email.utils`.
//!
//! The `Date:` field is the one date every mail, MIME part and notification
//! carries, and it is a mess in practice: an optional day-of-week, 2- or
//! 4-digit years, numeric offsets *and* named zones (`GMT`, `EST`, `PDT`, …),
//! the obsolete `DD-Mon-YY` form, times with or without seconds, and trailing
//! comments. [`parse`] reads all of this into a Unix timestamp.
//!
//! The reference implementation is **CPython `email.utils.parsedate_to_datetime`**
//! — what the entire Python mail ecosystem uses, and, unlike Go
//! `net/mail.ParseDate`, faithful to the RFC 5322 §4.3 obsolete-zone table
//! (`EST = -0500`, `MST = -0700`, …). This crate is a faithful port of its
//! algorithm (`email._parseaddr._parsedate_tz` plus the `datetime`
//! range/calendar checks), so it accepts exactly what Python accepts and
//! produces the same instant.
//!
//! Notable, faithfully-reproduced quirks:
//! - **2-digit year pivot is 68/69** (POSIX, *not* RFC 5322 §4.3's 49/50):
//!   `00..=68` → `2000..=2068`, `69..=99` → `1969..=1999`.
//! - **Numeric zones are `±HHMM`**, parsed as an integer and scaled, so `+05`
//!   means five *minutes* and `+0575` is accepted as 6 h 15 min.
//! - **`-0000` (and any unrecognized zone) means "UTC, zone unknown"**: the
//!   instant is UTC but [`parse_tz`] reports `None` for the offset.
//! - The day-of-week, if present, is removed but **not validated**.
//! - The year must be in `1..=9999` and the offset within `±24 h`, else the
//!   date is rejected (Python raises `ValueError`).
//!
//! The crate is `#![no_std]` (+`alloc`), forbids non-memory-safe code, and has
//! zero external dependencies.
//!
//! # Examples
//! ```
//! use maildate::{parse, parse_tz, format};
//! assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 -0700"), Some(1136239445));
//! assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 MST"), Some(1136239445)); // MST = -0700
//! assert_eq!(parse("2 Jan 2006 15:04:05 +0000"), Some(1136214245));     // dow optional
//! assert_eq!(parse("Mon, 2 Jan 06 15:04:05 +0000"), Some(1136214245));  // 2-digit year
//! // -0000: same instant, but the zone is flagged unknown.
//! assert_eq!(parse_tz("1 Jan 2020 00:00:00 -0000"), Some((1577836800, None)));
//! assert_eq!(parse_tz("1 Jan 2020 00:00:00 +0000"), Some((1577836800, Some(0))));
//! assert_eq!(format(1136214245), "Mon, 02 Jan 2006 15:04:05 +0000");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write as _;

const DAYNAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
// Short names (index 0..=11) then long names (12..=23); +1 then wrap >12, so
// both "jan" and "january" map to month 1 — exactly as CPython does.
const MONTHNAMES: [&str; 24] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    "january", "february", "march", "april", "may", "june", "july", "august", "september",
    "october", "november", "december",
];
// CPython email._parseaddr._timezones, as ±HHMM integers.
const TIMEZONES: [(&str, i32); 14] = [
    ("UT", 0), ("UTC", 0), ("GMT", 0), ("Z", 0),
    ("AST", -400), ("ADT", -300),
    ("EST", -500), ("EDT", -400),
    ("CST", -600), ("CDT", -500),
    ("MST", -700), ("MDT", -600),
    ("PST", -800), ("PDT", -700),
];

const DOW3: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MON3: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Parse an RFC 5322 `Date:` value into a Unix timestamp (seconds since the
/// epoch, UTC). Returns `None` for anything Python's
/// `email.utils.parsedate_to_datetime` rejects.
///
/// `-0000` and unrecognized zones are read as UTC; use [`parse_tz`] to tell
/// them from an explicit `+0000`.
pub fn parse(s: &str) -> Option<i64> {
    parse_tz(s).map(|(unix, _)| unix)
}

/// Like [`parse`], but also returns the zone offset in seconds, or `None` when
/// the zone is `-0000` or unrecognized ("UTC, but source zone unknown").
pub fn parse_tz(s: &str) -> Option<(i64, Option<i32>)> {
    let (yy, mm, dd, thh, tmm, tss, tzoffset) = parsedate_tz(s)?;

    // datetime() range + calendar validation.
    if !(1..=9999).contains(&yy) {
        return None;
    }
    if !(1..=12).contains(&mm) {
        return None;
    }
    if dd < 1 || dd > days_in_month(yy, mm) {
        return None;
    }
    if !(0..=23).contains(&thh) || !(0..=59).contains(&tmm) || !(0..=59).contains(&tss) {
        return None;
    }
    // datetime.timezone requires a strictly-less-than-24h offset.
    if let Some(off) = tzoffset {
        if off.abs() >= 86400 {
            return None;
        }
    }

    let days = days_from_civil(yy, mm as i64, dd as i64);
    let civil = days * 86400 + thh as i64 * 3600 + tmm as i64 * 60 + tss as i64;
    let off = tzoffset.unwrap_or(0) as i64;
    Some((civil - off, tzoffset))
}

/// Format a Unix timestamp as the canonical RFC 5322 date-time in UTC, e.g.
/// `"Mon, 02 Jan 2006 15:04:05 +0000"`.
///
/// `parse(&format(t)) == Some(t)` for every instant with a year in `100..=9999`.
/// Below year 100 the 2-digit-year pivot is ambiguous (a formatted `0001`
/// re-parses as `2001`), so the round-trip is guaranteed only from year 100 on,
/// which covers every realistic email date.
pub fn format(unix: i64) -> String {
    let (days, mut secs) = div_mod(unix, 86400);
    let (y, m, d) = civil_from_days(days);
    let hh = secs / 3600;
    secs %= 3600;
    let mm = secs / 60;
    let ss = secs % 60;
    let dow = days_to_dow(days);
    let mut out = String::with_capacity(31);
    let _ = write!(
        out,
        "{}, {:02} {} {:04} {:02}:{:02}:{:02} +0000",
        DOW3[dow], d, MON3[(m - 1) as usize], y, hh, mm, ss
    );
    out
}

/// `parse` then `format`: a `Date:` value canonicalized to UTC, or `None`.
pub fn canonical(s: &str) -> Option<String> {
    parse(s).map(format)
}

// ---------------------------------------------------------------------------
// Faithful port of CPython email._parseaddr._parsedate_tz.
// Returns (year, month, day, hour, min, sec, tzoffset_seconds | None), with no
// range checking (the caller validates). Returns None wherever Python would
// return None *or* raise (we never panic).
// ---------------------------------------------------------------------------

type Fields = (i64, i32, i32, i32, i32, i32, Option<i32>);

fn parsedate_tz(data: &str) -> Option<Fields> {
    if data.is_empty() {
        return None;
    }
    // Python str.split() on whitespace, dropping empties.
    let mut data: Vec<String> = data.split_whitespace().map(|t| t.to_string()).collect();
    if data.is_empty() {
        return None;
    }

    // Optional day-of-week.
    if data[0].ends_with(',') || DAYNAMES.contains(&data[0].to_ascii_lowercase().as_str()) {
        data.remove(0);
    } else {
        let d0 = data[0].clone();
        if let Some(i) = d0.rfind(',') {
            data[0] = d0[i + 1..].to_string();
        }
    }

    // RFC 850 deprecated DD-Mon-YY (three tokens).
    if data.len() == 3 {
        let stuff: Vec<String> = data[0].split('-').map(|t| t.to_string()).collect();
        if stuff.len() == 3 {
            let rest: Vec<String> = data[1..].to_vec();
            data = stuff;
            data.extend(rest);
        }
    }

    // Time and zone merged into one token, e.g. "15:04:05-0700".
    if data.len() == 4 {
        let s = data[3].clone();
        let mut i = s.find('+');
        if i.is_none() {
            i = s.find('-');
        }
        match i {
            Some(i) if i > 0 => {
                data.truncate(3);
                data.push(s[..i].to_string());
                data.push(s[i..].to_string());
            }
            _ => data.push(String::new()), // dummy tz
        }
    }

    if data.len() < 5 {
        return None;
    }
    data.truncate(5);
    let (mut dd, mut mm, mut yy, mut tm, mut tz) = (
        data[0].clone(),
        data[1].clone(),
        data[2].clone(),
        data[3].clone(),
        data[4].clone(),
    );
    if dd.is_empty() || mm.is_empty() || yy.is_empty() {
        return None;
    }

    mm = mm.to_ascii_lowercase();
    let mut month = month_index(&mm);
    if month.is_none() {
        // Try the dd/mm swap.
        let new_dd = mm.clone();
        mm = dd.to_ascii_lowercase();
        dd = new_dd;
        month = month_index(&mm);
        month?;
    }
    let mut mnum = month.unwrap() as i32 + 1;
    if mnum > 12 {
        mnum -= 12;
    }

    if dd.ends_with(',') {
        dd.pop();
    }

    // If the "year" slot holds the time (contains ':'), swap year and time.
    if let Some(i) = yy.find(':') {
        if i > 0 {
            core::mem::swap(&mut yy, &mut tm);
        }
    }
    if yy.ends_with(',') {
        yy.pop();
        if yy.is_empty() {
            return None;
        }
    }
    // If the year does not start with a digit, swap year and zone. (Python
    // would index yy[0]; an empty year there raises, i.e. is rejected.)
    if yy.is_empty() {
        return None;
    }
    if !yy.as_bytes().first().map_or(false, |b| b.is_ascii_digit()) {
        core::mem::swap(&mut yy, &mut tz);
    }
    if tm.ends_with(',') {
        tm.pop();
    }

    // Time: HH:MM[:SS], or the non-compliant HH.MM[.SS].
    let (thh_s, tmm_s, tss_s) = split_time(&tm)?;

    let yy_i = parse_int(&yy)?;
    let dd_i = parse_int(&dd)?;
    let thh_i = parse_int(&thh_s)?;
    let tmm_i = parse_int(&tmm_s)?;
    let tss_i = parse_int(&tss_s)?;

    // 2-digit-year pivot (POSIX, 68/69).
    let yy_i = if yy_i < 100 {
        if yy_i > 68 { yy_i + 1900 } else { yy_i + 2000 }
    } else {
        yy_i
    };

    // Zone.
    let tz_up = tz.to_ascii_uppercase();
    let mut tzoffset: Option<i32> = TIMEZONES
        .iter()
        .find(|(name, _)| *name == tz_up)
        .map(|&(_, v)| v);
    if tzoffset.is_none() {
        if let Some(v) = parse_int_i32(&tz) {
            tzoffset = Some(v);
            if v == 0 && tz.starts_with('-') {
                tzoffset = None;
            }
        }
    }
    // Scale ±HHMM to seconds (only nonzero offsets, mirroring `if tzoffset:`).
    let tzoffset = match tzoffset {
        Some(0) => Some(0),
        Some(v) => {
            let sign = if v < 0 { -1 } else { 1 };
            let a = v.abs();
            Some(sign * ((a / 100) * 3600 + (a % 100) * 60))
        }
        None => None,
    };

    // Clamp integer fields that cannot fit i32 to out-of-range sentinels so the
    // caller rejects them (Python's datetime would raise). yy already i64.
    let to_i32 = |x: i64| -> i32 {
        if x > i32::MAX as i64 {
            i32::MAX
        } else if x < i32::MIN as i64 {
            i32::MIN
        } else {
            x as i32
        }
    };
    Some((
        yy_i,
        mnum,
        to_i32(dd_i),
        to_i32(thh_i),
        to_i32(tmm_i),
        to_i32(tss_i),
        tzoffset,
    ))
}

fn month_index(mm: &str) -> Option<usize> {
    MONTHNAMES.iter().position(|&m| m == mm)
}

/// Split a time token the way CPython does: `HH:MM` or `HH:MM:SS`, or a single
/// token containing `.` as `HH.MM[.SS]`. Returns the three raw numeric strings.
fn split_time(tm: &str) -> Option<(String, String, String)> {
    let parts: Vec<&str> = tm.split(':').collect();
    match parts.len() {
        2 => Some((parts[0].to_string(), parts[1].to_string(), "0".to_string())),
        3 => Some((
            parts[0].to_string(),
            parts[1].to_string(),
            parts[2].to_string(),
        )),
        1 if parts[0].contains('.') => {
            let dp: Vec<&str> = parts[0].split('.').collect();
            match dp.len() {
                2 => Some((dp[0].to_string(), dp[1].to_string(), "0".to_string())),
                3 => Some((dp[0].to_string(), dp[1].to_string(), dp[2].to_string())),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Parse an integer the way Python `int()` does for our corpus: optional sign
/// then ASCII digits, nothing else. Returns the value as i64 (year/day fields).
fn parse_int(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let (neg, digits) = match b[0] {
        b'+' => (false, &b[1..]),
        b'-' => (true, &b[1..]),
        _ => (false, b),
    };
    if digits.is_empty() || !digits.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut v: i64 = 0;
    for &c in digits {
        v = v.saturating_mul(10).saturating_add((c - b'0') as i64);
    }
    Some(if neg { -v } else { v })
}

/// Same, but for the zone token, returning i32 (saturating — out-of-range zones
/// become ±24h-exceeding sentinels the caller rejects).
fn parse_int_i32(s: &str) -> Option<i32> {
    parse_int(s).map(|v| {
        if v > i32::MAX as i64 {
            i32::MAX
        } else if v < i32::MIN as i64 {
            i32::MIN
        } else {
            v as i32
        }
    })
}

// ---------------------------------------------------------------------------
// Calendar helpers (Howard Hinnant's algorithms; full proleptic Gregorian).
// ---------------------------------------------------------------------------

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i32) -> i32 {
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

/// Days since 1970-01-01 for a proleptic-Gregorian y-m-d.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400; // [0, 399]
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146097 + doe - 719468
}

/// Inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, i32, i32) {
    let z = z + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = z - era * 146097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as i32, d as i32)
}

/// Day-of-week index (0=Mon..6=Sun) for a day count since 1970-01-01 (a Thu).
fn days_to_dow(days: i64) -> usize {
    // 1970-01-01 is Thursday = index 3.
    (((days % 7 + 7) % 7 + 3) % 7) as usize
}

/// Floor division and non-negative remainder.
fn div_mod(a: i64, b: i64) -> (i64, i64) {
    let q = a.div_euclid(b);
    let r = a.rem_euclid(b);
    (q, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples() {
        assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 -0700"), Some(1136239445));
        assert_eq!(parse("Mon, 02 Jan 2006 15:04:05 MST"), Some(1136239445));
        assert_eq!(parse("2 Jan 2006 15:04:05 +0000"), Some(1136214245));
        assert_eq!(parse("Mon, 2 Jan 06 15:04:05 +0000"), Some(1136214245));
        assert_eq!(parse_tz("1 Jan 2020 00:00:00 -0000"), Some((1577836800, None)));
        assert_eq!(parse_tz("1 Jan 2020 00:00:00 +0000"), Some((1577836800, Some(0))));
        assert_eq!(format(1136214245), "Mon, 02 Jan 2006 15:04:05 +0000");
    }

    #[test]
    fn roundtrip() {
        for &t in &[0i64, 1136214245, 1762852087, -31536000, 253402300799] {
            assert_eq!(parse(&format(t)), Some(t));
        }
    }

    #[test]
    fn pivot_and_zones() {
        assert_eq!(parse("1 Jan 68 00:00:00 +0000"), parse("1 Jan 2068 00:00:00 +0000"));
        assert_eq!(parse("1 Jan 69 00:00:00 +0000"), parse("1 Jan 1969 00:00:00 +0000"));
        assert_eq!(parse("1 Jan 2020 00:00:00 EST"), Some(1577854800));
        assert_eq!(parse("1 Jan 2020 00:00:00 +05"), Some(1577836500)); // +05 = 5 minutes
        assert_eq!(parse("Mon, 02 Jan 2006 23:59:60 +0000"), None); // leap second rejected
        assert_eq!(parse("30 Feb 2006 00:00:00 +0000"), None);
    }
}
