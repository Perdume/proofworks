//! Value normalizers: Korean phone numbers, postal codes, plain numbers and dates.

use crate::PhoneStyle;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Full-width and look-alike characters people paste from word processors, as ASCII.
fn ascii(c: char) -> char {
    match c {
        '\u{ff10}'..='\u{ff19}' => char::from(b'0' + (c as u32 - 0xff10) as u8),
        '\u{ff0d}' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{fe63}' => '-',
        '\u{ff0b}' => '+',
        '\u{ff08}' => '(',
        '\u{ff09}' => ')',
        '\u{ff0e}' => '.',
        '\u{ff0c}' => ',',
        '\u{a0}' | '\u{3000}' | '\u{2002}'..='\u{200a}' | '\u{202f}' => ' ',
        _ => c,
    }
}

/// `1012345678.0` (a number cell read as a float) → `1012345678`.
fn drop_float_zero(t: &str) -> &str {
    if let Some((int, frac)) = t.split_once('.') {
        if !int.is_empty()
            && int.bytes().all(|b| b.is_ascii_digit())
            && !frac.is_empty()
            && frac.bytes().all(|b| b == b'0')
        {
            return int;
        }
    }
    t
}

fn is_area(b: &[u8]) -> bool {
    // 031-033 경기·강원 / 041-044 충청·세종 / 051-055 부산·울산·경상 / 061-064 전라·제주
    b.len() >= 2
        && matches!((b[0], b[1]), (b'3', b'1'..=b'3') | (b'4', b'1'..=b'4') | (b'5', b'1'..=b'5') | (b'6', b'1'..=b'4'))
}

/// Where the hyphens go in a national number with its leading zero (or a 15XX number):
/// the length of the first and middle part (middle 0: two parts).
fn split_points(d: &str) -> Option<(usize, usize)> {
    let b = d.as_bytes();
    let n = b.len();
    if n < 8 {
        return None;
    }
    let local_ok = |k: usize| matches!(b.get(k), Some(b'2'..=b'9'));
    if b[0] != b'0' {
        // 대표번호 15XX-XXXX, 16XX-XXXX, 18XX-XXXX
        return (n == 8 && b[0] == b'1' && matches!(b[1], b'5' | b'6' | b'8')).then_some((4, 0));
    }
    let rest = &b[1..];
    if rest[0] == b'2' {
        // 서울 02
        return match n {
            9 if local_ok(2) => Some((2, 3)),
            10 if local_ok(2) => Some((2, 4)),
            _ => None,
        };
    }
    if rest[0] == b'1' {
        return match (rest[1], n) {
            (b'0', 11) => Some((3, 4)),
            (b'1' | b'6' | b'7' | b'8' | b'9', 10) => Some((3, 3)),
            (b'1' | b'6' | b'7' | b'8' | b'9', 11) => Some((3, 4)),
            _ => None,
        };
    }
    if rest[0] == b'5' && rest[1] == b'0' {
        // 050X 안심번호·평생번호
        return match (rest[2], n) {
            (b'2'..=b'8', 11) => Some((4, 3)),
            (b'2'..=b'8', 12) => Some((4, 4)),
            _ => None,
        };
    }
    if is_area(rest) {
        return match n {
            10 if local_ok(3) => Some((3, 3)),
            11 if local_ok(3) => Some((3, 4)),
            _ => None,
        };
    }
    match (rest[0], rest[1], n) {
        (b'7', b'0', 11) => Some((3, 4)), // 070 인터넷 전화
        (b'8', b'0', 10) => Some((3, 3)), // 080 수신자 부담
        (b'8', b'0', 11) => Some((3, 4)),
        _ => None,
    }
}

