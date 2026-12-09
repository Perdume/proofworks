//! strftime-family dialects: glibc 2.39 (C), Python 3.13, Ruby 3.3, PHP 8.3.
//!
//! `glibc` is a line-by-line port of `time/strftime_l.c` for the C locale
//! (flags `_ - 0 ^ #`, field width, `E`/`O` modifiers, `add`/`cpy` padding,
//! sub-formats, unknown conversions copied with their padding). Python and
//! PHP run on that port with the inputs those runtimes hand to libc; Ruby has
//! its own port of `strftime.c`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::civil::Moment;
use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Weeks, Width, ZoneNames, ZoneStyle, fmt_offset};
use crate::{Dialect, Locale, PatternError, RenderError, Token, TokenKind};

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// What the C library sees in `struct tm` (plus what `mktime` returns).
struct Tm<'a> {
    m: &'a Moment,
    gmtoff: i32,
    zone: &'a str,
    /// `%s`: `mktime` of the broken-down time in the process zone.
    epoch: i64,
    /// `wcsftime` (Python) rather than `strftime`: `%Z` ignores case flags
    /// and the `-` flag suppresses its width.
    wide: bool,
}

impl Tm<'_> {
    fn wday0(&self) -> i64 {
        (self.m.wday % 7) as i64
    }
    fn yday0(&self) -> i64 {
        self.m.yday as i64 - 1
    }
    fn hour12(&self) -> i64 {
        match self.m.hour {
            0 => 12,
            h if h > 12 => h as i64 - 12,
            h => h as i64,
        }
    }
}

struct Out<'a> {
    s: &'a mut String,
}

impl Out<'_> {
    /// glibc `add`: pad to `width` with '0' (pad `0`) or spaces, then `s`.
    fn add(&mut self, s: &str, width: i64, pad: u8, lower: bool, upper: bool) {
        let n = s.len() as i64;
        let delta = width - n;
        if delta > 0 {
            let c = if pad == b'0' { '0' } else { ' ' };
            for _ in 0..delta {
                self.s.push(c);
            }
        }
        if lower {
            self.s.push_str(&s.to_ascii_lowercase());
        } else if upper {
            self.s.push_str(&s.to_ascii_uppercase());
        } else {
            self.s.push_str(s);
        }
    }
}

/// glibc `do_number` / `do_number_sign_and_padding`.
fn number(o: &mut Out, digits: i64, v: i64, width: i64, pad: u8) {
    let neg = v < 0;
    let mut buf = format!("{}", v.unsigned_abs());
    if neg {
        buf.insert(0, '-');
    }
    let mut width = width;
    if pad != b'-' {
        let padding = digits - buf.len() as i64;
        if padding > 0 {
            if pad == b'_' {
                for _ in 0..padding {
                    o.s.push(' ');
                }
                width = if width > padding { width - padding } else { 0 };
            } else {
                if neg {
                    o.s.push('-');
                    buf.remove(0);
                }
                for _ in 0..padding {
                    o.s.push('0');
                }
                width = 0;
            }
        }
    }
    o.add(&buf, width, pad, false, false);
}

fn iso_week_days(yday: i64, wday: i64) -> i64 {
    // ISO_WEEK_START_WDAY = 1 (Monday), ISO_WEEK1_WDAY = 4 (Thursday),
    // YDAY_MINIMUM = -366.
    let big = (366 / 7 + 2) * 7;
    yday - (yday - wday + 4 + big) % 7 + 4 - 1
}

fn iso_week(t: &Tm) -> (i64, i64) {
    let mut year = t.m.year;
    let leap = |y: i64| crate::civil::is_leap(y) as i64;
    let mut days = iso_week_days(t.yday0(), t.wday0());
    if days < 0 {
        year -= 1;
        days = iso_week_days(t.yday0() + 365 + leap(year), t.wday0());
    } else {
        let d = iso_week_days(t.yday0() - (365 + leap(year)), t.wday0());
        if d >= 0 {
            year += 1;
            days = d;
        }
    }
    (year, days / 7 + 1)
}

