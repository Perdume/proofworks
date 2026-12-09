//! Excel number formats: which ones show dates, and the text a value shows through one.
//!
//! A format has up to four `;`-separated sections (positive; negative; zero; text), or
//! sections chosen by conditions such as `[>=100]`. Inside a section:
//!
//! - digits `0` (shown even when zero), `#` (only significant digits), `?` (a space when
//!   not significant); `.`; `,` between digits groups thousands, after the last digit
//!   divides by 1,000; `%` multiplies by 100; `E+`/`E-` scientific (`##0.0E+0` keeps the
//!   exponent a multiple of 3); `# ?/?` and `?/8` fractions;
//! - dates and times: `y`, `m`, `d`, `h`, `s` runs, `.0` after seconds, `AM/PM`, `A/P`,
//!   elapsed `[h]`, `[m]`, `[s]`, and Korean `aaa`/`aaaa` weekdays. `m`/`mm` right after an
//!   hour or right before a second is minutes;
//! - `"text"`, `\c`, and characters with no other meaning are shown as they are; `_c` is a
//!   space the width of `c`, `*c` (repeat to fill the cell) shows nothing; `@` is the text
//!   itself; `General` is the General format; colors `[Red]` are ignored; `[$₩-412]` shows
//!   `₩`, and a Korean locale tag (`412`) turns `AM/PM` into 오전/오후 and day and month
//!   names into Korean.
//!
//! Excel narrows General to the column width and shows `####` for dates it cannot show;
//! here General keeps 15 significant digits (see [`crate::general`]) and such dates show as
//! numbers.

use crate::date;
use crate::dec::{Dec, floor, general, round};
use alloc::string::String;
use alloc::vec::Vec;
use alloc::{format, vec};

/// Longest format code read (Excel's own limit is 255 characters); longer ones are General.
pub const MAX_CODE: usize = 1024;

