//! `TO_CHAR`, `TO_DATE` and `TO_NUMBER` format models, as Oracle and PostgreSQL read them.
//!
//! The two agree on most models. Where they part, both are written out here: `FM` (Oracle: from
//! here on, a second `FM` switches it off; PostgreSQL: the next field only), letters that are not
//! a field (Oracle refuses the model, PostgreSQL prints them), and `TO_DATE` on short input.

use crate::dec::Dec;
use crate::val::{DAY, Fail, Val, civil, date, days, month_len, parts};

const MON: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// Day of the week, 0 = Sunday.
pub fn dow(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}

/// ISO year and week.
pub fn iso_week(day: i64) -> (i64, i64) {
    let wd = (day + 3).rem_euclid(7); // 0 = Monday
    let thu = day - wd + 3;
    let (y, _, _) = civil(thu);
    (y, (thu - days(y, 1, 1)) / 7 + 1)
}

/// One field of a date model.
#[derive(Clone, Copy, Debug, PartialEq)]
enum F {
    Year(u8),
    IsoYear(u8),
    Rr,
    Rrrr,
    Month2,
    MonthName,
    MonthAbbr,
    Day2,
    DayOfYear,
    DayOfWeek,
    IsoDayOfWeek,
    DayName,
    DayAbbr,
    H24,
    H12,
    Minute,
    Second,
    SecondOfDay,
    Frac(u8),
    Meridiem(bool),
    Quarter,
    WeekOfYear,
    IsoWeek,
    WeekOfMonth,
    Julian,
}

/// How letters of a name are cased: as the model spells it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    Upper,
    Lower,
    Title,
}

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Field(F, Case, bool), // field, case, fill mode off (no padding)
    Lit(String),
}

const FIELDS: &[(&str, F)] = &[
    ("SYYYY", F::Year(4)),
    ("IYYY", F::IsoYear(4)),
    ("RRRR", F::Rrrr),
    ("YYYY", F::Year(4)),
    ("MONTH", F::MonthName),
    ("SSSSS", F::SecondOfDay),
    ("HH24", F::H24),
    ("HH12", F::H12),
    ("A.M.", F::Meridiem(true)),
    ("P.M.", F::Meridiem(true)),
    ("YYY", F::Year(3)),
    ("IYY", F::IsoYear(3)),
    ("MON", F::MonthAbbr),
    ("DDD", F::DayOfYear),
    ("DAY", F::DayName),
    ("FF1", F::Frac(1)),
    ("FF2", F::Frac(2)),
    ("FF3", F::Frac(3)),
    ("FF4", F::Frac(4)),
    ("FF5", F::Frac(5)),
    ("FF6", F::Frac(6)),
    ("RR", F::Rr),
    ("YY", F::Year(2)),
    ("IY", F::IsoYear(2)),
    ("MM", F::Month2),
    ("MI", F::Minute),
    ("DD", F::Day2),
    ("DY", F::DayAbbr),
    ("HH", F::H12),
    ("SS", F::Second),
    ("FF", F::Frac(6)),
    ("AM", F::Meridiem(false)),
    ("PM", F::Meridiem(false)),
    ("WW", F::WeekOfYear),
    ("IW", F::IsoWeek),
    ("ID", F::IsoDayOfWeek),
    ("MS", F::Frac(3)),
    ("US", F::Frac(6)),
    ("Y", F::Year(1)),
    ("D", F::DayOfWeek),
    ("Q", F::Quarter),
    ("W", F::WeekOfMonth),
    ("J", F::Julian),
];