/// A Korean phone number in one spelling, or `None` when the value is not one.
///
/// Accepted: mobile `010` (11 digits) and `011`, `016`-`019` (10 or 11); Seoul `02` and
/// area codes `031`-`064` (the local number starts with 2-9); `070`; `080`; `050X` safe
/// numbers; `15XX`/`16XX`/`18XX` numbers (8 digits). Hyphens, spaces, dots, brackets
/// and their full-width forms may separate the digits. `+82`, `0082` or a bare `82`
/// country code is turned into the national form. A leading zero lost in a number cell
/// is put back: `1012345678` → `010-1234-5678`, and for landlines only when the value is
/// digits alone (`22285521` → `02-228-5521`, `312345678` → `031-234-5678`). Empty stays empty.
///
/// ```
/// use sheetmap::{phone, PhoneStyle::*};
/// assert_eq!(phone("+82 10-1234-5678", Hyphen).as_deref(), Some("010-1234-5678"));
/// assert_eq!(phone("1012345678", Hyphen).as_deref(), Some("010-1234-5678"));
/// assert_eq!(phone("(02) 312.3456", Digits).as_deref(), Some("023123456"));
/// assert_eq!(phone("1588 1234", Hyphen).as_deref(), Some("1588-1234"));
/// assert_eq!(phone("010-1234-567", Hyphen), None); // a digit missing
/// ```
pub fn phone(v: &str, style: PhoneStyle) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let t = drop_float_zero(t);
    let mut d = String::new();
    let mut plus = false;
    let mut sep = false;
    for c in t.chars().map(ascii) {
        match c {
            '0'..='9' => d.push(c),
            '+' if d.is_empty() && !plus => plus = true,
            ' ' | '-' | '.' | '(' | ')' | '\t' => sep = true,
            _ => return None,
        }
        if d.len() > 16 {
            return None;
        }
    }
    let national = if plus {
        Some(d.strip_prefix("82")?)
    } else if let Some(r) = d.strip_prefix("0082") {
        Some(r)
    } else if d.starts_with("82") && d.len() >= 10 {
        Some(&d[2..])
    } else {
        None
    };
    let d = match national {
        Some(r) => {
            let r = r.trim_start_matches('0');
            if r.is_empty() {
                return None;
            }
            format!("0{r}")
        }
        None if !d.starts_with('0') => {
            let b = d.as_bytes();
            let n = b.len();
            let mobile = (n == 10 && b[0] == b'1' && matches!(b[1], b'0' | b'1' | b'6'..=b'9'))
                || (n == 9 && b[0] == b'1' && matches!(b[1], b'1' | b'6'..=b'9'));
            let landline = !sep
                && (((n == 8 || n == 9) && b[0] == b'2')
                    || ((n == 9 || n == 10) && (is_area(b) || b.starts_with(b"70") || b.starts_with(b"80")))
                    || ((n == 10 || n == 11) && b.starts_with(b"50") && matches!(b[2], b'2'..=b'8')));
            if mobile || landline { format!("0{d}") } else { d }
        }
        None => d,
    };
    let (a, m) = split_points(&d)?;
    Some(match style {
        PhoneStyle::Digits => d,
        PhoneStyle::Hyphen if m == 0 => format!("{}-{}", &d[..a], &d[a..]),
        PhoneStyle::Hyphen => format!("{}-{}-{}", &d[..a], &d[a..a + m], &d[a + m..]),
    })
}

/// A five-digit Korean postal code (`01000`-`63999`), or `None`.
///
/// Spaces around and a `.0` from a number cell are dropped, full-width digits read, and a
/// leading zero lost in a number cell put back (`6236` → `06236`). Old six-digit codes
/// (`135-080`) cannot be turned into new ones without the address and are refused.
/// Empty stays empty.
///
/// ```
/// assert_eq!(sheetmap::zip5("6236").as_deref(), Some("06236"));
/// assert_eq!(sheetmap::zip5("135-080"), None);
/// ```
pub fn zip5(v: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let t: String = t.chars().map(ascii).collect();
    let t = drop_float_zero(&t);
    if !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let z = match t.len() {
        5 => t.to_string(),
        4 => format!("0{t}"),
        _ => return None,
    };
    let head = (z.as_bytes()[0] - b'0') * 10 + (z.as_bytes()[1] - b'0');
    (1..=63).contains(&head).then_some(z)
}

