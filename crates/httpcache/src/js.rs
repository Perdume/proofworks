//! The few JavaScript primitives that `http-cache-semantics` leans on, so the
//! [`Model::HttpCacheSemantics`](crate::Model) profile reproduces it exactly:
//! `String.prototype.trim`, `parseInt(s, 10)`, `ToNumber(string)` (used by the
//! `>` comparison of a `max-stale` value), `Math.round`, and the subset of V8's
//! `Date.parse` that real `Expires` / `Date` / `Last-Modified` values reach.

/// JavaScript `WhiteSpace` and `LineTerminator` code points (ECMA-262 §12.2,
/// §12.3), the set `trim()`, `parseInt` and `ToNumber` skip.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

/// `String.prototype.trim`.
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `parseInt(s, 10)`: leading white space, an optional sign, then the longest
/// run of decimal digits. `None` is `NaN` (no digit).
pub fn parse_int(s: &str) -> Option<f64> {
    let t = s.trim_start_matches(is_js_space);
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    // Exact for up to 15 significant digits; beyond that, the correctly rounded
    // decimal conversion (what V8 does for a plain digit string).
    let v: f64 = t[..digits].parse().ok()?;
    Some(if neg { -v } else { v })
}

/// `toNumberOrZero` of http-cache-semantics: `parseInt(s, 10)`, `NaN` → 0.
pub fn to_number_or_zero(s: Option<&str>) -> f64 {
    // A directive without a value is the JavaScript `true`, and
    // `parseInt(true, 10)` reads the string "true": NaN.
    s.and_then(parse_int).unwrap_or(0.0)
}

/// `ToNumber` applied to a string (ECMA-262 §7.1.4.1.1). `None` is `NaN`.
pub fn to_number(s: &str) -> Option<f64> {
    let t = trim(s);
    if t.is_empty() {
        return Some(0.0);
    }
    match t {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0] == b'0' {
        let radix = match b[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let mut v = 0f64;
            for &c in &b[2..] {
                let d = (c as char).to_digit(radix)?;
                v = v * radix as f64 + d as f64;
            }
            return Some(v);
        }
    }
    // StrDecimalLiteral: [+-] (digits [. digits] | . digits) [e [+-] digits]
    let mut i = 0;
    if matches!(b[0], b'+' | b'-') {
        i = 1;
    }
    let int = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        i += frac;
    }
    if int + frac == 0 {
        return None;
    }
    if i < b.len() && matches!(b[i], b'e' | b'E') {
        i += 1;
        if i < b.len() && matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let e = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if e == 0 {
            return None;
        }
        i += e;
    }
    if i != b.len() {
        return None;
    }
    t.parse().ok()
}

/// `Math.floor` for finite values (no `std` here).
pub fn floor(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 {
        return x; // already an integer (or not finite)
    }
    let t = x as i64 as f64;
    if t > x { t - 1.0 } else { t }
}

/// `Math.round`: the nearest integer, ties toward +∞.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4_503_599_627_370_496.0 {
        return x;
    }
    let f = floor(x);
    if x - f >= 0.5 { f + 1.0 } else { f }
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// Days from 1970-01-01 to the proleptic Gregorian date; `d` may overflow the
/// month (V8's MakeDay rolls 31 Feb over into March).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + (d - 1)
}

/// V8's `Date.parse` for the shapes HTTP date fields take in practice, in
/// milliseconds since the epoch; local time is UTC (the oracle runs with
/// `TZ=UTC`). `None` is `NaN`.
///
/// Covered: the three HTTP-date forms (any letter case, two-digit years
/// 00–49 → 20xx, 50–99 → 19xx), RFC 2822 zones (`GMT`, `UT`, `UTC`, `Z`,
/// `EST`…`PDT`, `±hhmm`) or none, a day past the month's end (rolled over),
/// ISO 8601 dates and date-times, and a bare number (a year: `0` → 2000).
/// Strings outside these shapes return `None`, which V8 may not.
pub fn v8_date_parse(s: &str) -> Option<f64> {
    let t = trim(s);
    if let Some(v) = iso(t) {
        return Some(v);
    }
    legacy(t)
}