fn glibc(f: &[char], t: &Tm, out: &mut String) {
    let mut o = Out { s: out };
    let mut i = 0;
    while i < f.len() {
        if f[i] != '%' {
            o.s.push(f[i]);
            i += 1;
            continue;
        }
        let start = i;
        let mut pad = 0u8;
        let mut upper = false;
        let mut lower = false;
        let mut change_case = false;
        let mut j = i + 1;
        loop {
            match f.get(j) {
                Some(&c @ ('_' | '-' | '0')) => pad = c as u8,
                Some('^') => upper = true,
                Some('#') => change_case = true,
                _ => break,
            }
            j += 1;
        }
        let mut width: i64 = -1;
        if f.get(j).is_some_and(|c| c.is_ascii_digit()) {
            width = 0;
            while let Some(d) = f.get(j).and_then(|c| c.to_digit(10)) {
                width = (width * 10 + d as i64).min(i32::MAX as i64);
                j += 1;
            }
        }
        let modifier = match f.get(j) {
            Some(&c @ ('E' | 'O')) => {
                j += 1;
                c
            }
            _ => '\0',
        };
        let conv = f.get(j).copied().unwrap_or('\0');
        macro_rules! num {
            ($d:expr, $v:expr) => {{
                let digits = if $d > width { $d } else { width };
                number(&mut o, digits, $v, width, pad)
            }};
        }
        macro_rules! num_space {
            ($d:expr, $v:expr) => {{
                if pad != b'0' && pad != b'-' {
                    pad = b'_';
                }
                num!($d, $v)
            }};
        }
        let sub = |o: &mut Out, sf: &str, upper: bool, width: i64, pad: u8| {
            let mut tmp = String::new();
            let chars: Vec<char> = sf.chars().collect();
            glibc(&chars, t, &mut tmp);
            o.add(&tmp, width, pad, false, upper);
        };
        match conv {
            '%' if modifier == '\0' => o.add("%", width, pad, false, false),
            'a' | 'A' if modifier == '\0' => {
                if change_case {
                    upper = true;
                    lower = false;
                }
                let d = DAYS[t.wday0() as usize];
                o.add(if conv == 'a' { &d[..3] } else { d }, width, pad, lower, upper);
            }
            'b' | 'h' | 'B' if modifier != 'E' => {
                if change_case {
                    upper = true;
                    lower = false;
                }
                let mname = MONTHS[t.m.month as usize - 1];
                o.add(if conv == 'B' { mname } else { &mname[..3] }, width, pad, lower, upper);
            }
            'c' if modifier != 'O' => sub(&mut o, "%a %b %e %H:%M:%S %Y", upper, width, pad),
            'C' => num!(1, t.m.year.div_euclid(100)),
            'x' if modifier != 'O' => sub(&mut o, "%m/%d/%y", upper, width, pad),
            'D' if modifier == '\0' => sub(&mut o, "%m/%d/%y", upper, width, pad),
            'd' if modifier != 'E' => num!(2, t.m.day as i64),
            'e' if modifier != 'E' => num_space!(2, t.m.day as i64),
            'F' if modifier == '\0' => sub(&mut o, "%Y-%m-%d", upper, width, pad),
            'H' if modifier != 'E' => num!(2, t.m.hour as i64),
            'I' if modifier != 'E' => num!(2, t.hour12()),
            'k' if modifier != 'E' => num_space!(2, t.m.hour as i64),
            'l' if modifier != 'E' => num_space!(2, t.hour12()),
            'j' if modifier != 'E' => num!(3, t.m.yday as i64),
            'M' if modifier != 'E' => num!(2, t.m.minute as i64),
            'm' if modifier != 'E' => num!(2, t.m.month as i64),
            'n' => o.add("\n", width, pad, false, false),
            'P' | 'p' => {
                if conv == 'P' {
                    lower = true;
                }
                if change_case {
                    upper = false;
                    lower = true;
                }
                o.add(if t.m.hour > 11 { "PM" } else { "AM" }, width, pad, lower, upper);
            }
            'R' => sub(&mut o, "%H:%M", upper, width, pad),
            'r' => sub(&mut o, "%I:%M:%S %p", upper, width, pad),
            'S' if modifier != 'E' => num!(2, t.m.second as i64),
            's' => {
                // digits = 1: padding comes from `add` only.
                let s = format!("{}", t.epoch);
                o.add(&s, width, pad, false, false);
            }
            'X' if modifier != 'O' => sub(&mut o, "%H:%M:%S", upper, width, pad),
            'T' => sub(&mut o, "%H:%M:%S", upper, width, pad),
            't' => o.add("\t", width, pad, false, false),
            'u' => num!(1, (t.wday0() - 1 + 7) % 7 + 1),
            'U' if modifier != 'E' => num!(2, (t.yday0() - t.wday0() + 7) / 7),
            'V' | 'g' | 'G' if modifier != 'E' => {
                let (year, week) = iso_week(t);
                match conv {
                    'g' => num!(2, (year % 100 + 100) % 100),
                    'G' => num!(1, year),
                    _ => num!(2, week),
                }
            }
            'W' if modifier != 'E' => num!(2, (t.yday0() - (t.wday0() - 1 + 7) % 7 + 7) / 7),
            'w' if modifier != 'E' => num!(1, t.wday0()),
            'Y' if modifier != 'O' => num!(1, t.m.year),
            'y' => num!(2, (t.m.year % 100 + 100) % 100),
            'Z' => {
                if change_case {
                    upper = false;
                    lower = true;
                }
                if t.wide {
                    let w = if pad == b'-' || width < 0 { 0 } else { width };
                    let n = t.zone.chars().count() as i64;
                    for _ in n..w {
                        o.s.push(if pad == b'0' || pad == b'+' { '0' } else { ' ' });
                    }
                    o.s.push_str(t.zone);
                } else {
                    o.add(t.zone, width, pad, lower, upper);
                }
            }
            'z' => {
                let mut diff = t.gmtoff as i64;
                if diff < 0 {
                    o.add("-", width, pad, false, false);
                    diff = -diff;
                } else {
                    o.add("+", width, pad, false, false);
                }
                diff /= 60;
                num!(4, (diff / 60) * 100 + diff % 60);
            }
            '\0' => {
                // '%' (with flags) at the end: copied through.
                let s: String = f[start..j].iter().collect();
                o.add(&s, width, pad, lower, upper);
                i = j;
                continue;
            }
            '%' => {
                // `%E%` / `%^O%`: glibc's bad_format copies back to the
                // nearest '%', which is the conversion character itself.
                o.add("%", width, pad, lower, upper);
            }
            _ => {
                // Unknown conversion: copied through, padded and recased.
                let s: String = f[start..j + 1].iter().collect();
                o.add(&s, width, pad, lower, upper);
            }
        }
        i = j + 1;
    }
}