/// Split a date model. `None`: Oracle refuses it, or this module does not know a field in it.
fn pieces(fmt: &str, oracle: bool) -> Option<Vec<Piece>> {
    let mut out: Vec<Piece> = Vec::new();
    let lit = |out: &mut Vec<Piece>, c: char| {
        if let Some(Piece::Lit(s)) = out.last_mut() {
            s.push(c);
        } else {
            out.push(Piece::Lit(c.to_string()));
        }
    };
    let (mut i, mut fm) = (0, false);
    'next: while i < fmt.len() {
        let rest = &fmt[i..];
        let up: String = rest.chars().take(6).collect::<String>().to_ascii_uppercase();
        if let Some(q) = rest.strip_prefix('"') {
            let end = q.find('"').unwrap_or(q.len());
            for c in q[..end].chars() {
                lit(&mut out, c);
            }
            // Keep an empty literal apart from its neighbours.
            i += (end + 2).min(rest.len());
            continue;
        }
        if up.starts_with("FM") {
            fm = !oracle || !fm;
            i += 2;
            continue;
        }
        if up.starts_with("FX") {
            i += 2;
            continue;
        }
        if up.starts_with("TH") && matches!(out.last(), Some(Piece::Field(..))) {
            return None;
        }
        for (name, f) in FIELDS {
            if up.starts_with(name) {
                // Oracle has no MS, US, ID; PostgreSQL has no bare FF.
                if oracle && matches!(*name, "MS" | "US" | "ID") || !oracle && *name == "FF" {
                    return None;
                }
                let b = rest.as_bytes();
                let case = if b[0].is_ascii_lowercase() {
                    Case::Lower
                } else if name.len() > 1 && b[1].is_ascii_lowercase() {
                    Case::Title
                } else {
                    Case::Upper
                };
                out.push(Piece::Field(*f, case, fm));
                if !oracle {
                    fm = false;
                }
                i += name.len();
                continue 'next;
            }
        }
        let c = rest.chars().next()?;
        if oracle && (c.is_alphanumeric() || !c.is_ascii()) {
            return None;
        }
        lit(&mut out, c);
        i += c.len_utf8();
    }
    Some(out)
}

fn cased(s: &str, c: Case) -> String {
    match c {
        Case::Upper => s.to_ascii_uppercase(),
        Case::Lower => s.to_ascii_lowercase(),
        Case::Title => s.to_string(),
    }
}

/// `TO_CHAR(time, fmt)` with English names.
pub fn time_to_char(t: i64, fmt: &str, oracle: bool) -> Val {
    let Some(ps) = pieces(fmt, oracle) else {
        return Val::Err(if oracle { Fail::Bad } else { Fail::Unknown });
    };
    let (y, m, d, h, mi, s, us) = parts(t);
    let day = t.div_euclid(DAY);
    let num = |v: i64, w: usize, fm: bool| if fm { v.to_string() } else { format!("{v:0w$}") };
    let mut o = String::new();
    for p in &ps {
        let (f, case, fm) = match p {
            Piece::Lit(l) => {
                o.push_str(l);
                continue;
            }
            Piece::Field(f, c, fm) => (*f, *c, *fm),
        };
        let name = |s: &str, w: usize| {
            let s = cased(s, case);
            if fm { s } else { format!("{s:<w$}") }
        };
        let last = |y: i64, w: u8, fm: bool| if w == 4 { num(y, 4, fm) } else { num(y % 10i64.pow(w as u32), w as usize, fm) };
        o.push_str(&match f {
            F::Year(w) => last(y, w, fm),
            F::IsoYear(w) => last(iso_week(day).0, w, fm),
            F::Rr => last(y, 2, fm),
            F::Rrrr => last(y, 4, fm),
            F::Month2 => num(m, 2, fm),
            F::MonthName => name(MON[m as usize - 1], 9),
            F::MonthAbbr => name(&MON[m as usize - 1][..3], 3),
            F::Day2 => num(d, 2, fm),
            F::DayOfYear => num(day - days(y, 1, 1) + 1, 3, fm),
            F::DayOfWeek => (dow(day) + 1).to_string(),
            F::IsoDayOfWeek => (dow(day) + if dow(day) == 0 { 7 } else { 0 }).to_string(),
            F::DayName => name(DAYS[dow(day) as usize], 9),
            F::DayAbbr => name(&DAYS[dow(day) as usize][..3], 3),
            F::H24 => num(h, 2, fm),
            F::H12 => num((h + 11) % 12 + 1, 2, fm),
            F::Minute => num(mi, 2, fm),
            F::Second => num(s, 2, fm),
            F::SecondOfDay => num(h * 3600 + mi * 60 + s, 5, fm),
            F::Frac(w) => format!("{us:06}")[..w as usize].to_string(),
            F::Meridiem(dots) => {
                let t = match (h < 12, dots) {
                    (true, false) => "AM",
                    (false, false) => "PM",
                    (true, true) => "A.M.",
                    (false, true) => "P.M.",
                };
                cased(t, if case == Case::Lower { Case::Lower } else { Case::Upper })
            }
            F::Quarter => ((m + 2) / 3).to_string(),
            F::WeekOfYear => num((day - days(y, 1, 1)) / 7 + 1, 2, fm),
            F::IsoWeek => num(iso_week(day).1, 2, fm),
            F::WeekOfMonth => ((d - 1) / 7 + 1).to_string(),
            F::Julian => (day + 2_440_588).to_string(),
        });
    }
    Val::str(&o)
}