fn digits(b: &[u8]) -> Option<i64> {
    if b.is_empty() || b.len() > 9 || !b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(b.iter().fold(0i64, |a, &c| a * 10 + (c - b'0') as i64))
}

fn iso(t: &str) -> Option<f64> {
    let b = t.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d) = (digits(&b[0..4])?, digits(&b[5..7])?, digits(&b[8..10])?);
    if !(1..=12).contains(&m) || d < 1 || d > month_len(y, m) {
        return None;
    }
    let day = days_from_civil(y, m, d) as f64 * 86_400_000.0;
    if b.len() == 10 {
        return Some(day);
    }
    if b[10] != b'T' || b.len() < 16 || b[13] != b':' {
        return None;
    }
    let (hh, mm) = (digits(&b[11..13])?, digits(&b[14..16])?);
    let mut i = 16;
    let mut ss = 0;
    let mut ms = 0;
    if i < b.len() && b[i] == b':' {
        ss = digits(b.get(i + 1..i + 3)?)?;
        i += 3;
        if i < b.len() && b[i] == b'.' {
            let n = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            if n == 0 {
                return None;
            }
            let frac = &b[i + 1..i + 1 + n];
            let mut v = 0;
            for k in 0..3 {
                v = v * 10 + frac.get(k).map_or(0, |c| (c - b'0') as i64);
            }
            ms = v;
            i += 1 + n;
        }
    }
    if hh > 24 || mm > 59 || ss > 59 || (hh == 24 && (mm, ss, ms) != (0, 0, 0)) {
        return None;
    }
    let off = match &b[i..] {
        [] | [b'Z'] => 0,
        [s @ (b'+' | b'-'), h1, h2, b':', m1, m2] => {
            let v = digits(&[*h1, *h2])? * 60 + digits(&[*m1, *m2])?;
            if *s == b'+' { v } else { -v }
        }
        _ => return None,
    };
    Some(day + ((hh * 3600 + mm * 60 + ss - off * 60) * 1000 + ms) as f64)
}

fn month_len(y: i64, m: i64) -> i64 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