// --------------------------------------------------------------- Python

/// `wrap_strftime` of CPython 3.13 `_datetimemodule.c`: `%z`, `%:z`, `%Z`
/// and `%f` are replaced before the format reaches `wcsftime`.
fn python_wrap(f: &[char], m: &Moment) -> Vec<char> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < f.len() {
        let c = f[i];
        i += 1;
        if c != '%' {
            out.push(c);
            continue;
        }
        let Some(&ch) = f.get(i) else {
            out.push('%');
            continue;
        };
        i += 1;
        match ch {
            'z' => out.extend(python_offset(m.offset, "").chars()),
            ':' if f.get(i) == Some(&'z') => {
                i += 1;
                out.extend(python_offset(m.offset, ":").chars());
            }
            'Z' => out.extend(m.abbr.replace('%', "%%").chars()),
            'f' => out.extend(format!("{:06}", m.nanos / 1000).chars()),
            _ => {
                out.push('%');
                out.push(ch);
            }
        }
    }
    out
}

fn python_offset(off: i32, sep: &str) -> String {
    let sign = if off < 0 { '-' } else { '+' };
    let a = off.unsigned_abs();
    let (h, m, s) = (a / 3600, a / 60 % 60, a % 60);
    let mut r = format!("{sign}{h:02}{sep}{m:02}");
    if s != 0 {
        r.push_str(&format!("{sep}{s:02}"));
    }
    r
}

// ----------------------------------------------------------------- Ruby

const RUBY_UPPER: u8 = 1;
const RUBY_LOWER: u8 = 2;
const RUBY_CHCASE: u8 = 4;
const RUBY_LEFT: u8 = 8;

fn ruby_case(s: &str, flags: u8) -> String {
    match flags & (RUBY_UPPER | RUBY_LOWER) {
        RUBY_UPPER => s.to_ascii_uppercase(),
        RUBY_LOWER => s.to_ascii_lowercase(),
        _ => String::from(s),
    }
}

fn ruby_week(yday0: i64, wday: i64, first: i64) -> i64 {
    let mut w = wday;
    if first == 1 {
        w = if w == 0 { 6 } else { w - 1 };
    }
    (yday0 + 7 - w) / 7
}

