//! The default value formats: as is, `쉼표` (thousands separators), `날짜`
//! (`2027년 5월 14일`, or a pattern after another colon), and Word's numeric
//! and date picture switches of MERGEFIELD.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::Case;

/// Formats `value` by `spec` the default way. Unknown specs and values that
/// do not read as the spec asks are returned unchanged.
pub fn default_format(_key: &str, spec: &str, value: &str) -> String {
    let spec = spec.trim();
    if spec.is_empty() {
        return value.to_string();
    }
    let (head, rest) = match spec.find([':', '：']) {
        Some(p) => (&spec[..p], spec[p..].char_indices().nth(1).map_or("", |(i, _)| &spec[p + i..])),
        None => (spec, ""),
    };
    match head.trim() {
        "쉼표" | "comma" | "천단위" => number(value, true, None).unwrap_or_else(|| value.to_string()),
        "날짜" | "date" => match parse_date(value) {
            Some(d) => {
                let pat = if rest.trim().is_empty() { "yyyy년 M월 d일" } else { rest.trim() };
                date_pattern(d, pat)
            }
            None => value.to_string(),
        },
        h if h.starts_with('#') || h.starts_with('0') => {
            let comma = h.contains(',');
            let decimals = h.find('.').map(|p| h[p + 1..].chars().filter(|c| *c == '0' || *c == '#').count());
            number(value, comma, decimals).unwrap_or_else(|| value.to_string())
        }
        _ => value.to_string(),
    }
}

/// Applies a MERGEFIELD `\*` case switch.
pub fn apply_case(s: &str, case: Case) -> String {
    match case {
        Case::None => s.to_string(),
        Case::Upper => s.to_uppercase(),
        Case::Lower => s.to_lowercase(),
        Case::FirstCap => {
            let mut out = String::with_capacity(s.len());
            let mut done = false;
            for c in s.chars() {
                if !done && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    done = true;
                } else {
                    out.push(c);
                }
            }
            out
        }
        Case::Caps => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                start = c.is_whitespace();
            }
            out
        }
    }
}

/// Reads a decimal number (commas and spaces allowed, optional sign and
/// fraction, `원` suffix allowed) and writes it with thousands separators and
/// optionally rounded to `decimals` places (half away from zero).
pub fn number(value: &str, comma: bool, decimals: Option<usize>) -> Option<String> {
    let v = value.trim();
    let v = v.strip_suffix('원').unwrap_or(v).trim_end();
    let (neg, v) = match v.strip_prefix('-').or_else(|| v.strip_prefix('−')) {
        Some(r) => (true, r.trim_start()),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let mut int: Vec<u8> = Vec::new();
    let mut frac: Vec<u8> = Vec::new();
    let mut seen_dot = false;
    for c in v.chars() {
        match c {
            '0'..='9' => {
                if seen_dot {
                    frac.push(c as u8 - b'0')
                } else {
                    int.push(c as u8 - b'0')
                }
            }
            ',' | ' ' if !seen_dot => {}
            '.' if !seen_dot => seen_dot = true,
            _ => return None,
        }
    }
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    if int.is_empty() {
        int.push(0);
    }
    if let Some(d) = decimals {
        if frac.len() > d {
            let up = frac[d] >= 5;
            frac.truncate(d);
            if up {
                // add one at the last kept place
                let mut carry = true;
                for x in frac.iter_mut().rev() {
                    if *x == 9 {
                        *x = 0;
                    } else {
                        *x += 1;
                        carry = false;
                        break;
                    }
                }
                if carry {
                    for x in int.iter_mut().rev() {
                        if *x == 9 {
                            *x = 0;
                        } else {
                            *x += 1;
                            carry = false;
                            break;
                        }
                    }
                    if carry {
                        int.insert(0, 1);
                    }
                }
            }
        }
        while frac.len() < d {
            frac.push(0);
        }
    }
    while int.len() > 1 && int[0] == 0 {
        int.remove(0);
    }
    let zero = int.iter().all(|&d| d == 0) && frac.iter().all(|&d| d == 0);
    let mut out = String::new();
    if neg && !zero {
        out.push('-');
    }
    let n = int.len();
    for (i, d) in int.iter().enumerate() {
        if comma && i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push((b'0' + d) as char);
    }
    if !frac.is_empty() {
        out.push('.');
        for d in &frac {
            out.push((b'0' + d) as char);
        }
    }
    Some(out)
}

/// A calendar date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn valid(y: i32, m: u32, d: u32) -> Option<Date> {
    if (1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in(y, m) {
        Some(Date { y, m, d })
    } else {
        None
    }
}

/// Reads `2027-05-14`, `2027.5.14`, `2027. 5. 14.`, `2027/05/14`,
/// `2027년 5월 14일`, `20270514`, with an optional time after it.
pub fn parse_date(value: &str) -> Option<Date> {
    let v = value.trim();
    if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
        let y: i32 = v[..4].parse().ok()?;
        let m: u32 = v[4..6].parse().ok()?;
        let d: u32 = v[6..8].parse().ok()?;
        return valid(y, m, d);
    }
    let mut nums: Vec<u32> = Vec::new();
    let mut cur: Option<u32> = None;
    let mut digits = 0;
    for c in v.chars() {
        if let Some(x) = c.to_digit(10) {
            if !c.is_ascii_digit() {
                return None;
            }
            cur = Some(cur.unwrap_or(0).checked_mul(10)?.checked_add(x)?);
            digits += 1;
            if digits > 4 {
                return None;
            }
        } else {
            if let Some(n) = cur.take() {
                nums.push(n);
                digits = 0;
                if nums.len() == 3 {
                    break;
                }
            }
            match c {
                '-' | '.' | '/' | ' ' | '년' | '월' | '일' => {}
                'T' | ':' if nums.len() == 3 => break,
                _ => return None,
            }
        }
    }
    if let Some(n) = cur {
        if nums.len() < 3 {
            nums.push(n);
        }
    }
    if nums.len() != 3 || !(1000..=9999).contains(&nums[0]) {
        return None;
    }
    valid(nums[0] as i32, nums[1], nums[2])
}