/// A plain decimal number, or `None` when the value is not one.
///
/// Thousands separators, spaces and `원`/`₩` are removed, a leading `+` and leading
/// zeros dropped, trailing zeros after the point dropped: `1,200원` → `1200`,
/// `007` → `7`, `-0.50` → `-0.5`, `.5` → `0.5`. Empty stays empty.
///
/// ```
/// assert_eq!(sheetmap::number("₩ 12,500").as_deref(), Some("12500"));
/// assert_eq!(sheetmap::number("두 개"), None);
/// ```
pub fn number(v: &str) -> Option<String> {
    if v.trim().is_empty() {
        return Some(String::new());
    }
    let t: String = v.chars().map(ascii).filter(|c| !matches!(c, ',' | ' ' | '\t' | '원' | '₩' | '￦')).collect();
    let (neg, body) = match t.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, t.strip_prefix('+').unwrap_or(&t)),
    };
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) if !f.is_empty() => (i, f),
        Some(_) => return None,
        None => (body, ""),
    };
    if (int.is_empty() && frac.is_empty())
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let int = int.trim_start_matches('0');
    let frac = frac.trim_end_matches('0');
    let mut s = String::from(if int.is_empty() { "0" } else { int });
    if !frac.is_empty() {
        s.push('.');
        s.push_str(frac);
    }
    if neg && s != "0" {
        s.insert(0, '-');
    }
    Some(s)
}

// ---------- dates ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tok {
    Y4,
    Y2,
    Mo,
    MoP,
    D,
    DP,
    H,
    Mi,
    S,
}

#[derive(Debug)]
enum Item {
    T(Tok),
    Lit(String),
}