/// Port of Ruby 3.3 `rb_strftime_with_timespec`. `Err(())` where Ruby
/// raises `ArgumentError` (a conversion cut off by the end of the format).
fn ruby(f: &[char], m: &Moment, out: &mut String) -> Result<(), ()> {
    let wday0 = (m.wday % 7) as i64;
    let yday0 = m.yday as i64 - 1;
    let mut i = 0;
    while i < f.len() {
        if f[i] != '%' {
            out.push(f[i]);
            i += 1;
            continue;
        }
        let sp = i;
        let mut precision: i64 = -1;
        let mut flags = 0u8;
        let mut padding = '\0';
        let mut colons = 0;
        let mut k = i;
        // FMT(def_pad, def_prec, value)
        let fmt = |out: &mut String, precision: i64, flags: u8, padding: char, def_pad: char, def_prec: i64, v: i64| {
            let p = if flags & RUBY_LEFT != 0 {
                1
            } else if precision <= 0 {
                def_prec
            } else {
                precision
            };
            let zero = padding == '0' || (padding == '\0' && def_pad == '0');
            let digits = format!("{}", v.unsigned_abs());
            let len = digits.len() as i64 + (v < 0) as i64;
            if zero {
                if v < 0 {
                    out.push('-');
                }
                for _ in len..p {
                    out.push('0');
                }
            } else {
                for _ in len..p {
                    out.push(' ');
                }
                if v < 0 {
                    out.push('-');
                }
            }
            out.push_str(&digits);
        };
        let text: Option<String>;
        loop {
            k += 1;
            if k >= f.len() {
                return Err(());
            }
            let c = f[k];
            match c {
                '-' | '^' | '#' | '_' => {
                    if precision > 0 {
                        text = Some(f[sp..=k].iter().collect());
                        precision = -1;
                        flags = 0;
                        break;
                    }
                    match c {
                        '-' => {
                            flags |= RUBY_LEFT;
                            padding = '\0';
                            precision = 0;
                        }
                        '^' => flags |= RUBY_UPPER,
                        '#' => flags |= RUBY_CHCASE,
                        _ => padding = ' ',
                    }
                    continue;
                }
                ':' => {
                    let mut n = 1;
                    let mut ok = false;
                    while n <= 3 {
                        if k + n >= f.len() {
                            break;
                        }
                        if f[k + n] == 'z' {
                            ok = true;
                            break;
                        }
                        if f[k + n] != ':' {
                            break;
                        }
                        n += 1;
                    }
                    if !ok && n <= 3 {
                        text = Some(f[sp..=k].iter().collect());
                        precision = -1;
                        flags = 0;
                        break;
                    }
                    colons = n;
                    k += n - 1;
                    continue;
                }
                '0'..='9' => {
                    if c == '0' {
                        padding = '0';
                    }
                    let mut v: i64 = 0;
                    while k < f.len() && f[k].is_ascii_digit() {
                        v = v * 10 + f[k].to_digit(10).unwrap() as i64;
                        if v > i32::MAX as i64 {
                            v = i64::MAX;
                        }
                        k += 1;
                    }
                    k -= 1;
                    if v > i32::MAX as i64 {
                        text = Some(f[sp..=k].iter().collect());
                        precision = -1;
                        flags = 0;
                        break;
                    }
                    precision = v;
                    continue;
                }
                'E' | 'O' => {
                    let allowed = if c == 'E' { "cCxXyY" } else { "deHkIlmMSuUVwWy" };
                    if k + 1 < f.len() && allowed.contains(f[k + 1]) {
                        continue;
                    }
                    text = Some(f[sp..=k].iter().collect());
                    precision = -1;
                    flags = 0;
                    break;
                }
                _ => {}
            }
            // A conversion character.
            let sub = |out: &mut String, sf: &str, precision: i64, flags: u8, padding: char| -> Result<(), ()> {
                let mut tmp = String::new();
                let chars: Vec<char> = sf.chars().collect();
                ruby(&chars, m, &mut tmp)?;
                let tmp = ruby_case(&tmp, flags);
                let n = tmp.len() as i64;
                for _ in n..precision {
                    out.push(if padding != '\0' { padding } else { ' ' });
                }
                out.push_str(&tmp);
                Ok(())
            };
            match c {
                '%' => text = Some(String::from("%")),
                'a' | 'A' | 'b' | 'h' | 'B' => {
                    if flags & RUBY_CHCASE != 0 {
                        flags &= !(RUBY_LOWER | RUBY_CHCASE);
                        flags |= RUBY_UPPER;
                    }
                    let s = match c {
                        'a' => &DAYS[wday0 as usize][..3],
                        'A' => DAYS[wday0 as usize],
                        'B' => MONTHS[m.month as usize - 1],
                        _ => &MONTHS[m.month as usize - 1][..3],
                    };
                    text = Some(String::from(s));
                }
                'p' | 'P' => {
                    if (c == 'p' && flags & RUBY_CHCASE != 0) || (c == 'P' && flags & (RUBY_CHCASE | RUBY_UPPER) == 0) {
                        flags &= !(RUBY_UPPER | RUBY_CHCASE);
                        flags |= RUBY_LOWER;
                    }
                    text = Some(String::from(if m.hour < 12 { "AM" } else { "PM" }));
                }
                'Z' => {
                    if flags & RUBY_CHCASE != 0 {
                        flags &= !(RUBY_UPPER | RUBY_CHCASE);
                        flags |= RUBY_LOWER;
                    }
                    text = Some(m.abbr.clone());
                }
                'n' | 't' => text = Some(String::from(if c == 'n' { "\n" } else { "\t" })),
                'c' | 'x' | 'X' | 'D' | 'r' | 'R' | 'T' | 'v' | 'F' => {
                    let sf = match c {
                        'c' => "%a %b %e %H:%M:%S %Y",
                        'x' | 'D' => "%m/%d/%y",
                        'X' | 'T' => "%H:%M:%S",
                        'r' => "%I:%M:%S %p",
                        'R' => "%H:%M",
                        'v' => "%e-%^b-%4Y",
                        _ => "%Y-%m-%d",
                    };
                    sub(out, sf, precision, flags, padding)?;
                    text = None;
                }
                'd' | 'H' | 'I' | 'j' | 'm' | 'M' | 'S' | 'U' | 'w' | 'W' | 'y' | 'Y' | 'e' | 'k' | 'l' | 'C' | 'V' | 'u' | 'G' | 'g' | 's' => {
                    let (def_pad, def_prec, v) = match c {
                        'd' => ('0', 2, m.day as i64),
                        'H' => ('0', 2, m.hour as i64),
                        'I' => ('0', 2, ((m.hour as i64 + 11) % 12) + 1),
                        'j' => ('0', 3, m.yday as i64),
                        'm' => ('0', 2, m.month as i64),
                        'M' => ('0', 2, m.minute as i64),
                        'S' => ('0', 2, m.second as i64),
                        'U' => ('0', 2, ruby_week(yday0, wday0, 0)),
                        'w' => ('0', 1, wday0),
                        'W' => ('0', 2, ruby_week(yday0, wday0, 1)),
                        'y' => ('0', 2, m.year.rem_euclid(100)),
                        'Y' => ('0', if m.year >= 0 { 4 } else { 5 }, m.year),
                        'e' => (' ', 2, m.day as i64),
                        'k' => (' ', 2, m.hour as i64),
                        'l' => (' ', 2, ((m.hour as i64 + 11) % 12) + 1),
                        'C' => ('0', 2, m.year.div_euclid(100)),
                        'V' => ('0', 2, m.week_date(crate::civil::WeekRule::ISO).1 as i64),
                        'u' => ('0', 1, if wday0 == 0 { 7 } else { wday0 }),
                        'G' => {
                            let y = m.week_date(crate::civil::WeekRule::ISO).0;
                            ('0', if y >= 0 { 4 } else { 5 }, y)
                        }
                        'g' => ('0', 2, m.week_date(crate::civil::WeekRule::ISO).0.rem_euclid(100)),
                        _ => ('0', 1, m.secs),
                    };
                    fmt(out, precision, flags, padding, def_pad, def_prec, v);
                    text = None;
                }
                'L' | 'N' => {
                    let w = if c == 'L' { 3 } else { 9 };
                    let p = if precision <= 0 { w } else { precision };
                    let ns = format!("{:09}", m.nanos);
                    if p > 9 {
                        out.push_str(&ns);
                        for _ in 9..p {
                            out.push('0');
                        }
                    } else {
                        out.push_str(&ns[..p as usize]);
                    }
                    text = None;
                }
                'z' => {
                    let mut off = m.offset as i64;
                    let sign = if off < 0 {
                        off = -off;
                        -1
                    } else {
                        1
                    };
                    let p;
                    match colons {
                        0 => p = if precision <= 5 { 2 } else { precision - 3 },
                        1 => p = if precision <= 6 { 2 } else { precision - 4 },
                        2 => p = if precision <= 9 { 2 } else { precision - 7 },
                        3 => {
                            p = if off % 3600 == 0 {
                                if precision <= 3 { 2 } else { precision - 1 }
                            } else if off % 60 == 0 {
                                if precision <= 6 { 2 } else { precision - 4 }
                            } else if precision <= 9 {
                                2
                            } else {
                                precision - 7
                            }
                        }
                        _ => {
                            // "%::::z": unknown, copied up to the last colon.
                            text = Some(f[sp..k].iter().collect());
                            k -= 1;
                            precision = -1;
                            flags = 0;
                            break;
                        }
                    }
                    let h = sign * (off / 3600);
                    let mut s = if padding == ' ' {
                        let body = format!("{}{}", if h < 0 { '-' } else { '+' }, h.unsigned_abs());
                        let mut r = String::new();
                        for _ in body.len() as i64..p + 1 {
                            r.push(' ');
                        }
                        r.push_str(&body);
                        r
                    } else {
                        format!("{}{:0w$}", if h < 0 { '-' } else { '+' }, h.unsigned_abs(), w = p as usize)
                    };
                    if sign < 0 && off < 3600 {
                        // "-00:30": the sign of a zero hour.
                        let at = if padding == ' ' { s.len() - 2 } else { 0 };
                        s.replace_range(at..at + 1, "-");
                    }
                    out.push_str(&s);
                    off %= 3600;
                    if !(colons == 3 && off == 0) {
                        if colons >= 1 {
                            out.push(':');
                        }
                        out.push_str(&format!("{:02}", off / 60));
                        off %= 60;
                        if !(colons == 3 && off == 0) && colons >= 2 {
                            out.push(':');
                            out.push_str(&format!("{:02}", off));
                        }
                    }
                    text = None;
                }
                _ => {
                    text = Some(f[sp..=k].iter().collect());
                    precision = -1;
                    flags = 0;
                }
            }
            break;
        }
        if let Some(s) = text {
            if !s.is_empty() {
                let n = s.len() as i64;
                if flags & RUBY_LEFT == 0 && precision > n {
                    for _ in n..precision {
                        out.push(if padding != '\0' { padding } else { ' ' });
                    }
                }
                out.push_str(&ruby_case(&s, flags));
            }
        }
        let _ = padding;
        i = k + 1;
    }
    Ok(())
}