/// 0 = Monday ... 6 = Sunday.
fn weekday(d: Date) -> usize {
    // days from civil (Howard Hinnant)
    let y = if d.m <= 2 { d.y - 1 } else { d.y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = d.m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d.d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468; // 1970-01-01 = 0 (a Thursday)
    ((days + 3).rem_euclid(7)) as usize
}

const DAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

/// Writes a date by a pattern: `yyyy`, `yy`, `MM`, `M`, `dd`, `d`, `dddd`
/// / `aaaa` (`월요일`), `ddd` / `aaa` (`월`); text in quotes and every other
/// character are copied.
pub fn date_pattern(d: Date, pat: &str) -> String {
    let p: Vec<char> = pat.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let run = |i: usize, c: char| p[i..].iter().take_while(|&&x| x == c).count();
    while i < p.len() {
        let c = p[i];
        match c {
            '\'' | '"' => {
                let mut j = i + 1;
                while j < p.len() && p[j] != c {
                    out.push(p[j]);
                    j += 1;
                }
                i = j + 1;
            }
            'y' | 'Y' => {
                let n = run(i, c);
                if n >= 3 {
                    out.push_str(&d.y.to_string());
                } else {
                    let yy = d.y.rem_euclid(100);
                    if yy < 10 {
                        out.push('0');
                    }
                    out.push_str(&yy.to_string());
                }
                i += n;
            }
            'M' => {
                let n = run(i, c);
                if n >= 2 && d.m < 10 {
                    out.push('0');
                }
                out.push_str(&d.m.to_string());
                i += n;
            }
            'd' | 'D' | 'a' => {
                let n = run(i, c);
                if n >= 3 || c == 'a' {
                    if c == 'a' && n < 3 {
                        out.extend(core::iter::repeat_n('a', n));
                    } else {
                        out.push_str(DAYS[weekday(d)]);
                        if n >= 4 {
                            out.push_str("요일");
                        }
                    }
                } else {
                    if n == 2 && d.d < 10 {
                        out.push('0');
                    }
                    out.push_str(&d.d.to_string());
                }
                i += n;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}