/// `TO_DATE(text, fmt)` / `TO_TIMESTAMP(text, fmt)`. `now` supplies the month and year Oracle
/// fills in when the model has none.
pub fn text_to_time(s: &str, fmt: &str, oracle: bool, now: i64) -> Val {
    let Some(ps) = pieces(fmt, oracle) else {
        return Val::Err(if oracle { Fail::Bad } else { Fail::Unknown });
    };
    let b: Vec<char> = s.trim_start().chars().collect();
    let mut i = 0;
    let (mut y, mut m, mut d, mut h, mut mi, mut sec, mut us) = (None, None, None, 0, 0, 0, 0i64);
    let (mut pm, mut h12) = (None, false);
    let bad = Val::Err(Fail::BadDate);
    for (k, p) in ps.iter().enumerate() {
        match p {
            Piece::Lit(l) => {
                for c in l.chars() {
                    if c.is_whitespace() || c.is_ascii_punctuation() {
                        // Punctuation in the model may be missing or another mark in the text.
                        if i < b.len() && (b[i].is_ascii_punctuation() || b[i].is_whitespace()) {
                            i += 1;
                        }
                    } else if i < b.len() && (b[i] == c || !oracle && !b[i].is_ascii_digit()) {
                        i += 1;
                    } else if oracle || i < b.len() {
                        return bad;
                    }
                }
            }
            Piece::Field(f, ..) => {
                while i < b.len() && b[i].is_whitespace() {
                    i += 1;
                }
                let w = match f {
                    F::Year(w) => *w as usize,
                    F::Rrrr => 4,
                    F::Rr | F::Month2 | F::Day2 | F::H24 | F::H12 | F::Minute | F::Second => 2,
                    F::Frac(w) => *w as usize,
                    F::Meridiem(_) => {
                        let t: String = b[i..].iter().filter(|c| **c != '.').take(2).collect::<String>().to_ascii_uppercase();
                        pm = match t.as_str() {
                            "AM" => Some(false),
                            "PM" => Some(true),
                            _ => return bad,
                        };
                        i = (i + 2).min(b.len());
                        continue;
                    }
                    F::MonthName | F::MonthAbbr => {
                        let t: String = b[i..].iter().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
                        let Some(k) = MON.iter().position(|n| t == n.to_ascii_lowercase() || t == n[..3].to_ascii_lowercase()) else {
                            return bad;
                        };
                        m = Some(k as i64 + 1);
                        i += t.len();
                        continue;
                    }
                    _ => return Val::Err(Fail::Unknown),
                };
                // PostgreSQL reads a year of four digits as far as digits go when nothing follows it.
                let greedy = !oracle && matches!(f, F::Year(4)) && !matches!(ps.get(k + 1), Some(Piece::Field(..)));
                let mut v = 0i64;
                let from = i;
                while i < b.len() && (i - from < w || greedy) && b[i].is_ascii_digit() {
                    v = v * 10 + b[i] as i64 - '0' as i64;
                    i += 1;
                    if i - from > 9 {
                        return bad;
                    }
                }
                let n = i - from;
                if n == 0 {
                    if i < b.len() || oracle && !matches!(f, F::H24 | F::Minute | F::Second | F::Frac(_) | F::H12) {
                        return bad;
                    }
                    continue;
                }
                match f {
                    F::Year(4) | F::Rrrr if n == 4 => y = Some(v),
                    F::Rr | F::Rrrr if n <= 2 => y = Some(if v < 50 { 2000 + v } else { 1900 + v }),
                    F::Year(4) if oracle => y = Some(v),
                    F::Year(2) if n <= 2 => y = Some(if oracle { civil(now.div_euclid(DAY)).0 / 100 * 100 + v } else if v < 70 { 2000 + v } else { 1900 + v }),
                    F::Year(_) | F::Rrrr | F::Rr => return Val::Err(Fail::Unknown),
                    F::Month2 => m = Some(v),
                    F::Day2 => d = Some(v),
                    F::H24 => h = v,
                    F::H12 => {
                        h = v;
                        h12 = true;
                    }
                    F::Minute => mi = v,
                    F::Second => sec = v,
                    _ => us = v * 10i64.pow(6 - n as u32),
                }
            }
        }
    }
    if b[i.min(b.len())..].iter().any(|c| !c.is_whitespace()) && oracle {
        return bad;
    }
    if h12 {
        if !(1..=12).contains(&h) {
            return bad;
        }
        h = h % 12 + if pm == Some(true) { 12 } else { 0 };
    }
    let (ny, nm, _) = civil(now.div_euclid(DAY));
    let (y, m, d) = if oracle { (y.unwrap_or(ny), m.unwrap_or(nm), d.unwrap_or(1)) } else {
        match y {
            Some(y) => (y, m.unwrap_or(1), d.unwrap_or(1)),
            None => return Val::Err(Fail::Unknown),
        }
    };
    if h > 23 || mi > 59 || sec > 59 {
        return bad;
    }
    match date(y, m, d) {
        Some(t) => Val::Time(t + ((h * 60 + mi) * 60 + sec) * 1_000_000 + us),
        None => bad,
    }
}