// ----------------------------------------------------------------- entry

pub(crate) fn render(d: Dialect, p: &str, m: &Moment, _locale: Locale) -> Result<String, RenderError> {
    let f: Vec<char> = p.chars().collect();
    let mut out = String::new();
    match d {
        Dialect::Ruby => {
            ruby(&f, m, &mut out).map_err(|_| RenderError::Pattern(ruby_error(p)))?;
        }
        Dialect::Python => {
            let wrapped = python_wrap(&f, m);
            let t = Tm { m, gmtoff: 0, zone: PROCESS_ZONE, epoch: wall_epoch(m), wide: true };
            glibc(&wrapped, &t, &mut out);
        }
        Dialect::Php => {
            let t = Tm { m, gmtoff: m.offset, zone: &m.abbr, epoch: wall_epoch(m), wide: false };
            glibc(&f, &t, &mut out);
        }
        _ => {
            let t = Tm { m, gmtoff: m.offset, zone: &m.abbr, epoch: m.secs, wide: false };
            glibc(&f, &t, &mut out);
        }
    }
    Ok(out)
}

/// `mktime` of the local wall clock in a UTC process with `tm_isdst` set
/// as Python and PHP set it: glibc moves a daylight-saving wall time back
/// one hour (always one hour, whatever the zone's daylight shift).
pub(crate) fn wall_epoch(m: &Moment) -> i64 {
    m.secs + m.offset as i64 - if m.summer { 3600 } else { 0 }
}