/// The format code of a built-in number format id (`numFmtId` with no `<numFmt>`), as
/// Korean Excel shows it. Ids 5–8, 14, 22, 27–36, 41–44 and 50–58 depend on the locale;
/// these are the ko-KR ones (ECMA-376 Part 1, 18.8.30). Unknown ids are General.
pub fn builtin(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "\"₩\"#,##0;\\-\"₩\"#,##0",
        6 => "\"₩\"#,##0;[Red]\\-\"₩\"#,##0",
        7 => "\"₩\"#,##0.00;\\-\"₩\"#,##0.00",
        8 => "\"₩\"#,##0.00;[Red]\\-\"₩\"#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "yyyy-mm-dd",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy-mm-dd h:mm",
        27 | 36 | 50 | 57 => "yyyy\"年\" mm\"月\" dd\"日\"",
        28 | 29 | 51 | 54 | 58 => "mm-dd",
        30 => "mm-dd-yy",
        31 => "yyyy\"년\" mm\"월\" dd\"일\"",
        32 => "h\"시\" mm\"분\"",
        33 => "h\"시\" mm\"분\" ss\"초\"",
        34 | 35 | 52 | 53 | 55 | 56 => "yyyy-mm-dd",
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-",
        42 => "_-\"₩\"* #,##0_-;-\"₩\"* #,##0_-;_-\"₩\"* \"-\"_-;_-@_-",
        43 => "_-* #,##0.00_-;-* #,##0.00_-;_-* \"-\"??_-;_-@_-",
        44 => "_-\"₩\"* #,##0.00_-;-\"₩\"* #,##0.00_-;_-\"₩\"* \"-\"??_-;_-@_-",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => "General",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Op {
    fn test(self, v: f64, x: f64) -> bool {
        match self {
            Op::Lt => v < x,
            Op::Le => v <= x,
            Op::Gt => v > x,
            Op::Ge => v >= x,
            Op::Eq => v == x,
            Op::Ne => v != x,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum DT {
    Year(u8),
    Month(u8),
    Minute(u8),
    Day(u8),
    KoDay(u8),
    Hour(u8),
    Second(u8),
    SubSec(u8),
    AmPm(&'static str, &'static str),
    ElapsedH(u8),
    ElapsedM(u8),
    ElapsedS(u8),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Lit(String),
    Digit(u8),
    Point,
    Comma,
    Percent,
    Exp(bool),
    Slash,
    Text,
    General,
    Date(DT),
    /// a month-or-minute run, resolved after tokenizing
    M(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Number,
    Date,
    Text,
    Literal,
}

#[derive(Clone, Debug)]
struct Section {
    toks: Vec<Tok>,
    cond: Option<(Op, f64)>,
    kind: Kind,
    korean: bool,
    hour12: bool,
    subsec: u8,
}

/// A parsed number format.
#[derive(Clone, Debug)]
pub struct NumFmt {
    sections: Vec<Section>,
    /// index of the text section
    text: Option<usize>,
    conditional: bool,
}

fn lit(out: &mut Vec<Tok>, s: &str) {
    if let Some(Tok::Lit(prev)) = out.last_mut() {
        prev.push_str(s);
    } else {
        out.push(Tok::Lit(String::from(s)));
    }
}

fn run(chars: &[char], i: usize, c: char) -> usize {
    chars[i..].iter().take_while(|x| x.eq_ignore_ascii_case(&c)).count()
}

fn starts_ci(chars: &[char], i: usize, pat: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    i + p.len() <= chars.len() && chars[i..i + p.len()].iter().zip(&p).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn parse_section(code: &[char]) -> Section {
    let mut toks: Vec<Tok> = Vec::new();
    let mut cond = None;
    let mut korean = false;
    let mut i = 0;
    while i < code.len() {
        let c = code[i];
        match c {
            '"' => {
                let end = code[i + 1..].iter().position(|&x| x == '"').map_or(code.len(), |p| i + 1 + p);
                let s: String = code[i + 1..end].iter().collect();
                lit(&mut toks, &s);
                i = end + 1;
            }
            '\\' => {
                if let Some(&n) = code.get(i + 1) {
                    lit(&mut toks, n.encode_utf8(&mut [0; 4]));
                }
                i += 2;
            }
            '_' => {
                lit(&mut toks, " ");
                i += 2;
            }
            '*' => i += 2,
            '[' => {
                let end = code[i + 1..].iter().position(|&x| x == ']').map_or(code.len(), |p| i + 1 + p);
                let inner: String = code[i + 1..end].iter().collect();
                i = end + 1;
                let lower = inner.to_ascii_lowercase();
                if let Some(rest) = inner.strip_prefix('$') {
                    let (sym, tag) = rest.split_once('-').unwrap_or((rest, ""));
                    if !sym.is_empty() {
                        lit(&mut toks, sym);
                    }
                    let tag = tag.to_ascii_lowercase();
                    let lcid = u32::from_str_radix(&tag, 16).ok();
                    if lcid.is_some_and(|l| l & 0xFFFF == 0x412) || tag.starts_with("ko") {
                        korean = true;
                    }
                } else if let Some(op_end) = lower.find(|ch: char| !matches!(ch, '<' | '>' | '=')).filter(|&p| p > 0) {
                    let op = match &lower[..op_end] {
                        "<" => Some(Op::Lt),
                        "<=" => Some(Op::Le),
                        ">" => Some(Op::Gt),
                        ">=" => Some(Op::Ge),
                        "=" => Some(Op::Eq),
                        "<>" => Some(Op::Ne),
                        _ => None,
                    };
                    if let (Some(op), Ok(x)) = (op, lower[op_end..].trim().parse::<f64>()) {
                        cond = Some((op, x));
                    }
                } else if !lower.is_empty() && lower.chars().all(|ch| ch == 'h') {
                    toks.push(Tok::Date(DT::ElapsedH(lower.len() as u8)));
                } else if !lower.is_empty() && lower.chars().all(|ch| ch == 'm') {
                    toks.push(Tok::Date(DT::ElapsedM(lower.len() as u8)));
                } else if !lower.is_empty() && lower.chars().all(|ch| ch == 's') {
                    toks.push(Tok::Date(DT::ElapsedS(lower.len() as u8)));
                }
                // colors, [DBNum1], [NatNum1] and the like change no characters here
            }
            '@' => {
                toks.push(Tok::Text);
                i += 1;
            }
            '0' | '#' | '?' => {
                toks.push(Tok::Digit(c as u8));
                i += 1;
            }
            '.' => {
                toks.push(Tok::Point);
                i += 1;
            }
            ',' => {
                toks.push(Tok::Comma);
                i += 1;
            }
            '%' => {
                toks.push(Tok::Percent);
                i += 1;
            }
            '/' => {
                toks.push(Tok::Slash);
                i += 1;
            }
            'E' | 'e' if matches!(code.get(i + 1), Some('+' | '-')) => {
                toks.push(Tok::Exp(code[i + 1] == '+'));
                i += 2;
            }
            _ if starts_ci(code, i, "general") => {
                toks.push(Tok::General);
                i += 7;
            }
            _ if starts_ci(code, i, "am/pm") => {
                toks.push(Tok::Date(DT::AmPm("AM", "PM")));
                i += 5;
            }
            _ if starts_ci(code, i, "a/p") => {
                let (a, p) = if code[i] == 'a' { ("a", "p") } else { ("A", "P") };
                toks.push(Tok::Date(DT::AmPm(a, p)));
                i += 3;
            }
            _ if starts_ci(code, i, "오전/오후") => {
                toks.push(Tok::Date(DT::AmPm("오전", "오후")));
                i += 5;
            }
            'y' | 'Y' | 'e' => {
                let n = if c == 'e' { 4 } else { run(code, i, 'y') };
                let n = n.max(1);
                toks.push(Tok::Date(DT::Year(if n <= 2 { 2 } else { 4 })));
                i += if c == 'e' { run(code, i, 'e') } else { n };
            }
            'm' | 'M' => {
                let n = run(code, i, 'm');
                toks.push(if n <= 2 { Tok::M(n as u8) } else { Tok::Date(DT::Month(n.min(5) as u8)) });
                i += n;
            }
            'd' | 'D' => {
                let n = run(code, i, 'd');
                toks.push(Tok::Date(DT::Day(n.min(4) as u8)));
                i += n;
            }
            'a' | 'A' if run(code, i, 'a') >= 3 => {
                let n = run(code, i, 'a');
                toks.push(Tok::Date(DT::KoDay(if n == 3 { 3 } else { 4 })));
                i += n;
            }
            'h' | 'H' => {
                let n = run(code, i, 'h');
                toks.push(Tok::Date(DT::Hour(n.min(2) as u8)));
                i += n;
            }
            's' | 'S' => {
                let n = run(code, i, 's');
                toks.push(Tok::Date(DT::Second(n.min(2) as u8)));
                i += n;
            }
            'g' | 'G' => i += run(code, i, 'g'),
            'b' | 'B' if matches!(code.get(i + 1), Some('1' | '2')) => i += 2,
            _ => {
                lit(&mut toks, c.encode_utf8(&mut [0; 4]));
                i += 1;
            }
        }
    }
    let is_date = toks.iter().any(|t| matches!(t, Tok::Date(_) | Tok::M(_)));
    let mut subsec = 0u8;
    if is_date {
        resolve_date(&mut toks, &mut subsec);
    }
    let hour12 = toks.iter().any(|t| matches!(t, Tok::Date(DT::AmPm(..))));
    let kind = if is_date {
        Kind::Date
    } else if toks.iter().any(|t| matches!(t, Tok::Text)) {
        Kind::Text
    } else if toks.iter().any(|t| matches!(t, Tok::Digit(_) | Tok::General)) {
        Kind::Number
    } else {
        Kind::Literal
    };
    Section { toks, cond, kind, korean, hour12, subsec }
}

/// Months or minutes; `.0` after seconds; number tokens in a date section are literal.
fn resolve_date(toks: &mut Vec<Tok>, subsec: &mut u8) {
    let date_at: Vec<usize> = (0..toks.len()).filter(|&i| matches!(toks[i], Tok::Date(_) | Tok::M(_))).collect();
    for (k, &i) in date_at.iter().enumerate() {
        if let Tok::M(n) = toks[i] {
            let prev_hour = k > 0 && matches!(toks[date_at[k - 1]], Tok::Date(DT::Hour(_) | DT::ElapsedH(_)));
            let next_sec =
                date_at.get(k + 1).is_some_and(|&j| matches!(toks[j], Tok::Date(DT::Second(_) | DT::ElapsedS(_))));
            toks[i] = Tok::Date(if prev_hour || next_sec { DT::Minute(n) } else { DT::Month(n) });
        }
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i].clone();
        let after_sec = matches!(out.last(), Some(Tok::Date(DT::Second(_) | DT::ElapsedS(_))));
        match t {
            Tok::Point if after_sec && matches!(toks.get(i + 1), Some(Tok::Digit(b'0'))) => {
                let n = toks[i + 1..].iter().take_while(|t| **t == Tok::Digit(b'0')).count();
                let n = n.min(3) as u8;
                out.push(Tok::Date(DT::SubSec(n)));
                *subsec = (*subsec).max(n);
                i += 1 + toks[i + 1..].iter().take_while(|t| **t == Tok::Digit(b'0')).count();
                continue;
            }
            Tok::Digit(c) => lit(&mut out, (c as char).encode_utf8(&mut [0; 4])),
            Tok::Point => lit(&mut out, "."),
            Tok::Comma => lit(&mut out, ","),
            Tok::Percent => lit(&mut out, "%"),
            Tok::Slash => lit(&mut out, "/"),
            Tok::Exp(p) => lit(&mut out, if p { "E+" } else { "E-" }),
            Tok::Lit(s) => lit(&mut out, &s),
            Tok::General | Tok::Text => {}
            other => out.push(other),
        }
        i += 1;
    }
    *toks = out;
}

fn split_sections(code: &str) -> Vec<Vec<char>> {
    let mut out = vec![Vec::new()];
    let mut chars = code.chars();
    let mut quoted = false;
    let mut bracket = false;
    while let Some(c) = chars.next() {
        let cur = out.last_mut().unwrap_or_else(|| unreachable!());
        match c {
            '"' if !bracket => {
                quoted = !quoted;
                cur.push(c);
            }
            '\\' if !quoted && !bracket => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '[' if !quoted => {
                bracket = true;
                cur.push(c);
            }
            ']' if !quoted => {
                bracket = false;
                cur.push(c);
            }
            ';' if !quoted && !bracket => out.push(Vec::new()),
            _ => cur.push(c),
        }
    }
    out
}

impl NumFmt {
    /// Parses a format code. Never fails: what it does not understand shows as written.
    pub fn parse(code: &str) -> NumFmt {
        // Excel keeps format codes to 255 characters; a longer one is not a real format
        let code = if code.chars().count() > MAX_CODE { "General" } else { code };
        let mut sections: Vec<Section> = split_sections(code).iter().map(|s| parse_section(s)).collect();
        sections.truncate(4);
        let conditional = sections.iter().any(|s| s.cond.is_some());
        let text = if sections.len() == 4 { Some(3) } else { sections.iter().rposition(|s| s.kind == Kind::Text) };
        NumFmt { sections, text, conditional }
    }

    /// The format of a style's `numFmtId`: the workbook's own code if it has one, otherwise
    /// the built-in.
    pub fn for_id(id: u32, custom: Option<&str>) -> NumFmt {
        NumFmt::parse(custom.unwrap_or_else(|| builtin(id)))
    }

    fn number_sections(&self) -> usize {
        match self.text {
            Some(t) if t + 1 == self.sections.len() && t > 0 => t,
            Some(0) if self.sections.len() == 1 => 0,
            _ => self.sections.len(),
        }
    }

    /// The section a number uses and whether to show it unsigned (the section is the
    /// negative one, which writes its own sign).
    fn choose(&self, v: f64) -> Option<(&Section, bool)> {
        let n = self.number_sections();
        if n == 0 {
            return None;
        }
        let s = &self.sections;
        if self.conditional {
            let c0 = s[0].cond.unwrap_or((Op::Gt, 0.0));
            if c0.0.test(v, c0.1) {
                return Some((&s[0], false));
            }
            if n == 1 {
                return None;
            }
            match s[1].cond {
                Some((op, x)) if op.test(v, x) => return Some((&s[1], false)),
                Some(_) => {}
                // the rest, shown without its sign (as LibreOffice does)
                None if n == 2 => return Some((&s[1], true)),
                None if v < 0.0 => return Some((&s[1], true)),
                None => {}
            }
            return if n >= 3 { Some((&s[2], false)) } else { None };
        }
        Some(match n {
            1 => (&s[0], false),
            2 if v < 0.0 => (&s[1], true),
            2 => (&s[0], false),
            _ if v > 0.0 => (&s[0], false),
            _ if v < 0.0 => (&s[1], true),
            _ => (&s[2], false),
        })
    }

    /// Whether a number shows through a date or time section.
    pub fn is_date_for(&self, v: f64) -> bool {
        self.choose(v).is_some_and(|(s, _)| s.kind == Kind::Date)
    }

    /// Whether the first section shows dates (how other readers decide a column is dates).
    pub fn is_date(&self) -> bool {
        self.sections.first().is_some_and(|s| s.kind == Kind::Date)
    }

    /// The text of a number through this format. Dates out of Excel's range (negative, or
    /// after 9999-12-31) show as General numbers.
    pub fn number(&self, v: f64, date1904: bool) -> String {
        if !v.is_finite() {
            return general(v);
        }
        let Some((sec, unsigned)) = self.choose(v) else { return general(v) };
        match sec.kind {
            Kind::Date => {
                if date::in_range(v, date1904) {
                    render_date(sec, v, date1904)
                } else {
                    general(v)
                }
            }
            Kind::Text => general(v),
            Kind::Literal => {
                let mut out = String::new();
                if v < 0.0 && !unsigned && self.number_sections() == 1 {
                    out.push('-');
                }
                for t in &sec.toks {
                    if let Tok::Lit(s) = t {
                        out.push_str(s);
                    }
                }
                out
            }
            Kind::Number => render_number(sec, if unsigned { v.abs() } else { v }),
        }
    }

    /// The text of a string cell through this format (its text section, if any).
    pub fn text(&self, s: &str) -> String {
        let Some(t) = self.text else { return String::from(s) };
        let mut out = String::new();
        for tok in &self.sections[t].toks {
            match tok {
                Tok::Lit(l) => out.push_str(l),
                Tok::Text => out.push_str(s),
                _ => {}
            }
        }
        out
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const KO_DAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];

fn render_date(sec: &Section, v: f64, date1904: bool) -> String {
    let scale = 10i64.pow(sec.subsec as u32);
    let per_day = 86_400 * scale;
    let (day, units) = date::split(v, per_day);
    let total_secs = (day * 86_400) + units / scale;
    let secs = units / scale;
    let sub = units % scale;
    let (y, mo, d, wd) = date::ymd(day, date1904);
    let (h, mi, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let mut out = String::new();
    let pad = |n: i64, w: u8| if w >= 2 { format!("{n:02}") } else { format!("{n}") };
    for t in &sec.toks {
        match t {
            Tok::Lit(l) => out.push_str(l),
            Tok::Date(dt) => match *dt {
                DT::Year(2) => out.push_str(&format!("{:02}", y.rem_euclid(100))),
                DT::Year(_) => out.push_str(&format!("{y:04}")),
                DT::Month(1) => out.push_str(&format!("{mo}")),
                DT::Month(2) => out.push_str(&format!("{mo:02}")),
                DT::Month(n) => {
                    if sec.korean {
                        out.push_str(&format!("{mo}월"));
                    } else {
                        let name = MONTHS[(mo as usize + 11) % 12];
                        match n {
                            3 => out.push_str(&name[..3]),
                            4 => out.push_str(name),
                            _ => out.push_str(&name[..1]),
                        }
                    }
                }
                DT::Day(1) => out.push_str(&format!("{d}")),
                DT::Day(2) => out.push_str(&format!("{d:02}")),
                DT::Day(n) => {
                    let wdu = wd as usize;
                    if sec.korean {
                        out.push_str(KO_DAYS[wdu]);
                        if n >= 4 {
                            out.push_str("요일");
                        }
                    } else if n == 3 {
                        out.push_str(&DAYS[wdu][..3]);
                    } else {
                        out.push_str(DAYS[wdu]);
                    }
                }
                DT::KoDay(n) => {
                    out.push_str(KO_DAYS[wd as usize]);
                    if n >= 4 {
                        out.push_str("요일");
                    }
                }
                DT::Hour(w) => {
                    let hh = if sec.hour12 { (h + 11) % 12 + 1 } else { h };
                    out.push_str(&pad(hh, w));
                }
                DT::Minute(w) => out.push_str(&pad(mi, w)),
                DT::Second(w) => out.push_str(&pad(s, w)),
                DT::SubSec(n) => {
                    let digits = format!("{:0width$}", sub, width = sec.subsec as usize);
                    out.push('.');
                    out.push_str(&digits[..n as usize]);
                }
                DT::AmPm(a, p) => {
                    let (a, p) = if sec.korean && a.eq_ignore_ascii_case("am") { ("오전", "오후") } else { (a, p) };
                    out.push_str(if h < 12 { a } else { p });
                }
                DT::ElapsedH(w) => out.push_str(&pad(total_secs / 3600, w)),
                DT::ElapsedM(w) => out.push_str(&pad(total_secs / 60, w)),
                DT::ElapsedS(w) => out.push_str(&pad(total_secs, w)),
            },
            _ => {}
        }
    }
    out
}

/// Fills integer placeholders right to left with `digits` (empty for zero); the leftmost
/// placeholder takes any digits left over. Returns one string per placeholder.
fn fill_int(ph: &[u8], digits: &str) -> Vec<String> {
    let d = digits.as_bytes();
    let k = ph.len();
    let mut out = vec![String::new(); k];
    for (j, &p) in ph.iter().enumerate() {
        let r = k - 1 - j;
        if r < d.len() {
            out[j].push(d[d.len() - 1 - r] as char);
        } else {
            match p {
                b'0' => out[j].push('0'),
                b'?' => out[j].push(' '),
                _ => {}
            }
        }
    }
    if d.len() > k && k > 0 {
        let extra = core::str::from_utf8(&d[..d.len() - k]).unwrap_or("");
        out[0].insert_str(0, extra);
    }
    out
}

/// Fills fraction placeholders left to right; trailing zeros under `#` vanish and under
/// `?` become spaces.
fn fill_frac(ph: &[u8], digits: &str) -> Vec<String> {
    let d = digits.as_bytes();
    let last_nonzero = d.iter().rposition(|&c| c != b'0');
    ph.iter()
        .enumerate()
        .map(|(i, &p)| {
            let c = d.get(i).copied().unwrap_or(b'0');
            let significant = last_nonzero.is_some_and(|l| i <= l);
            match p {
                _ if significant => String::from(c as char),
                b'0' => String::from("0"),
                b'?' => String::from(" "),
                _ => String::new(),
            }
        })
        .collect()
}

fn group(s: &str) -> String {
    let start = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let (pad, digits) = s.split_at(start);
    let b = digits.as_bytes();
    let mut out = String::from(pad);
    for (i, &c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c as char);
    }
    out
}

fn render_number(sec: &Section, v: f64) -> String {
    let toks = &sec.toks;
    let neg = v < 0.0;
    let mut x = v.abs();
    // scaling and grouping commas
    let mut grouping = false;
    let mut comma_role: Vec<Option<bool>> = vec![None; toks.len()]; // Some(true) = group
    let first_point = toks.iter().position(|t| matches!(t, Tok::Point | Tok::Exp(_) | Tok::Slash));
    for i in 0..toks.len() {
        if toks[i] != Tok::Comma {
            continue;
        }
        let digit_before = toks[..i].iter().any(|t| matches!(t, Tok::Digit(_)));
        let next = toks[i + 1..].iter().find(|t| **t != Tok::Comma);
        let in_int = first_point.is_none_or(|p| i < p);
        if digit_before && matches!(next, Some(Tok::Digit(_))) && in_int {
            comma_role[i] = Some(true);
            grouping = true;
        } else if digit_before {
            comma_role[i] = Some(false);
            x /= 1000.0;
        }
    }
    for t in toks {
        if *t == Tok::Percent {
            x *= 100.0;
        }
    }
    let has_general = toks.contains(&Tok::General);
    let exp_at = toks.iter().position(|t| matches!(t, Tok::Exp(_)));
    let slash_at = toks
        .iter()
        .position(|t| *t == Tok::Slash)
        .filter(|&s| toks[..s].iter().any(|t| matches!(t, Tok::Digit(_))) && exp_at.is_none() && !has_general);
    let mut body: Vec<Option<String>> = vec![None; toks.len()];
    let shown_nonzero;
    if has_general {
        let g = general(x);
        shown_nonzero = g != "0";
        let at = toks.iter().position(|t| *t == Tok::General).unwrap_or(0);
        body[at] = Some(g);
    } else if let Some(sl) = slash_at {
        shown_nonzero = render_fraction(toks, sl, x, &mut body);
    } else if let Some(e) = exp_at {
        shown_nonzero = render_scientific(toks, e, x, &mut body);
    } else {
        let point = toks.iter().position(|t| *t == Tok::Point);
        let int_idx: Vec<usize> =
            (0..point.unwrap_or(toks.len())).filter(|&i| matches!(toks[i], Tok::Digit(_))).collect();
        let frac_idx: Vec<usize> = match point {
            Some(p) => (p + 1..toks.len()).filter(|&i| matches!(toks[i], Tok::Digit(_))).collect(),
            None => Vec::new(),
        };
        let (ip, fp) = Dec::of(x).fixed(frac_idx.len());
        shown_nonzero = !ip.is_empty() || fp.bytes().any(|c| c != b'0');
        let int_ph: Vec<u8> = int_idx.iter().map(|&i| if let Tok::Digit(c) = toks[i] { c } else { b'#' }).collect();
        let frac_ph: Vec<u8> = frac_idx.iter().map(|&i| if let Tok::Digit(c) = toks[i] { c } else { b'#' }).collect();
        if int_idx.is_empty() {
            if let Some(p) = point {
                body[p] = Some(ip.clone());
            } else if let Some(f) = frac_idx.first() {
                body[*f] = Some(ip.clone());
            }
        } else if grouping {
            let joined: String = fill_int(&int_ph, &ip).concat();
            body[int_idx[0]] = Some(group(&joined));
            for &i in &int_idx[1..] {
                body[i] = Some(String::new());
            }
        } else {
            for (k, s) in fill_int(&int_ph, &ip).into_iter().enumerate() {
                body[int_idx[k]] = Some(s);
            }
        }
        for (k, s) in fill_frac(&frac_ph, &fp).into_iter().enumerate() {
            body[frac_idx[k]] = Some(s);
        }
        if let Some(p) = point {
            body[p].get_or_insert_with(String::new).push('.');
        }
    }
    let mut out = String::new();
    if neg && shown_nonzero {
        out.push('-');
    }
    let grouped_span = if grouping && !has_general && exp_at.is_none() && slash_at.is_none() {
        let int_idx: Vec<usize> =
            (0..first_point.unwrap_or(toks.len())).filter(|&i| matches!(toks[i], Tok::Digit(_))).collect();
        int_idx.first().copied().zip(int_idx.last().copied())
    } else {
        None
    };
    for (i, t) in toks.iter().enumerate() {
        if let Some(s) = &body[i] {
            out.push_str(s);
            continue;
        }
        match t {
            Tok::Lit(l) => {
                if let Some((a, b)) = grouped_span
                    && i > a
                    && i < b
                {
                    continue;
                }
                out.push_str(l);
            }
            Tok::Percent => out.push('%'),
            Tok::Comma if comma_role[i].is_none() => out.push(','),
            _ => {}
        }
    }
    out
}

fn put(body: &mut [Option<String>], i: usize, s: String) {
    body[i] = Some(s);
}

fn ph_of(t: &Tok) -> Option<u8> {
    if let Tok::Digit(c) = t { Some(*c) } else { None }
}

/// Scientific notation; returns whether the mantissa shown is not zero.
fn render_scientific(toks: &[Tok], e: usize, x: f64, body: &mut [Option<String>]) -> bool {
    let point = toks[..e].iter().position(|t| *t == Tok::Point);
    let int_idx: Vec<usize> = (0..point.unwrap_or(e)).filter(|&i| ph_of(&toks[i]).is_some()).collect();
    let frac_idx: Vec<usize> = match point {
        Some(p) => (p + 1..e).filter(|&i| ph_of(&toks[i]).is_some()).collect(),
        None => Vec::new(),
    };
    let exp_idx: Vec<usize> = (e + 1..toks.len()).filter(|&i| ph_of(&toks[i]).is_some()).collect();
    let int_ph: Vec<u8> = int_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    let frac_ph: Vec<u8> = frac_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    let g = int_ph.len().max(1) as i32;
    let engineering = int_ph.len() > 1 && int_ph.contains(&b'#');
    let d = Dec::of(x);
    let (ip, fp, exponent) = if d.is_zero() {
        (String::new(), "0".repeat(frac_ph.len()), 0)
    } else {
        let mut d = d;
        loop {
            let s = d.exp - 1; // scientific exponent
            let (int_digits, exponent) = if engineering {
                let e = s.div_euclid(g) * g;
                ((s - e + 1) as usize, e)
            } else {
                (int_ph.len().max(1), s - (int_ph.len() as i32 - 1).max(0))
            };
            let r = d.round_sig(int_digits + frac_ph.len());
            if r.exp != d.exp {
                d = r;
                continue;
            }
            let mut digits: Vec<u8> = r.digits.clone();
            while digits.len() < int_digits + frac_ph.len() {
                digits.push(b'0');
            }
            let ip = String::from_utf8(digits[..int_digits].to_vec()).unwrap_or_default();
            let fp = String::from_utf8(digits[int_digits..].to_vec()).unwrap_or_default();
            let ip = String::from(ip.trim_start_matches('0'));
            break (ip, fp, exponent);
        }
    };
    let nonzero = !ip.is_empty() || fp.bytes().any(|c| c != b'0');
    for (k, s) in fill_int(&int_ph, &ip).into_iter().enumerate() {
        put(body, int_idx[k], s);
    }
    let mut point_text = String::new();
    if int_idx.is_empty() {
        point_text.push_str(&ip);
    }
    for (k, s) in fill_frac(&frac_ph, &fp).into_iter().enumerate() {
        put(body, frac_idx[k], s);
    }
    if let Some(p) = point {
        point_text.push('.');
        put(body, p, point_text);
    } else if !point_text.is_empty() {
        put(body, e, point_text.clone());
    }
    let plus = matches!(toks[e], Tok::Exp(true));
    let mut ex = body[e].take().unwrap_or_default();
    ex.push_str(if exponent < 0 {
        "E-"
    } else if plus {
        "E+"
    } else {
        "E"
    });
    let zeros = exp_idx.iter().filter(|&&i| toks[i] == Tok::Digit(b'0')).count();
    let ed = format!("{:0w$}", exponent.unsigned_abs(), w = zeros);
    let exp_ph: Vec<u8> = exp_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    if exp_idx.is_empty() {
        ex.push_str(&ed);
    } else {
        let digits = ed.trim_start_matches('0');
        for (k, s) in fill_int(&exp_ph, digits).into_iter().enumerate() {
            put(body, exp_idx[k], s);
        }
    }
    put(body, e, ex);
    nonzero
}

/// Closest fraction n/d to `f` ≥ 0 with d ≤ `max_den`: the last continued-fraction
/// convergent within the bound or the best semiconvergent after it (logarithmic time).
fn best_fraction(f: f64, max_den: u64) -> (u64, u64) {
    let (mut p0, mut q0, mut p1, mut q1) = (0u64, 1u64, 1u64, 0u64);
    let mut v = f;
    for _ in 0..64 {
        let a = floor(v);
        if a > 1e15 {
            break;
        }
        let a = a as u64;
        let Some(q2) = a.checked_mul(q1).and_then(|x| x.checked_add(q0)) else { break };
        if q2 > max_den {
            break;
        }
        let p2 = a.saturating_mul(p1).saturating_add(p0);
        (p0, q0, p1, q1) = (p1, q1, p2, q2);
        let rest = v - a as f64;
        if rest <= 1e-12 {
            break;
        }
        v = 1.0 / rest;
    }
    if q1 == 0 {
        return (round(f) as u64, 1);
    }
    let k = (max_den - q0) / q1;
    let (pa, qa) = (p0 + k * p1, q0 + k * q1);
    let err = |p: u64, q: u64| (f - p as f64 / q as f64).abs();
    if qa > 0 && qa <= max_den && err(pa, qa) < err(p1, q1) - 1e-15 { (pa, qa) } else { (p1, q1) }
}

/// `# ?/?`, `?/8`, `# ??/100`; returns whether something non-zero shows.
fn render_fraction(toks: &[Tok], slash: usize, x: f64, body: &mut [Option<String>]) -> bool {
    // numerator: the run of placeholders right before the slash
    let mut num_start = slash;
    while num_start > 0 && ph_of(&toks[num_start - 1]).is_some() {
        num_start -= 1;
    }
    let num_idx: Vec<usize> = (num_start..slash).collect();
    let int_idx: Vec<usize> = (0..num_start).filter(|&i| ph_of(&toks[i]).is_some()).collect();
    // denominator: placeholders, or a fixed number written with digits (`?/8`, `?/100`)
    let mut den_end = slash + 1;
    let mut fixed = String::new();
    let mut has_literal_digit = false;
    let mut den_tail = String::new();
    while den_end < toks.len() {
        match &toks[den_end] {
            Tok::Digit(c) => fixed.push(*c as char),
            Tok::Lit(l) if l.starts_with(|c: char| c.is_ascii_digit()) => {
                let n: String = l.chars().take_while(char::is_ascii_digit).collect();
                has_literal_digit = true;
                fixed.push_str(&n);
                if n.len() != l.len() {
                    den_tail = String::from(&l[n.len()..]);
                    den_end += 1;
                    break;
                }
            }
            _ => break,
        }
        den_end += 1;
    }
    let den_idx: Vec<usize> = (slash + 1..den_end).filter(|&i| ph_of(&toks[i]).is_some()).collect();
    let fixed_den: Option<u64> = if has_literal_digit { fixed.replace(['#', '?'], "0").parse().ok() } else { None };
    let has_int = !int_idx.is_empty();
    let mut whole = if has_int { floor(x) } else { 0.0 };
    let f = x - whole;
    let (mut num, den) = match fixed_den {
        Some(dn) if dn > 0 => (round(f * dn as f64) as u64, dn),
        _ => {
            let digits = den_idx.len().clamp(1, 5) as u32;
            best_fraction(f, 10u64.pow(digits) - 1)
        }
    };
    if has_int && num >= den && den > 0 {
        whole += (num / den) as f64;
        num %= den;
    }
    let int_ph: Vec<u8> = int_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    let num_ph: Vec<u8> = num_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    let den_ph: Vec<u8> = den_idx.iter().filter_map(|&i| ph_of(&toks[i])).collect();
    let whole_digits = Dec::of(whole).fixed(0).0;
    if has_int {
        let w = if whole_digits.is_empty() && num == 0 { String::from("0") } else { whole_digits.clone() };
        for (k, s) in fill_int(&int_ph, &w).into_iter().enumerate() {
            put(body, int_idx[k], s);
        }
    }
    for i in slash + 1..den_end {
        put(body, i, String::new());
    }
    if has_int && num == 0 {
        // the fraction shows as blanks: numerator, bar, and placeholder denominator
        let width = num_ph.len() + 1 + if fixed_den.is_some() { 0 } else { den_ph.len() };
        for &i in &num_idx {
            put(body, i, String::new());
        }
        put(body, slash, " ".repeat(width));
        return !whole_digits.is_empty();
    }
    for (k, s) in fill_int(&num_ph, &format!("{num}")).into_iter().enumerate() {
        put(body, num_idx[k], s);
    }
    let mut den_text = String::new();
    if fixed_den.is_some() {
        den_text.push_str(&fixed);
    } else {
        // denominator digits sit left; the remaining placeholders pad on the right
        let ds = format!("{den}");
        let db = ds.as_bytes();
        for (j, &p) in den_ph.iter().enumerate() {
            if j < db.len() {
                den_text.push(db[j] as char);
            } else {
                match p {
                    b'0' => den_text.push('0'),
                    b'?' => den_text.push(' '),
                    _ => {}
                }
            }
        }
        if db.len() > den_ph.len() {
            den_text.push_str(core::str::from_utf8(&db[den_ph.len()..]).unwrap_or(""));
        }
    }
    den_text.push_str(&den_tail);
    put(body, slash, format!("/{den_text}"));
    !whole_digits.is_empty() || num != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(code: &str, v: f64) -> String {
        NumFmt::parse(code).number(v, false)
    }

    #[test]
    fn numbers() {
        let cases: &[(&str, f64, &str)] = &[
            ("General", 0.1 + 0.2, "0.3"),
            ("0.00", 2.675, "2.68"),
            ("0.00", -2.675, "-2.68"),
            ("0.00", -0.001, "0.00"),
            ("#,##0", 1234567.0, "1,234,567"),
            ("#,##0", 0.3, "0"),
            ("#,##0\"원\"", 1234.0, "1,234원"),
            ("#,##0\"원\"", -3.0, "-3원"),
            ("00000", 3.0, "00003"),
            ("00000", 123456.0, "123456"),
            ("00000", -2.675, "-00003"),
            ("0.0%", 0.3, "30.0%"),
            ("0.00E+00", 0.3, "3.00E-01"),
            ("0.00E+00", 123456789012.0, "1.23E+11"),
            ("0.00E+00", 1e-300, "1.00E-300"),
            ("0.00E+00", 0.0, "0.00E+00"),
            ("##0.0E+0", 1e-4, "100.0E-6"),
            ("##0.0E+0", 123456.789, "123.5E+3"),
            ("##0.0E+0", 1e16, "10.0E+15"),
            ("@", 3.5, "3.5"),
            ("_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-", 0.3, " 0 "),
            ("_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-", -1234.0, "-1,234 "),
            ("_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-", 0.0, " - "),
            ("0;[Red]-0;\"zero\"", 0.0, "zero"),
            ("0;[Red]-0;\"zero\"", 0.3, "0"),
            ("0;[Red]-0;\"zero\"", -2.675, "-3"),
            ("0.0,,\"M\"", 123456789012.0, "123456.8M"),
            ("#,##0.00_);(#,##0.00)", -0.5, "(0.50)"),
            ("#,##0.00_);(#,##0.00)", 0.3, "0.30 "),
            ("#.##", 0.123456, ".12"),
            ("0.0#", 1e-4, "0.0"),
            ("0.0#", 1.25, "1.25"),
            ("???.??", 0.0001, "   .  "),
            ("???.??", 99999999999999.9, "99999999999999.9 "),
            ("0;-0;;@", -1e-20, "-0"),
            ("0;-0;;@", 0.0, ""),
            ("\"$\"0.00", -1e-20, "$0.00"),
            ("000-0000", 1234567.0, "123-4567"),
            ("000-0000", 1234567890123450.0, "123456789012-3450"),
            ("# ?/?", 0.3, " 2/7"),
            ("# ?/?", 2.675, "2 2/3"),
            ("# ?/?", 3.0, "3    "),
            ("# ?/?", 1e-10, "0    "),
            ("# ?/?", -0.5, "- 1/2"),
            ("?/8", 0.3, "2/8"),
            ("# ??/??", 0.3, "  3/10"),
            ("# ???/???", core::f64::consts::PI, "3  16/113"),
            ("# ?????/?????", 0.333333, "     1/3    "),
            ("# ?????/?????", 0.12345, "  2469/20000"),
            ("?/?", 1.75, "7/4"),
            ("[>=100]\"big\";[<0]\"neg\";0", 150.0, "big"),
            ("[>=100]\"big\";[<0]\"neg\";0", -5.0, "neg"),
            ("[>=100]\"big\";[<0]\"neg\";0", 5.0, "5"),
            ("General\"개\"", 12.0, "12개"),
            ("\"₩\"#,##0;\\-\"₩\"#,##0", -1234.0, "-₩1,234"),
            ("[$₩-412]#,##0", 1234.0, "₩1,234"),
            (
                "0.00",
                1e100,
                "10000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000.00",
            ),
        ];
        for &(code, v, want) in cases {
            assert_eq!(show(code, v), want, "{code} {v}");
        }
    }

    #[test]
    fn dates() {
        let cases: &[(&str, f64, &str)] = &[
            ("yyyy-mm-dd", 45306.0, "2024-01-15"),
            ("yyyy-mm-dd", 0.3, "1900-01-00"),
            ("yyyy-mm-dd", 60.0, "1900-02-29"),
            ("h:mm AM/PM", 0.3, "7:12 AM"),
            ("h:mm AM/PM", 2.675, "4:12 PM"),
            ("[h]:mm:ss", 2.675, "64:12:00"),
            ("mm:ss.0", 0.3, "12:00.0"),
            ("mm:ss.0", 0.000123456789, "00:10.7"),
            ("m/d/yy h:mm", 45306.75, "1/15/24 18:00"),
            ("yyyy\"년\" m\"월\" d\"일\" aaaa", 45306.0, "2024년 1월 15일 월요일"),
            ("yyyy-mm-dd ddd", 45306.0, "2024-01-15 Mon"),
            ("[$-412]yyyy-mm-dd dddd AM/PM h:mm", 45306.75, "2024-01-15 월요일 오후 6:00"),
            ("d-mmm-yy", 45306.0, "15-Jan-24"),
            ("mmmm d, yyyy", 45306.0, "January 15, 2024"),
            ("mmmmm", 45306.0, "J"),
            ("h:mm:ss", 0.999_999_9, "0:00:00"),
            ("hh:mm:ss", 45306.5 + 1.0 / 86400.0, "12:00:01"),
            ("yyyy-mm-dd hh:mm:ss.000", 45306.123456789, "2024-01-15 02:57:46.667"),
            ("mm-dd", 45306.0, "01-15"),
            ("h\"시\" mm\"분\"", 0.5, "12시 00분"),
            ("yyyy-mm-dd", -1.0, "-1"),
            ("yyyy-mm-dd", 3e6, "3000000"),
        ];
        for &(code, v, want) in cases {
            assert_eq!(show(code, v), want, "{code} {v}");
        }
        assert_eq!(NumFmt::parse("yyyy-mm-dd").number(0.0, true), "1904-01-01");
        assert!(NumFmt::parse("yyyy-mm-dd").is_date());
        assert!(NumFmt::parse("[h]:mm").is_date());
        assert!(!NumFmt::parse("0.00\"d\"").is_date());
        assert!(!NumFmt::parse("[Red]0").is_date());
        assert!(NumFmt::for_id(14, None).is_date());
        assert!(!NumFmt::parse("0;\"date\"").is_date_for(-1.0));
    }

    #[test]
    fn text() {
        assert_eq!(NumFmt::parse("@").text("x"), "x");
        assert_eq!(NumFmt::parse("0;-0;0;\"<\"@\">\"").text("x"), "<x>");
        assert_eq!(NumFmt::parse("0.00").text("x"), "x");
        assert_eq!(NumFmt::parse("_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-").text("x"), " x ");
    }
}