/// `TO_CHAR(number, fmt)` for models of `9 0 , . D G FM S MI`.
pub fn num_to_char(v: Dec, fmt: &str, oracle: bool) -> Val {
    let up = fmt.to_ascii_uppercase();
    let (mut body, mut fm) = (up.trim(), false);
    if let Some(r) = body.strip_prefix("FM") {
        (body, fm) = (r, true);
    }
    let (mut lead_s, mut tail_s, mut mi) = (false, false, false);
    if let Some(r) = body.strip_prefix('S') {
        (body, lead_s) = (r, true);
    } else if let Some(r) = body.strip_suffix('S') {
        (body, tail_s) = (r, true);
    } else if let Some(r) = body.strip_suffix("MI") {
        (body, mi) = (r, true);
    }
    let norm: String = body.chars().map(|c| match c { 'D' => '.', 'G' => ',', c => c }).collect();
    if norm.is_empty() || !norm.bytes().all(|b| matches!(b, b'9' | b'0' | b',' | b'.')) || norm.matches('.').count() > 1 {
        return Val::Err(Fail::Unknown);
    }
    let (ip, fp) = norm.split_once('.').unwrap_or((&norm, ""));
    let has_dot = norm.contains('.');
    let Some(r) = v.round(fp.len() as i32) else { return Val::Err(Fail::Unknown) };
    let neg = r.c < 0;
    let t = r.abs().text_pg();
    let (id, fd) = t.split_once('.').unwrap_or((&t, ""));
    let id = if id == "0" { "" } else { id };
    let slots = ip.bytes().filter(|b| *b != b',').count();
    if id.len() > slots {
        // Too wide: number signs.
        if oracle {
            let w = norm.len() + 1;
            return Val::str(&"#".repeat(w));
        }
        let hashes: String = norm.chars().map(|c| if c == '9' || c == '0' { '#' } else { c }).collect();
        let sign = if fm || lead_s || tail_s || mi { "" } else { if neg { "-" } else { " " } };
        return if lead_s || tail_s || mi { Val::Err(Fail::Unknown) } else { Val::str(&format!("{sign}{hashes}")) };
    }
    // Digits from the right; the first `0` of the model forces every place after it.
    let first0 = ip.bytes().filter(|b| *b != b',').position(|b| b == b'0');
    let mut out = String::new();
    let (mut k, mut begun) = (0, false);
    for c in ip.chars() {
        if c == ',' {
            out.push(if begun { ',' } else { ' ' });
            continue;
        }
        let from_right = slots - k;
        let digit = if from_right <= id.len() { Some(id.as_bytes()[id.len() - from_right] as char) } else { None };
        let forced = first0.is_some_and(|z| k >= z);
        match digit {
            Some(d) => {
                out.push(d);
                begun = true;
            }
            None if forced => {
                out.push('0');
                begun = true;
            }
            None => out.push(' '),
        }
        k += 1;
    }
    // A whole part of nothing: a lone 0 is written unless decimals follow.
    if !begun && (!has_dot || fp.is_empty()) {
        if let Some(p) = out.rfind(' ') {
            out.replace_range(p..p + 1, "0");
        }
        begun = true;
    } else if !begun && r.c == 0 && fm && fp.bytes().all(|b| b == b'9') {
        // FM drops the decimals as well: something must be left.
        if let Some(p) = out.rfind(' ') {
            out.replace_range(p..p + 1, "0");
        }
        begun = true;
    }
    let _ = begun;
    let mut frac = fd.to_string();
    if fm {
        // Trailing zeros in `9` places go.
        let keep = fp.rfind('0').map_or(0, |p| p + 1);
        while frac.len() > keep && frac.ends_with('0') {
            frac.pop();
        }
    }
    let ndigits = out.trim_start().to_string();
    let pad = out.len() - ndigits.len();
    let sign = if lead_s { if neg { "-" } else { "+" } } else if tail_s || mi { "" } else if neg { "-" } else if fm { "" } else { " " };
    let mut o = String::new();
    if !fm {
        o.push_str(&" ".repeat(pad));
    }
    o.push_str(sign);
    o.push_str(&ndigits);
    if has_dot {
        o.push('.');
        o.push_str(&frac);
    }
    if tail_s {
        o.push(if neg { '-' } else { '+' });
    }
    if mi {
        o.push_str(if neg { "-" } else if fm { "" } else { " " });
    }
    Val::str(&o)
}