/// The process time zone Python's and PHP's `%s` (and Python's flagged
/// `%Z`) fall back to. The recorded oracles ran with `TZ=UTC`.
pub(crate) const PROCESS_ZONE: &str = "UTC";

fn ruby_error(p: &str) -> PatternError {
    let at = p.rfind('%').unwrap_or(0);
    PatternError { dialect: Dialect::Ruby, at, message: format!("invalid format: {p:?} (a conversion is cut off by the end of the format)") }
}

// --------------------------------------------------------------- tokens

/// One `%` conversion as written.
#[derive(Clone, Debug)]
pub(crate) struct Conv {
    pub start: usize,
    pub end: usize,
    pub flags: String,
    pub width: Option<u64>,
    pub colons: usize,
    pub modifier: Option<char>,
    /// None: the format ends inside the conversion (or, in Ruby, an E/O
    /// modifier or a colon is followed by '%').
    pub conv: Option<char>,
}

/// Split into literal runs and conversions as glibc scans them (Ruby's
/// scan differs only in where an unknown sequence ends, which `tokens`
/// reports through the conversion's meaning).
pub(crate) fn scan(p: &str, ruby: bool) -> Vec<Result<Conv, (usize, usize)>> {
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].1 != '%' {
            let s = i;
            while i < cs.len() && cs[i].1 != '%' {
                i += 1;
            }
            out.push(Err((cs[s].0, end_of(i))));
            continue;
        }
        let s = i;
        let mut j = i + 1;
        let mut flags = String::new();
        while let Some(&(_, c)) = cs.get(j) {
            if matches!(c, '_' | '-' | '0' | '^' | '#') {
                flags.push(c);
                j += 1;
            } else {
                break;
            }
        }
        let mut width = None;
        while let Some(d) = cs.get(j).and_then(|x| x.1.to_digit(10)) {
            width = Some(width.unwrap_or(0u64).saturating_mul(10).saturating_add(d as u64));
            j += 1;
        }
        let mut colons = 0;
        while cs.get(j).map(|x| x.1) == Some(':') {
            colons += 1;
            j += 1;
        }
        let mut modifier = None;
        if let Some(&(_, c @ ('E' | 'O'))) = cs.get(j) {
            modifier = Some(c);
            j += 1;
        }
        let conv = cs.get(j).map(|x| x.1);
        // Ruby ends a modified or colon conversion before a '%' (`%^O%_v`
        // is `%^O` as text, then `%_v`; `%:%1` is `%:`, then a cut-off
        // `%1`); glibc takes the '%' as the conversion.
        if ruby && (modifier.is_some() || colons > 0) && conv == Some('%') {
            out.push(Ok(Conv { start: cs[s].0, end: end_of(j), flags, width, colons, modifier, conv: None }));
            i = j;
            continue;
        }
        let e = if conv.is_some() { j + 1 } else { j };
        out.push(Ok(Conv { start: cs[s].0, end: end_of(e), flags, width, colons, modifier, conv }));
        i = e;
    }
    out
}

fn n(field: NumField, min: u8, pad: Pad) -> Spec {
    Spec::Num { field, min, pad: Some(pad), two_digits: false, sign: Sign::Normal }
}

fn t(field: TextField, width: Width, case: Case) -> Spec {
    Spec::Text { field, width, standalone: false, case, names: Names::Posix }
}

fn lit(s: &str) -> Spec {
    Spec::Literal(String::from(s))
}