/// Split a pattern into fields and literal text. `MM` after `hh` means minutes.
fn pattern(p: &str) -> Vec<Item> {
    const TOKS: [(&str, Tok); 9] = [
        ("YYYY", Tok::Y4),
        ("YY", Tok::Y2),
        ("MM", Tok::MoP),
        ("M", Tok::Mo),
        ("DD", Tok::DP),
        ("D", Tok::D),
        ("hh", Tok::H),
        ("mm", Tok::Mi),
        ("ss", Tok::S),
    ];
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut rest = p;
    let mut seen_hour = false;
    while let Some(c) = rest.chars().next() {
        match TOKS.iter().find(|(s, _)| rest.starts_with(s)) {
            Some(&(s, t)) => {
                if !lit.is_empty() {
                    out.push(Item::Lit(core::mem::take(&mut lit)));
                }
                let t = if t == Tok::MoP && seen_hour { Tok::Mi } else { t };
                seen_hour |= t == Tok::H;
                out.push(Item::T(t));
                rest = &rest[s.len()..];
            }
            None => {
                lit.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !lit.is_empty() {
        out.push(Item::Lit(lit));
    }
    out
}

/// An input pattern names a year, a month and a day.
pub(crate) fn date_pattern_ok(p: &str) -> bool {
    let items = pattern(p);
    let has = |f: &dyn Fn(Tok) -> bool| items.iter().any(|i| matches!(i, Item::T(t) if f(*t)));
    has(&|t| matches!(t, Tok::Y4 | Tok::Y2))
        && has(&|t| matches!(t, Tok::Mo | Tok::MoP))
        && has(&|t| matches!(t, Tok::D | Tok::DP))
}

/// An output pattern has at least one field.
pub(crate) fn out_pattern_ok(p: &str) -> bool {
    pattern(p).iter().any(|i| matches!(i, Item::T(_)))
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// `[year, month, day, hour, minute, second]` from `v` read with `p`, all of `v` used.
/// Text between fields matches any run of non-digits (at least one character between
/// two fields); text before the first and after the last field is ignored.
fn parse_with(v: &str, p: &[Item]) -> Option<([i64; 6], bool)> {
    let b = v.as_bytes();
    let mut i = 0;
    let mut f = [0i64, 1, 1, 0, 0, 0];
    let (mut have_y, mut have_h) = (false, false);
    let skip = |i: &mut usize| {
        let st = *i;
        while *i < b.len() && !b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - st
    };
    skip(&mut i);
    for (k, it) in p.iter().enumerate() {
        match it {
            Item::Lit(_) => {
                let inner = k > 0 && k + 1 < p.len();
                if skip(&mut i) == 0 && inner {
                    return None;
                }
            }
            Item::T(t) => {
                let adjacent = matches!(p.get(k + 1), Some(Item::T(_))) || (k > 0 && matches!(p[k - 1], Item::T(_)));
                let (lo, hi) = match t {
                    Tok::Y4 => (4, 4),
                    Tok::Y2 => (2, 2),
                    _ if adjacent => (2, 2),
                    _ => (1, 2),
                };
                let st = i;
                while i < b.len() && b[i].is_ascii_digit() && i - st < hi {
                    i += 1;
                }
                if i - st < lo {
                    return None;
                }
                let n: i64 = v[st..i].parse().ok()?;
                match t {
                    Tok::Y4 => {
                        f[0] = n;
                        have_y = true;
                    }
                    Tok::Y2 => {
                        f[0] = if n < 70 { 2000 + n } else { 1900 + n };
                        have_y = true;
                    }
                    Tok::Mo | Tok::MoP => f[1] = n,
                    Tok::D | Tok::DP => f[2] = n,
                    Tok::H => {
                        f[3] = n;
                        have_h = true;
                    }
                    Tok::Mi => f[4] = n,
                    Tok::S => {
                        f[5] = n;
                        // fractions of a second: 14:05:00.123
                        if i + 1 < b.len() && (b[i] == b'.' || b[i] == b',') && b[i + 1].is_ascii_digit() {
                            i += 1;
                            while i < b.len() && b[i].is_ascii_digit() {
                                i += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    skip(&mut i);
    if i != b.len() || !have_y {
        return None;
    }
    let ok = f[0] >= 1
        && (1..=12).contains(&f[1])
        && f[2] >= 1
        && f[2] <= days_in(f[0], f[1])
        && f[3] < 24
        && f[4] < 60
        && f[5] < 60;
    ok.then_some((f, have_h))
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// An Excel serial date (1900 system) with five digits before the point, 10000-99999
/// (1927-05-18 to 2173-10-14); fewer digits are more likely a year or a count than a date.
fn excel_serial(t: &str) -> Option<[i64; 6]> {
    let (int, frac) = t.split_once('.').unwrap_or((t, ""));
    if int.len() != 5 || !int.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if t.contains('.') && frac.is_empty() {
        return None;
    }
    let days: i64 = int.parse().ok()?;
    if days < 10_000 {
        return None;
    }
    // seconds from the fraction, rounded to the nearest second, without floats
    let mut secs = 0i64;
    if !frac.is_empty() {
        let digits: Vec<i64> = frac.bytes().take(12).map(|b| i64::from(b - b'0')).collect();
        let mut num = 0i64;
        let mut den = 1i64;
        for d in &digits {
            num = num * 10 + d;
            den *= 10;
        }
        secs = (num * 86_400 * 2 + den) / (den * 2);
    }
    let (days, secs) = if secs >= 86_400 { (days + 1, 0) } else { (days, secs) };
    let (y, m, d) = civil_from_days(days_from_civil(1899, 12, 30) + days);
    Some([y, m, d, secs / 3600, secs / 60 % 60, secs % 60])
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

/// Drop a time-zone suffix after a time: `…14:05:00+09:00`, `…14:05Z`.
fn drop_zone(t: &str) -> &str {
    if let Some(s) = t.strip_suffix(['Z', 'z']) {
        if s.ends_with(|c: char| c.is_ascii_digit()) && s.contains(':') {
            return s;
        }
    }
    if let Some(pos) = t.rfind(['+', '-']) {
        let tail = &t.as_bytes()[pos + 1..];
        let zone = (tail.len() == 5 && tail[2] == b':' && [0, 1, 3, 4].iter().all(|&k| tail[k].is_ascii_digit()))
            || (tail.len() == 4 && tail.iter().all(u8::is_ascii_digit));
        if zone && t[..pos].contains(':') && t[..pos].ends_with(|c: char| c.is_ascii_digit()) {
            return &t[..pos];
        }
    }
    t
}

/// The default input forms: year-month-day with any separators (`2026-12-09`,
/// `2026.12.9`, `2026년 12월 9일`, `2026/12/09 14:05:00`, `2026-12-09T14:05:00Z`),
/// `YYYYMMDD`, `YYYYMMDDhhmmss` and two-digit years (`26.12.09`).
const DEFAULTS: [&str; 6] =
    ["YYYY-MM-DD hh:mm:ss", "YYYY-MM-DD hh:mm", "YYYY-MM-DD", "YYYYMMDDhhmmss", "YYYYMMDD", "YY-MM-DD"];

/// The date `v` read with the first pattern of `from` that matches all of it, written
/// with `to`; `None` when no pattern matches or the date does not exist. Empty stays empty.
///
/// Pattern fields: `YYYY` `YY` (2000-2069 / 1970-1999), `MM` `M`, `DD` `D`, `hh`, `mm`
/// (also `MM` after `hh`), `ss`. Any other text in a pattern stands for any run of
/// non-digits, so `YYYY-MM-DD` also reads `2026.12.9` and `2026년 12월 9일`; fields
/// written next to each other (`YYYYMMDD`) take exactly two digits each. `오전`/`오후`
/// and AM/PM in the value set the hour. Fractions of a second and a time-zone suffix are
/// ignored (the time stays as written).
///
/// With an empty `from`, the forms above are tried, then an Excel serial number of five
/// digits (`46000` → 2025-12-09, `46000.5` → 12:00).
///
/// ```
/// use sheetmap::date;
/// assert_eq!(date("2026년 12월 9일 오후 2:05", &[], "YYYY-MM-DD hh:mm").as_deref(), Some("2026-12-09 14:05"));
/// assert_eq!(date("12/09/2026", &["MM/DD/YYYY".into()], "YYYYMMDD").as_deref(), Some("20261209"));
/// assert_eq!(date("46000", &[], "YYYY.M.D").as_deref(), Some("2025.12.9"));
/// assert_eq!(date("2026-02-30", &[], "YYYY-MM-DD"), None);
/// ```
pub fn date(v: &str, from: &[String], to: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let owned: String = t.chars().map(ascii).collect();
    let t = drop_zone(&owned);
    let pm = t.contains("오후") || contains_ci(t, "pm") || contains_ci(t, "p.m.");
    let am = t.contains("오전") || contains_ci(t, "am") || contains_ci(t, "a.m.");
    let found = if from.is_empty() {
        DEFAULTS.iter().find_map(|p| parse_with(t, &pattern(p))).or_else(|| excel_serial(t).map(|f| (f, false)))
    } else {
        from.iter().find_map(|p| parse_with(t, &pattern(p)))
    };
    let (mut f, have_h) = found?;
    if have_h && (am || pm) {
        match (am, pm, f[3]) {
            (true, true, _) => return None,
            (_, _, 13..) => return None,
            (true, _, 12) => f[3] = 0,
            (_, true, 0) => return None,
            (_, true, h) if h < 12 => f[3] = h + 12,
            _ => {}
        }
    }
    let mut out = String::new();
    for it in pattern(to) {
        let s = match it {
            Item::Lit(s) => s,
            Item::T(Tok::Y4) => format!("{:04}", f[0]),
            Item::T(Tok::Y2) => format!("{:02}", f[0] % 100),
            Item::T(Tok::MoP) => format!("{:02}", f[1]),
            Item::T(Tok::Mo) => f[1].to_string(),
            Item::T(Tok::DP) => format!("{:02}", f[2]),
            Item::T(Tok::D) => f[2].to_string(),
            Item::T(Tok::H) => format!("{:02}", f[3]),
            Item::T(Tok::Mi) => format!("{:02}", f[4]),
            Item::T(Tok::S) => format!("{:02}", f[5]),
        };
        out.push_str(&s);
    }
    Some(out)
}

// ---------- header names ----------

/// A header for loose matching: spaces around dropped, runs of white space as one space,
/// decomposed Hangul (NFD, as macOS writes file and column names) composed.
pub(crate) fn header_key(h: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in h.trim().chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        let u = c as u32;
        let last = out.chars().next_back().map(|x| x as u32);
        match (last, u) {
            // leading consonant + vowel → syllable
            (Some(l @ 0x1100..=0x1112), 0x1161..=0x1175) => {
                out.pop();
                let s = 0xAC00 + ((l - 0x1100) * 21 + (u - 0x1161)) * 28;
                out.push(char::from_u32(s).unwrap_or(c));
            }
            // syllable without a final + final consonant → syllable with it
            (Some(s @ 0xAC00..=0xD7A3), 0x11A8..=0x11C2) if (s - 0xAC00) % 28 == 0 => {
                out.pop();
                out.push(char::from_u32(s + (u - 0x11A7)).unwrap_or(c));
            }
            _ => out.push(c),
        }
    }
    out
}