/// Text as a number: blanks around it are allowed, nothing else.
pub fn text_to_num(s: &str) -> Option<Dec> {
    Dec::parse(s.trim_matches([' ', '\t', '\n', '\r']))
}

/// `TO_NUMBER(text, fmt)` for models of `9 0 , .`: the digits without the group marks.
pub fn text_to_num_fmt(s: &str, fmt: &str, _oracle: bool) -> Val {
    if !fmt.to_ascii_uppercase().trim_start_matches("FM").bytes().all(|b| matches!(b, b'9' | b'0' | b',' | b'.' | b'G' | b'D')) {
        return Val::Err(Fail::Unknown);
    }
    let t: String = s.trim().chars().filter(|c| *c != ',').collect();
    match Dec::parse(&t) {
        Some(d) => Val::Num(d),
        None => Val::Err(Fail::BadNumber),
    }
}

/// Last day of the month, time of day kept.
pub fn last_day(t: i64) -> i64 {
    let (y, m, _) = civil(t.div_euclid(DAY));
    days(y, m, month_len(y, m)) * DAY + t.rem_euclid(DAY)
}

/// `TRUNC(time, unit)`: `None` for a unit this module does not know.
pub fn trunc_time(t: i64, unit: &str, oracle: bool) -> Option<i64> {
    let day = t.div_euclid(DAY);
    let (y, m, _) = civil(day);
    let hour = 3_600_000_000;
    let u = unit.to_ascii_uppercase();
    Some(match (u.as_str(), oracle) {
        ("DDD" | "DD" | "J", true) | ("DAY", false) => day * DAY,
        ("MONTH" | "MON" | "MM" | "RM", true) | ("MONTH", false) => days(y, m, 1) * DAY,
        ("SYYYY" | "YYYY" | "YEAR" | "SYEAR" | "YYY" | "YY" | "Y", true) | ("YEAR", false) => days(y, 1, 1) * DAY,
        ("Q", true) | ("QUARTER", false) => days(y, (m - 1) / 3 * 3 + 1, 1) * DAY,
        ("IW", true) | ("WEEK", false) => (day - (day + 3).rem_euclid(7)) * DAY,
        ("DAY" | "DY" | "D", true) => (day - dow(day)) * DAY,
        ("WW", true) => (day - (day - days(y, 1, 1)) % 7) * DAY,
        ("W", true) => (day - (civil(day).2 - 1) % 7) * DAY,
        ("HH" | "HH12" | "HH24", true) | ("HOUR", false) => t.div_euclid(hour) * hour,
        ("MI", true) | ("MINUTE", false) => t.div_euclid(60_000_000) * 60_000_000,
        ("SECOND", false) => t.div_euclid(1_000_000) * 1_000_000,
        _ => return None,
    })
}