/// Meaning of a plain conversion (no flags, width or modifier) in `d`.
fn plain(d: Dialect, c: char) -> Option<TokenKind> {
    use NumField::*;
    let z = Pad::Zero;
    let sp = Pad::Space;
    let two = |field| Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal };
    let f = |s: Spec| Some(TokenKind::Field(s));
    let comp = |v: Vec<Spec>| Some(TokenKind::Composite(v));
    let ruby = d == Dialect::Ruby;
    match c {
        'a' => f(t(TextField::Weekday, Width::Abbreviated, Case::AsIs)),
        'A' => f(t(TextField::Weekday, Width::Wide, Case::AsIs)),
        'b' | 'h' => f(t(TextField::Month, Width::Abbreviated, Case::AsIs)),
        'B' => f(t(TextField::Month, Width::Wide, Case::AsIs)),
        'c' => comp(vec![
            t(TextField::Weekday, Width::Abbreviated, Case::AsIs),
            lit(" "),
            t(TextField::Month, Width::Abbreviated, Case::AsIs),
            lit(" "),
            n(DayOfMonth, 2, sp),
            lit(" "),
            n(Hour23, 2, z),
            lit(":"),
            n(Minute, 2, z),
            lit(":"),
            n(Second, 2, z),
            lit(" "),
            n(Year, 4, z),
        ]),
        'C' => f(n(Century, 2, z)),
        'd' => f(n(DayOfMonth, 2, z)),
        'D' | 'x' => comp(vec![n(Month, 2, z), lit("/"), n(DayOfMonth, 2, z), lit("/"), two(Year)]),
        'e' => f(n(DayOfMonth, 2, sp)),
        'F' => comp(vec![n(Year, 4, z), lit("-"), n(Month, 2, z), lit("-"), n(DayOfMonth, 2, z)]),
        'g' => f(two(WeekYear(Weeks::Iso))),
        'G' => f(n(WeekYear(Weeks::Iso), 4, z)),
        'H' => f(n(Hour23, 2, z)),
        'I' => f(n(Hour12, 2, z)),
        'j' => f(n(DayOfYear, 3, z)),
        'k' => f(n(Hour23, 2, sp)),
        'l' => f(n(Hour12, 2, sp)),
        'm' => f(n(Month, 2, z)),
        'M' => f(n(Minute, 2, z)),
        'n' => Some(TokenKind::Literal(String::from("\n"))),
        'p' => f(t(TextField::AmPm, Width::Abbreviated, Case::AsIs)),
        'P' => f(t(TextField::AmPm, Width::Abbreviated, Case::Lower)),
        'r' => comp(vec![n(Hour12, 2, z), lit(":"), n(Minute, 2, z), lit(":"), n(Second, 2, z), lit(" "), t(TextField::AmPm, Width::Abbreviated, Case::AsIs)]),
        'R' => comp(vec![n(Hour23, 2, z), lit(":"), n(Minute, 2, z)]),
        'S' => f(n(Second, 2, z)),
        's' if matches!(d, Dialect::Python | Dialect::Php) => f(n(EpochSecondsWall, 1, z)),
        's' => f(n(EpochSeconds, 1, z)),
        't' => Some(TokenKind::Literal(String::from("\t"))),
        'T' | 'X' => comp(vec![n(Hour23, 2, z), lit(":"), n(Minute, 2, z), lit(":"), n(Second, 2, z)]),
        'u' => f(n(IsoWeekday, 1, z)),
        'U' => f(n(WeekOfYearSunday0, 2, z)),
        'V' => f(n(WeekOfYear(Weeks::Iso), 2, z)),
        'w' => f(n(Weekday0, 1, z)),
        'W' => f(n(WeekOfYearMonday0, 2, z)),
        'y' => f(two(Year)),
        'Y' => f(n(Year, 4, z)),
        'z' => f(Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: false, minutes: 1, seconds: (d == Dialect::Python) as u8 })),
        'Z' => f(Spec::Zone(ZoneStyle::Abbreviation, ZoneNames::Java)),
        '%' => Some(TokenKind::Literal(String::from("%"))),
        'f' if d == Dialect::Python => f(Spec::Fraction { digits: 6, precision: 6 }),
        'L' if ruby => f(Spec::Fraction { digits: 3, precision: 9 }),
        'N' if ruby => f(Spec::Fraction { digits: 9, precision: 9 }),
        'v' if ruby => comp(vec![n(DayOfMonth, 2, sp), lit("-"), t(TextField::Month, Width::Abbreviated, Case::Upper), lit("-"), n(Year, 4, z)]),
        _ => None,
    }
}

/// Is `c` a conversion `d` knows (with any flags)?
fn known(d: Dialect, c: char) -> bool {
    plain(d, c).is_some()
}

fn quirk(text: &str, note: &'static str) -> TokenKind {
    TokenKind::Quirk { text: String::from(text), note }
}