fn legacy(t: &str) -> Option<f64> {
    // A bare (signed) number is a year: V8 reads "0" as 2000 and "-1" as 2001.
    let num = t.strip_prefix('-').unwrap_or(t);
    if !num.is_empty() && num.len() <= 6 && num.bytes().all(|c| c.is_ascii_digit()) {
        let y = digits(num.as_bytes())?;
        let y = match y {
            0..=49 => 2000 + y,
            50..=99 => 1900 + y,
            _ => y,
        };
        return Some(days_from_civil(y, 1, 1) as f64 * 86_400_000.0);
    }
    let (mut month, mut numbers, mut time, mut zone) = (None, [0i64; 2], None, None::<i64>);
    let mut n = 0;
    let lower = t.to_ascii_lowercase();
    // Tokenize: words, numbers, hh:mm[:ss], and +hhmm / -hhmm zone offsets.
    let b = lower.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b',' || c == b'\t' {
            i += 1;
        } else if c.is_ascii_alphabetic() {
            let s = i;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            let w = &lower[s..i];
            if let Some(p) = MONTHS.iter().position(|m| w.len() >= 3 && w.starts_with(m)) {
                if month.is_some() {
                    return None;
                }
                month = Some(p as i64 + 1);
            } else if DAYS.iter().any(|d| w.len() >= 3 && w.starts_with(d)) {
                // day names are ignored
            } else {
                zone = Some(match w {
                    "gmt" | "ut" | "utc" | "z" => 0,
                    "est" => -300,
                    "edt" => -240,
                    "cst" => -360,
                    "cdt" => -300,
                    "mst" => -420,
                    "mdt" => -360,
                    "pst" => -480,
                    "pdt" => -420,
                    _ => return None,
                });
            }
            if i < b.len() && b[i] == b'-' {
                i += 1; // 06-Nov-94
            }
        } else if (c == b'+' || c == b'-') && zone.is_none() && time.is_some() {
            let s = i + 1;
            let mut e = s;
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            let v = digits(&b[s..e])?;
            if e - s != 4 {
                return None;
            }
            let mins = v / 100 * 60 + v % 100;
            zone = Some(if c == b'+' { mins } else { -mins });
            i = e;
        } else if c.is_ascii_digit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i < b.len() && b[i] == b':' {
                // time of day
                let hh = digits(&b[s..i])?;
                let m0 = i + 1;
                let mut j = m0;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                let mm = digits(&b[m0..j])?;
                let mut ss = 0;
                if j < b.len() && b[j] == b':' {
                    let s0 = j + 1;
                    let mut k = s0;
                    while k < b.len() && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    ss = digits(&b[s0..k])?;
                    j = k;
                }
                if time.is_some() || hh > 24 || mm > 59 || ss > 59 {
                    return None;
                }
                time = Some(hh * 3600 + mm * 60 + ss);
                i = j;
            } else {
                if n == 2 {
                    return None;
                }
                numbers[n] = digits(&b[s..i])?;
                n += 1;
                if i < b.len() && b[i] == b'-' {
                    i += 1;
                }
            }
        } else {
            return None;
        }
    }
    let month = month?;
    if n != 2 {
        return None;
    }
    // "06 Nov 1994" and "Nov 6 1994" (asctime): the day is the number that
    // can be one (<= 31) and comes first; the other is the year.
    let (day, year) = if numbers[0] <= 31 { (numbers[0], numbers[1]) } else { (numbers[1], numbers[0]) };
    if !(1..=31).contains(&day) {
        return None;
    }
    let year = match year {
        0..=49 => 2000 + year,
        50..=99 => 1900 + year,
        _ => year,
    };
    let secs = time.unwrap_or(0) - zone.unwrap_or(0) * 60;
    Some((days_from_civil(year, month, day) * 86_400 + secs) as f64 * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(parse_int(" 60abc"), Some(60.0));
        assert_eq!(parse_int("-5"), Some(-5.0));
        assert_eq!(parse_int("abc"), None);
        assert_eq!(to_number_or_zero(None), 0.0);
        assert_eq!(to_number(" 10 "), Some(10.0));
        assert_eq!(to_number(""), Some(0.0));
        assert_eq!(to_number("0x10"), Some(16.0));
        assert_eq!(to_number("10abc"), None);
        assert_eq!(to_number("1e3"), Some(1000.0));
        assert_eq!(to_number(".5"), Some(0.5));
        assert_eq!(to_number("."), None);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(floor(-0.5), -1.0);
    }

    #[test]
    fn dates() {
        let p = |s| v8_date_parse(s).map(|v| v as i64 / 1000);
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 GMT"), Some(784111777));
        assert_eq!(p("Sunday, 06-Nov-94 08:49:37 GMT"), Some(784111777));
        assert_eq!(p("Sun Nov  6 08:49:37 1994"), Some(784111777));
        assert_eq!(p("Sunday, 06-Nov-30 08:49:37 GMT"), Some(1920185377));
        assert_eq!(p("Sunday, 06-Nov-50 08:49:37 GMT"), Some(-604422623));
        assert_eq!(p("0"), Some(946684800));
        assert_eq!(p("-1"), Some(978307200));
        assert_eq!(p(""), None);
        assert_eq!(p("never"), None);
        assert_eq!(p("2026-01-01T00:00:00Z"), Some(1767225600));
        assert_eq!(p("2026-01-01"), Some(1767225600));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 +0900"), Some(784079377));
        assert_eq!(p("sun, 06 nov 1994 08:49:37 gmt"), Some(784111777));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37 PST"), Some(784140577));
        assert_eq!(p("Sun, 06 Nov 1994 08:49:37"), Some(784111777));
        assert_eq!(p("Sun, 31 Feb 1994 08:49:37 GMT"), Some(762684577));
        assert_eq!(p("Sun, 06 Nov 1994 25:49:37 GMT"), None);
    }
}
