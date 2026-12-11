//! Birthdays: as people write them, and as BDAY values.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A birthday, with or without the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Birthday {
    pub year: Option<u16>,
    pub month: u8,
    pub day: u8,
}

fn leap(y: u16) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days in month `m` of year `y` (February has 29 days when the year is
/// not known).
pub fn month_days(y: Option<u16>, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y.is_none_or(leap) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Birthday {
    /// `None` when the month or day does not exist (`2026-02-29`).
    pub fn new(year: Option<u16>, month: u8, day: u8) -> Option<Birthday> {
        let ok = year.is_none_or(|y| (1..=9999).contains(&y)) && day >= 1 && day <= month_days(year, month);
        ok.then_some(Birthday { year, month, day })
    }

    /// `1990-05-15`, or `--05-15` without the year (vCard 2.1 and 3.0).
    pub fn extended(&self) -> String {
        match self.year {
            Some(y) => format!("{y:04}-{:02}-{:02}", self.month, self.day),
            None => format!("--{:02}-{:02}", self.month, self.day),
        }
    }

    /// `19900515`, or `--0515` without the year (vCard 4.0).
    pub fn basic(&self) -> String {
        match self.year {
            Some(y) => format!("{y:04}{:02}{:02}", self.month, self.day),
            None => format!("--{:02}{:02}", self.month, self.day),
        }
    }
}

fn num(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Reads a birthday as people write it: `1990-05-15`, `1990.5.15.`,
/// `1990/5/15`, `19900515`, `1990년 5월 15일`, and without the year `5월
/// 15일`, `05-15`, `--05-15`, `0515`. A two-digit year is refused (`90.5.15`
/// could be 1990 or 2090).
///
/// ```
/// use vcardkit::{Birthday, parse_birthday};
/// let b = parse_birthday("1990. 5. 15.").unwrap();
/// assert_eq!(b, Birthday { year: Some(1990), month: 5, day: 15 });
/// assert_eq!(b.extended(), "1990-05-15");
/// assert_eq!(parse_birthday("5월 15일").unwrap().extended(), "--05-15");
/// assert_eq!(parse_birthday("1990-02-30"), None);
/// assert_eq!(parse_birthday("90.5.15"), None);
/// ```
pub fn parse_birthday(s: &str) -> Option<Birthday> {
    let t = s.trim();
    let t = t.strip_prefix("--").unwrap_or(t);
    let groups: Vec<&str> = t.split(['-', '.', '/', ' ', '년', '월', '일']).filter(|g| !g.is_empty()).collect();
    if groups.iter().any(|g| !g.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let (y, m, d) = match groups.as_slice() {
        [y, m, d] if y.len() == 4 => (Some(num(y)?), num(m)?, num(d)?),
        [m, d] if m.len() <= 2 && d.len() <= 2 => (None, num(m)?, num(d)?),
        [one] if one.len() == 8 => (Some(num(&one[..4])?), num(&one[4..6])?, num(&one[6..])?),
        [one] if one.len() == 4 => (None, num(&one[..2])?, num(&one[2..])?),
        _ => return None,
    };
    Birthday::new(y.map(|y| y as u16), u8::try_from(m).ok()?, u8::try_from(d).ok()?)
}

/// Whether `v` is a BDAY value phones read as a date: `1990-05-15`,
/// `19900515`, `--05-15`, `--0515`, `1990-05`, `1990`, each with an optional
/// time (`T000000Z`). Years 0000 and 1604 (Apple's "no year") are allowed.
pub fn bday_ok(v: &str) -> bool {
    let v = v.trim();
    let (date, time) = match v.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (v, None),
    };
    if let Some(t) = time {
        if t.is_empty()
            || !t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b':' | b'Z' | b'+' | b'-' | b'.' | b','))
        {
            return false;
        }
    }
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let ok = |y: Option<&str>, m: &str, d: Option<&str>| -> bool {
        let year = y.and_then(num).map(|y| y as u16);
        let year = year.filter(|y| *y != 0);
        let Some(m) = num(m).and_then(|m| u8::try_from(m).ok()) else { return false };
        if !(1..=12).contains(&m) {
            return false;
        }
        match d.map(num) {
            None => true,
            Some(None) => false,
            Some(Some(d)) => d >= 1 && d <= u32::from(month_days(year, m)),
        }
    };
    if let Some(md) = date.strip_prefix("--") {
        return match md.split_once('-') {
            Some((m, d)) => digits(m, 2) && digits(d, 2) && ok(None, m, Some(d)),
            None if digits(md, 4) => ok(None, &md[..2], Some(&md[2..])),
            None => digits(md, 2) && ok(None, md, None),
        };
    }
    let p: Vec<&str> = date.split('-').collect();
    match p.as_slice() {
        [y, m, d] => digits(y, 4) && digits(m, 2) && digits(d, 2) && ok(Some(y), m, Some(d)),
        [y, m] => digits(y, 4) && digits(m, 2) && ok(Some(y), m, None),
        [one] if digits(one, 8) => ok(Some(&one[..4]), &one[4..6], Some(&one[6..])),
        [one] => digits(one, 4) && time.is_none(),
        _ => false,
    }
}