fn conv_kind(d: Dialect, c: &Conv, text: &str) -> TokenKind {
    let Some(ch) = c.conv else {
        return quirk(text, "an unfinished conversion (cut off by the end of the format, or in Ruby an E/O or colon before a %): copied through as text");
    };
    let flagged = !c.flags.is_empty() || c.width.is_some();
    if d == Dialect::Python && flagged && ch == 'z' {
        return quirk(text, "Python only rewrites a bare %z: with a flag or width the C library prints the offset of a struct tm that has none (+0000)");
    }
    if d == Dialect::Python && flagged && ch == 'Z' {
        return quirk(text, "Python only rewrites a bare %Z: with a flag or width the C library prints the process time zone (UTC here)");
    }
    if d == Dialect::Python && (ch == 'f' || (ch == 'z' && c.colons == 1)) && flagged {
        return quirk(text, "Python sees `%` followed by a flag and passes the conversion to the C library, which does not know it");
    }
    if c.colons > 0 {
        let style = match (d, c.colons) {
            (Dialect::Python, 1) if !flagged && ch == 'z' => Some(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 1 }),
            (Dialect::Ruby, 1) if ch == 'z' => Some(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 0 }),
            (Dialect::Ruby, 2) if ch == 'z' => Some(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 2 }),
            (Dialect::Ruby, 3) if ch == 'z' => Some(OffsetStyle::Minimal),
            _ => None,
        };
        return match style {
            Some(s) if !flagged => TokenKind::Field(Spec::Offset(s)),
            Some(_) => quirk(text, "UTC offset with Ruby's padding flags"),
            None => quirk(text, "unknown conversion: copied through as text"),
        };
    }
    if let Some(md) = c.modifier {
        let ok = match d {
            Dialect::Ruby => (md == 'E' && "cCxXyY".contains(ch)) || (md == 'O' && "deHkIlmMSuUVwWy".contains(ch)),
            _ => match md {
                'E' => "cCxXyYpPRrsTtuZzn".contains(ch),
                _ => "bBhCdeHIklmMSuUVgGwWyRrsTtpPZzn".contains(ch),
            },
        };
        if !ok && ch == '%' && d != Dialect::Ruby && c.width.is_none() {
            return quirk("%", "glibc prints only the final % of a modified %% (%E%, %^O%)");
        }
        if !ok {
            return quirk(text, "this E/O modifier is not defined for the conversion: copied through as text");
        }
    }
    if !known(d, ch) {
        return quirk(text, "unknown conversion: copied through as text");
    }
    let base = plain(d, ch).unwrap();
    if !flagged {
        return base;
    }
    // Ruby: a width on %L / %N is the number of fraction digits (%3N
    // milliseconds, %6N microseconds, digits past 9 print as 0), the
    // documented way to print a fraction; `%0N` keeps the default.
    if d == Dialect::Ruby && matches!(ch, 'L' | 'N') && c.flags.is_empty() {
        if let Some(w) = c.width.filter(|w| *w <= 255) {
            let digits = if w == 0 { if ch == 'L' { 3 } else { 9 } } else { w as u8 };
            return TokenKind::Field(Spec::Fraction { digits, precision: 9 });
        }
    }
    // Flags and width on numbers map onto padding; anything else is
    // reported as-is.
    let is_ruby = d == Dialect::Ruby;
    match base {
        TokenKind::Field(Spec::Num { field, min, pad, two_digits, sign }) if !two_digits || c.width.is_none() => {
            let mut pad = pad;
            let mut min = min as u64;
            let mut minus = false;
            for fl in c.flags.chars() {
                match fl {
                    '-' => minus = true,
                    '_' => pad = Some(Pad::Space),
                    '0' => pad = Some(Pad::Zero),
                    _ => {}
                }
            }
            if let Some(w) = c.width {
                if matches!(field, NumField::EpochSeconds | NumField::EpochSecondsWall) && !is_ruby {
                    return quirk(text, "glibc pads %s to the width with spaces (zeros with the 0 flag)");
                }
                min = if is_ruby { w.max(1) } else { w.max(min) };
                if minus {
                    return quirk(text, "the - flag with a width: glibc pads with spaces anyway, Ruby ignores the width");
                }
            }
            if minus {
                pad = None;
                min = 1;
            }
            if two_digits && minus {
                return quirk(text, "two-digit field without padding");
            }
            TokenKind::Field(Spec::Num { field, min: min.min(255) as u8, pad, two_digits, sign })
        }
        TokenKind::Field(Spec::Text { field, width, standalone, case, names }) if c.width.is_none() => {
            let mut case = case;
            for fl in c.flags.chars() {
                match fl {
                    '^' if !(is_ruby && ch == 'P') || !c.flags.contains('#') => case = Case::Upper,
                    '#' => {
                        case = match ch {
                            'p' => Case::Lower,
                            'P' if is_ruby => Case::AsIs,
                            'P' => Case::Lower,
                            _ => Case::Upper,
                        }
                    }
                    _ => {}
                }
            }
            if ch == 'P' && !is_ruby {
                case = Case::Lower;
            }
            if ch == 'P' && is_ruby && c.flags.contains('^') {
                case = Case::Upper;
            }
            TokenKind::Field(Spec::Text { field, width, standalone, case, names })
        }
        _ => quirk(text, "flags or width on this conversion pad or recase its text"),
    }
}

pub(crate) fn tokens(d: Dialect, p: &str) -> Result<Vec<Token>, PatternError> {
    let mut out = Vec::new();
    for item in scan(p, d == Dialect::Ruby) {
        match item {
            Err((s, e)) => out.push(Token { start: s, end: e, text: String::from(&p[s..e]), kind: TokenKind::Literal(String::from(&p[s..e])) }),
            Ok(c) => {
                let text = &p[c.start..c.end];
                // Ruby raises on `%`, flags or a width cut off by the end of
                // the format, and prints a cut-off `%E`, `%3O`, `%::` as text.
                if d == Dialect::Ruby && c.conv.is_none() && c.modifier.is_none() && c.colons == 0 {
                    return Err(ruby_error(p));
                }
                let kind = conv_kind(d, &c, text);
                out.push(Token { start: c.start, end: c.end, text: String::from(text), kind });
            }
        }
    }
    Ok(out)
}

/// The Python `%z` with seconds, glibc `%z` without: used by `explain`.
#[allow(dead_code)]
pub(crate) fn describe_offset(off: i32) -> String {
    fmt_offset(OffsetStyle::Iso { z_for_zero: false, colon: false, minutes: 1, seconds: 0 }, off)
}
