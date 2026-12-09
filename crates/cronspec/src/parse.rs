//! One parser per dialect. Each accepts exactly what its reference accepts
//! (cronie, robfig/cron, Quartz) or what its documentation describes
//! (GitHub Actions, AWS), and builds the shared [`Schedule`].

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::schedule::*;

/// A field of a cron expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Second,
    Minute,
    Hour,
    DayOfMonth,
    Month,
    DayOfWeek,
    Year,
}

impl Field {
    pub const fn name(self) -> &'static str {
        match self {
            Field::Second => "second",
            Field::Minute => "minute",
            Field::Hour => "hour",
            Field::DayOfMonth => "day-of-month",
            Field::Month => "month",
            Field::DayOfWeek => "day-of-week",
            Field::Year => "year",
        }
    }
}

/// Why an expression was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Wrong number of fields.
    FieldCount,
    /// Characters the dialect does not accept here.
    Syntax,
    /// A value outside the field's range.
    Range,
    /// A zero, missing or out-of-range step.
    Step,
    /// A range whose end is before its start.
    Reversed,
    /// Valid in the dialect but not a time schedule cronspec can compute
    /// (`@reboot`, cronie's random `~`, robfig's `@every`).
    Unsupported,
    /// Quartz/AWS: day-of-month and day-of-week must have exactly one `?`.
    DayFields,
    /// Quartz accepts it, but its scheduler then behaves erratically
    /// (see FINDINGS.md); cronspec refuses to guess.
    Erratic,
}

impl ErrorKind {
    pub const fn code(self) -> &'static str {
        match self {
            ErrorKind::FieldCount => "field-count",
            ErrorKind::Syntax => "syntax",
            ErrorKind::Range => "range",
            ErrorKind::Step => "step",
            ErrorKind::Reversed => "reversed-range",
            ErrorKind::Unsupported => "unsupported",
            ErrorKind::DayFields => "day-fields",
            ErrorKind::Erratic => "erratic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub dialect: Dialect,
    pub kind: ErrorKind,
    pub field: Option<Field>,
    pub detail: String,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.dialect, self.kind.code())?;
        if let Some(fl) = self.field {
            write!(f, " in {} field", fl.name())?;
        }
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}

fn err(d: Dialect, kind: ErrorKind, field: Option<Field>, detail: impl Into<String>) -> ParseError {
    ParseError { dialect: d, kind, field, detail: detail.into() }
}

/// Error text for the field-at-a-time parsers (robfig, GitHub).
fn field_msg(kind: ErrorKind, text: &str, lo: u64, hi: u64, field: Field) -> String {
    match kind {
        ErrorKind::Range if field == Field::DayOfWeek && hi == 6 => format!("`{text}`: weekdays are 0-6 or SUN-SAT (7 is not accepted)"),
        ErrorKind::Range => format!("`{text}`: values are {lo}-{hi}"),
        ErrorKind::Reversed => format!("`{text}`: the range runs backwards"),
        ErrorKind::Step => format!("`{text}`: the step must be a positive number"),
        _ => format!("`{text}` is not understood"),
    }
}

/// Parse `expr` with the rules of `dialect`.
pub fn parse(dialect: Dialect, expr: &str) -> Result<Schedule, ParseError> {
    match dialect {
        Dialect::Cronie => cronie::parse(expr),
        Dialect::K8s => robfig::parse(expr),
        Dialect::Quartz => quartz::parse(expr),
        Dialect::Github => github::parse(expr),
        Dialect::Aws => aws::parse(expr),
    }
}

fn bits(lo: u32, hi: u32, step: u32) -> u64 {
    let mut b = 0u64;
    let mut i = lo;
    while i <= hi {
        b |= 1 << i;
        i += step;
    }
    b
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

fn set_day_rule(s: &mut Schedule) {
    s.rule = if s.stars & (DOM_STAR | DOW_STAR) != 0 { DayRule::And } else { DayRule::Or };
}

/// cronie: a transcription of the `entry.c` state machine (`load_entry`,
/// `get_list`, `get_range`, `get_number`, `set_element`) for the five time
/// fields, with the command replaced by a sentinel.
mod cronie {
    use super::*;

    const EOF: i32 = -1;
    const CMD: u8 = 0x01;
    /// `MAX_TEMPSTR` in cronie macros.h: get_number gives up on a token this long.
    const MAX_TEMPSTR: usize = 131072;

    struct Src {
        b: Vec<u8>,
        i: usize,
        random: bool,
        /// Why the state machine gave up, for the error message (cronie
        /// itself only prints "bad minute" and so on).
        why: Option<(ErrorKind, String)>,
    }

    impl Src {
        fn fail(&mut self, kind: ErrorKind, why: impl Into<String>) -> i32 {
            if self.why.is_none() {
                self.why = Some((kind, why.into()));
            }
            EOF
        }
        /// The token that starts at the read position, for messages.
        fn token(&self) -> String {
            let rest = self.b.get(self.i..).unwrap_or(&[]);
            let end = rest.iter().position(|&c| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
            if end == 0 {
                return match rest.first() {
                    Some(&c) if c != CMD && c != b'\n' => format!("`{}`", c as char),
                    _ => "the end of the field".into(),
                };
            }
            format!("`{}`", String::from_utf8_lossy(&rest[..end.min(24)]))
        }
        fn get(&mut self) -> i32 {
            let c = self.b.get(self.i).map_or(EOF, |&c| c as i32);
            self.i += 1;
            c
        }
        fn unget(&mut self) {
            self.i -= 1;
        }
    }

    fn is_sep(c: i32) -> bool {
        c == b'\t' as i32 || c == b'\n' as i32 || c == b' ' as i32 || c == b',' as i32
    }

    fn get_number(src: &mut Src, low: i32, names: Option<&[&str]>) -> Option<i32> {
        let start = src.i;
        let mut len = 0;
        loop {
            let c = src.get();
            if c != EOF && (c as u8).is_ascii_alphanumeric() {
                len += 1;
                if len >= MAX_TEMPSTR {
                    src.unget();
                    return None;
                }
            } else {
                break;
            }
        }
        src.unget();
        if len == 0 {
            return None;
        }
        let tok = &src.b[start..start + len];
        if tok.iter().all(u8::is_ascii_digit) {
            let mut v: i64 = 0;
            for &c in tok {
                v = (v * 10 + (c - b'0') as i64).min(i64::from(i32::MAX) + 1);
            }
            return (v <= i32::MAX as i64).then_some(v as i32);
        }
        let names = names?;
        for (i, n) in names.iter().enumerate() {
            if n.as_bytes().eq_ignore_ascii_case(tok) {
                return Some(i as i32 + low);
            }
        }
        None
    }

    fn expected(tok: &str, names: Option<&[&str]>) -> String {
        if tok.len() > 2 && tok[1..tok.len() - 1].bytes().all(|c| c.is_ascii_digit()) {
            return format!("{tok} does not fit an int");
        }
        match names {
            Some(n) if n.len() == 12 => format!("expected a number or a month name, found {tok}"),
            Some(_) => format!("expected a number or a weekday name, found {tok}"),
            None => format!("expected a number, found {tok}"),
        }
    }

    #[derive(PartialEq, Clone, Copy)]
    enum St {
        Start,
        Ast,
        Step,
        Terms,
        Num1,
        Range,
        RangeNum2,
        Random,
        Finish,
    }

    fn get_range(src: &mut Src, bits: &mut u64, low: i32, high: i32, names: Option<&[&str]>) -> i32 {
        let mut step = 1;
        let (mut lo, mut hi) = (0i32, 0i32);
        let mut st = St::Start;
        let mut ch = EOF;
        while st != St::Finish {
            ch = src.get();
            if ch == EOF {
                break;
            }
            match st {
                St::Start => {
                    if ch == b'*' as i32 {
                        lo = low;
                        hi = high;
                        st = St::Ast;
                    } else if ch == b'~' as i32 {
                        lo = low;
                        st = St::Random;
                    } else {
                        src.unget();
                        let tok = src.token();
                        match get_number(src, low, names) {
                            Some(v) => {
                                lo = v;
                                st = St::Num1;
                            }
                            None => return src.fail(ErrorKind::Syntax, expected(&tok, names)),
                        }
                    }
                }
                St::Ast => {
                    if ch == b'/' as i32 {
                        st = St::Step;
                    } else if is_sep(ch) {
                        st = St::Finish;
                    } else {
                        src.unget();
                        let tok = src.token();
                        return src.fail(ErrorKind::Syntax, format!("unexpected {tok} after `*`"));
                    }
                }
                St::Step => {
                    src.unget();
                    let tok = src.token();
                    match get_number(src, 0, None) {
                        Some(v) if v != 0 => {
                            step = v;
                            st = St::Terms;
                        }
                        Some(_) => return src.fail(ErrorKind::Step, "a step of 0"),
                        None => return src.fail(ErrorKind::Step, format!("the step must be a number, found {tok}")),
                    }
                }
                St::Terms => {
                    if is_sep(ch) {
                        st = St::Finish;
                    } else {
                        src.unget();
                        let tok = src.token();
                        return src.fail(ErrorKind::Syntax, format!("unexpected {tok} after the step"));
                    }
                }
                St::Num1 => {
                    if ch == b'-' as i32 {
                        st = St::Range;
                    } else if ch == b'~' as i32 {
                        st = St::Random;
                    } else if is_sep(ch) {
                        hi = lo;
                        st = St::Finish;
                    } else if ch == b'/' as i32 {
                        return src.fail(ErrorKind::Step, format!("`{lo}/step` is not cronie syntax: a step needs `*` or a range (`{lo}-{high}/step`)"));
                    } else {
                        src.unget();
                        let tok = src.token();
                        return src.fail(ErrorKind::Syntax, format!("unexpected {tok} after `{lo}`"));
                    }
                }
                St::Range => {
                    src.unget();
                    let tok = src.token();
                    match get_number(src, low, names) {
                        Some(v) => {
                            hi = v;
                            st = St::RangeNum2;
                        }
                        None => return src.fail(ErrorKind::Syntax, expected(&tok, names)),
                    }
                }
                St::RangeNum2 => {
                    if lo > hi && hi == 0 && high == 7 {
                        hi = 7;
                    }
                    if lo > hi {
                        return src.fail(ErrorKind::Reversed, format!("range {lo}-{hi} runs backwards (cronie wraps only `N-0` in day-of-week)"));
                    }
                    if ch == b'/' as i32 {
                        st = St::Step;
                    } else if is_sep(ch) {
                        st = St::Finish;
                    } else {
                        src.unget();
                        let tok = src.token();
                        return src.fail(ErrorKind::Syntax, format!("unexpected {tok} after the range"));
                    }
                }
                St::Random => {
                    if is_sep(ch) {
                        hi = high;
                        st = St::Finish;
                    } else {
                        src.unget();
                        let tok = src.token();
                        match get_number(src, low, names) {
                            Some(v) => {
                                hi = v;
                                st = St::Terms;
                            }
                            None => return src.fail(ErrorKind::Syntax, expected(&tok, names)),
                        }
                    }
                    if lo > hi {
                        return src.fail(ErrorKind::Reversed, format!("random range {lo}~{hi} runs backwards"));
                    }
                    // cronie draws a random value here; cronspec only
                    // records that it happened.
                    src.random = true;
                    hi = lo;
                }
                St::Finish => unreachable!(),
            }
        }
        if st != St::Finish || ch == EOF {
            return src.fail(ErrorKind::Syntax, "the line ends inside the field");
        }
        if hi < low || hi > high {
            return src.fail(ErrorKind::Range, format!("{hi} is outside {low}-{high}"));
        }
        let mut i = lo;
        while i <= hi {
            if i < low || i > high {
                src.unget();
                return src.fail(ErrorKind::Range, format!("{i} is outside {low}-{high}"));
            }
            *bits |= 1 << (i - low);
            i += step;
        }
        ch
    }

    fn get_list(src: &mut Src, bits: &mut u64, low: i32, high: i32, names: Option<&[&str]>) -> i32 {
        *bits = 0;
        src.unget();
        let mut ch;
        loop {
            ch = get_range(src, bits, low, high, names);
            if ch == EOF {
                return EOF;
            }
            if ch != b',' as i32 {
                break;
            }
        }
        while ch != b'\t' as i32 && ch != b' ' as i32 && ch != b'\n' as i32 && ch != EOF {
            ch = src.get();
        }
        while ch == b'\t' as i32 || ch == b' ' as i32 {
            ch = src.get();
        }
        ch
    }

    const MONTH_NAMES: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const DOW_NAMES: [&str; 8] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

    pub fn parse(expr: &str) -> Result<Schedule, ParseError> {
        let d = Dialect::Cronie;
        let t = expr.trim_matches([' ', '\t']);
        let ntok = t.split([' ', '\t']).filter(|s| !s.is_empty()).count();
        let mut b = t.as_bytes().to_vec();
        b.extend_from_slice(&[b' ', CMD, b'\n']);
        let mut src = Src { b, i: 0, random: false, why: None };
        let mut s = Schedule::empty(d);
        let mut ch = src.get();
        if ch == b'@' as i32 {
            let start = src.i;
            loop {
                ch = src.get();
                if ch == EOF || ch == b' ' as i32 || ch == b'\t' as i32 || ch == b'\n' as i32 {
                    break;
                }
            }
            let name = core::str::from_utf8(&src.b[start..src.i - 1]).unwrap_or("");
            let (all_min, all_h, all_dom, all_mon, all_dow) = (bits(0, 59, 1), bits(0, 23, 1) as u32, (bits(1, 31, 1)) as u32, bits(1, 12, 1) as u16, 0x7fu8);
            s.min = 1;
            s.hour = 1;
            s.dom = all_dom;
            s.mon = all_mon;
            s.dow = all_dow;
            let _ = all_min;
            match name {
                "reboot" => return Err(err(d, ErrorKind::Unsupported, None, "@reboot runs at daemon start, not at a time")),
                "yearly" | "annually" => {
                    s.dom = 1 << 1;
                    s.mon = 1 << 1;
                    s.stars = DOW_STAR;
                }
                "monthly" => {
                    s.dom = 1 << 1;
                    s.stars = DOW_STAR;
                }
                "weekly" => {
                    s.dow = 1;
                    s.stars = DOM_STAR;
                }
                "daily" | "midnight" => s.stars = DOM_STAR | DOW_STAR,
                "hourly" => {
                    s.hour = all_h;
                    s.stars = HR_STAR | DOM_STAR | DOW_STAR;
                }
                _ => return Err(err(d, ErrorKind::Syntax, None, format!("unknown @{name}"))),
            }
            while ch == b' ' as i32 || ch == b'\t' as i32 {
                ch = src.get();
            }
        } else {
            let fields: [(Field, i32, i32, Option<&[&str]>, u8); 5] = [
                (Field::Minute, 0, 59, None, MIN_STAR),
                (Field::Hour, 0, 23, None, HR_STAR),
                (Field::DayOfMonth, 1, 31, None, DOM_STAR),
                (Field::Month, 1, 12, Some(&MONTH_NAMES), 0),
                (Field::DayOfWeek, 0, 7, Some(&DOW_NAMES), DOW_STAR),
            ];
            let mut out = [0u64; 5];
            for (k, (field, lo, hi, names, star)) in fields.into_iter().enumerate() {
                if ch == b'*' as i32 {
                    s.stars |= star;
                }
                ch = get_list(&mut src, &mut out[k], lo, hi, names);
                if ch == EOF {
                    if ntok < 5 {
                        return Err(err(d, ErrorKind::FieldCount, Some(field), format!("{ntok} fields; cronie needs 5 and a command")));
                    }
                    let (kind, why) = src.why.take().unwrap_or((ErrorKind::Syntax, "rejected by cronie entry.c".into()));
                    return Err(err(d, kind, Some(field), why));
                }
            }
            s.min = out[0];
            s.hour = out[1] as u32;
            s.dom = (out[2] << 1) as u32;
            s.mon = (out[3] << 1) as u16;
            s.dow = (out[4] & 0x7f) as u8 | (out[4] >> 7) as u8;
        }
        if ch != CMD as i32 {
            return Err(err(d, ErrorKind::FieldCount, None, "more than 5 fields: crontab would run the rest of the line as the command"));
        }
        if src.random {
            return Err(err(d, ErrorKind::Unsupported, None, "`~` picks a random value when the crontab is loaded"));
        }
        set_day_rule(&mut s);
        Ok(s)
    }
}

/// robfig/cron v3.0.1 `ParseStandard`: a transcription of `parser.go`
/// (`Parse`, `getField`, `getRange`, `parseIntOrName`, `parseDescriptor`).
mod robfig {
    use super::*;

    const STAR: u64 = 1 << 63;

    fn atoi(s: &str) -> Option<u64> {
        let t = s.strip_prefix('+').unwrap_or(s);
        if t.is_empty() || !t.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let mut v: u64 = 0;
        for c in t.bytes() {
            v = v.checked_mul(10)?.checked_add((c - b'0') as u64)?;
        }
        (v <= i64::MAX as u64).then_some(v)
    }

    fn int_or_name(s: &str, names: Option<&[&str]>, base: u64) -> Result<u64, ErrorKind> {
        if let Some(n) = names {
            let low = s.to_ascii_lowercase();
            if let Some(i) = n.iter().position(|x| *x == low) {
                return Ok(i as u64 + base);
            }
        }
        atoi(s).ok_or(ErrorKind::Syntax)
    }

    fn get_range(e: &str, min: u64, max: u64, names: Option<&[&str]>, base: u64) -> Result<u64, ErrorKind> {
        let rs: Vec<&str> = e.split('/').collect();
        let lh: Vec<&str> = rs[0].split('-').collect();
        let single = lh.len() == 1;
        let (mut start, mut end);
        let mut extra = 0;
        if lh[0] == "*" || lh[0] == "?" {
            start = min;
            end = max;
            extra = STAR;
        } else {
            start = int_or_name(lh[0], names, base)?;
            end = match lh.len() {
                1 => start,
                2 => int_or_name(lh[1], names, base)?,
                _ => return Err(ErrorKind::Syntax),
            };
        }
        let step = match rs.len() {
            1 => 1,
            2 => {
                let st = atoi(rs[1]).ok_or(ErrorKind::Step)?;
                if single {
                    end = max;
                }
                if st > 1 {
                    extra = 0;
                }
                st
            }
            _ => return Err(ErrorKind::Syntax),
        };
        if start < min || end > max {
            return Err(ErrorKind::Range);
        }
        if start > end {
            return Err(ErrorKind::Reversed);
        }
        if step == 0 {
            return Err(ErrorKind::Step);
        }
        let _ = &mut start;
        Ok(super::bits(start as u32, end as u32, step.min(64) as u32) | extra)
    }

    fn get_field(f: &str, min: u64, max: u64, names: Option<&[&str]>, base: u64) -> Result<u64, ErrorKind> {
        let mut b = 0;
        for r in f.split(',').filter(|x| !x.is_empty()) {
            b |= get_range(r, min, max, names, base)?;
        }
        Ok(b)
    }

    pub fn parse(spec: &str) -> Result<Schedule, ParseError> {
        let d = Dialect::K8s;
        if spec.is_empty() {
            return Err(err(d, ErrorKind::FieldCount, None, "empty spec string"));
        }
        let mut s = Schedule::empty(d);
        let mut spec = spec;
        if spec.starts_with("TZ=") || spec.starts_with("CRON_TZ=") {
            // robfig slices spec[eq+1:i] with i = index of the first space;
            // without a space it panics (FINDINGS.md F3).
            let Some(i) = spec.find(' ') else {
                return Err(err(d, ErrorKind::Erratic, None, "CRON_TZ= without a following space makes robfig/cron v3.0.1 panic"));
            };
            let eq = spec.find('=').unwrap();
            if eq + 1 > i {
                return Err(err(d, ErrorKind::Erratic, None, "CRON_TZ= prefix with a space before '=' makes robfig/cron v3.0.1 panic"));
            }
            s.tz = Some(spec[eq + 1..i].to_string());
            spec = spec[i..].trim_matches(|c: char| c.is_whitespace());
        }
        if spec.starts_with('@') {
            let (all_dom, all_dow, all_mon) = (bits(1, 31, 1) as u32, 0x7f, bits(1, 12, 1) as u16);
            s.min = 1;
            s.hour = 1;
            s.dom = all_dom;
            s.mon = all_mon;
            s.dow = all_dow;
            match spec {
                "@yearly" | "@annually" => {
                    s.dom = 2;
                    s.mon = 2;
                    s.stars = DOW_STAR;
                }
                "@monthly" => {
                    s.dom = 2;
                    s.stars = DOW_STAR;
                }
                "@weekly" => {
                    s.dow = 1;
                    s.stars = DOM_STAR;
                }
                "@daily" | "@midnight" => s.stars = DOM_STAR | DOW_STAR,
                "@hourly" => {
                    s.hour = bits(0, 23, 1) as u32;
                    s.stars = DOM_STAR | DOW_STAR;
                }
                _ if spec.starts_with("@every ") => {
                    return Err(err(d, ErrorKind::Unsupported, None, "@every is a fixed interval from start-up, not a calendar schedule"));
                }
                _ => return Err(err(d, ErrorKind::Syntax, None, format!("unrecognized descriptor: {spec}"))),
            }
            set_day_rule(&mut s);
            return Ok(s);
        }
        let f: Vec<&str> = spec.split(|c: char| c.is_whitespace()).filter(|x| !x.is_empty()).collect();
        if f.len() != 5 {
            return Err(err(d, ErrorKind::FieldCount, None, format!("expected exactly 5 fields, found {}", f.len())));
        }
        let spec: [(Field, u64, u64, Option<&[&str]>, u64); 5] = [
            (Field::Minute, 0, 59, None, 0),
            (Field::Hour, 0, 23, None, 0),
            (Field::DayOfMonth, 1, 31, None, 0),
            (Field::Month, 1, 12, Some(&MONTHS), 1),
            (Field::DayOfWeek, 0, 6, Some(&DAYS), 0),
        ];
        let mut out = [0u64; 5];
        for (k, (field, lo, hi, names, base)) in spec.into_iter().enumerate() {
            out[k] = get_field(f[k], lo, hi, names, base).map_err(|kind| err(d, kind, Some(field), field_msg(kind, f[k], lo, hi, field)))?;
        }
        s.min = out[0] & !STAR;
        s.hour = (out[1] & !STAR) as u32;
        s.dom = (out[2] & !STAR) as u32;
        s.mon = (out[3] & !STAR) as u16;
        s.dow = (out[4] & !STAR) as u8;
        if out[2] & STAR != 0 {
            s.stars |= DOM_STAR;
        }
        if out[4] & STAR != 0 {
            s.stars |= DOW_STAR;
        }
        set_day_rule(&mut s);
        Ok(s)
    }
}

/// GitHub Actions: the five-field syntax its documentation describes
/// (`* , - /`, JAN-DEC, SUN-SAT, day-of-week 0-6, `N/step`), no macros.
mod github {
    use super::*;

    pub(super) fn value(t: &str, lo: u32, hi: u32, names: Option<&[&str]>, base: u32) -> Option<u32> {
        if !t.is_empty() && t.len() <= 4 && t.bytes().all(|c| c.is_ascii_digit()) {
            let v: u32 = t.parse().ok()?;
            return (lo..=hi).contains(&v).then_some(v);
        }
        let n = names?;
        let low = t.to_ascii_lowercase();
        n.iter().position(|x| *x == low).map(|i| i as u32 + base)
    }

    pub(super) fn field(f: &str, lo: u32, hi: u32, names: Option<&[&str]>, base: u32) -> Result<u64, ErrorKind> {
        let mut b = 0;
        for e in f.split(',') {
            let (r, step) = match e.split_once('/') {
                Some((r, s)) => {
                    let st: u32 = if !s.is_empty() && s.len() <= 4 && s.bytes().all(|c| c.is_ascii_digit()) {
                        s.parse().map_err(|_| ErrorKind::Step)?
                    } else {
                        return Err(ErrorKind::Step);
                    };
                    if st == 0 {
                        return Err(ErrorKind::Step);
                    }
                    (r, Some(st))
                }
                None => (e, None),
            };
            let (a, z) = if r == "*" {
                (lo, hi)
            } else if let Some((x, y)) = r.split_once('-') {
                let a = value(x, lo, hi, names, base).ok_or(ErrorKind::Range)?;
                let z = value(y, lo, hi, names, base).ok_or(ErrorKind::Range)?;
                if a > z {
                    return Err(ErrorKind::Reversed);
                }
                (a, z)
            } else {
                let a = value(r, lo, hi, names, base).ok_or(ErrorKind::Range)?;
                (a, if step.is_some() { hi } else { a })
            };
            b |= bits(a, z, step.unwrap_or(1));
        }
        Ok(b)
    }

    pub fn parse(expr: &str) -> Result<Schedule, ParseError> {
        let d = Dialect::Github;
        let f: Vec<&str> = expr.split([' ', '\t']).filter(|x| !x.is_empty()).collect();
        if f.len() == 1 && f[0].starts_with('@') {
            return Err(err(d, ErrorKind::Syntax, None, "GitHub Actions does not support @hourly/@daily/... shortcuts"));
        }
        if f.len() != 5 {
            return Err(err(d, ErrorKind::FieldCount, None, format!("expected 5 fields, found {}", f.len())));
        }
        let mut s = Schedule::empty(d);
        let spec: [(Field, u32, u32, Option<&[&str]>, u32, u8); 5] = [
            (Field::Minute, 0, 59, None, 0, MIN_STAR),
            (Field::Hour, 0, 23, None, 0, HR_STAR),
            (Field::DayOfMonth, 1, 31, None, 0, DOM_STAR),
            (Field::Month, 1, 12, Some(&MONTHS), 1, 0),
            (Field::DayOfWeek, 0, 6, Some(&DAYS), 0, DOW_STAR),
        ];
        let mut out = [0u64; 5];
        for (k, (field, lo, hi, names, base, star)) in spec.into_iter().enumerate() {
            out[k] = self::field(f[k], lo, hi, names, base).map_err(|kind| err(d, kind, Some(field), field_msg(kind, f[k], lo as u64, hi as u64, field)))?;
            if f[k].starts_with('*') {
                s.stars |= star;
            }
        }
        s.min = out[0];
        s.hour = out[1] as u32;
        s.dom = out[2] as u32;
        s.mon = out[3] as u16;
        s.dow = out[4] as u8;
        set_day_rule(&mut s);
        Ok(s)
    }
}

/// Quartz 2.5.2 `CronExpression`, reproduced behaviour for behaviour
/// (including the input it silently truncates), checked against the jar.
mod quartz {
    use super::*;

    const ALL: i32 = 99;
    const NO: i32 = 98;
    const LAST: i32 = 62; // "L"; "L-k" is LAST - k
    const LAST0: i32 = 32;

    #[derive(Default)]
    struct Q {
        sets: [BTreeSet<i32>; 7],
        near: BTreeSet<i32>,
        last_dow: bool,
        nth: i32,
        erratic: Option<&'static str>,
    }

    type R<T> = Result<T, (ErrorKind, &'static str)>;

    const SEC: usize = 0;
    const MIN: usize = 1;
    const HOUR: usize = 2;
    const DOM: usize = 3;
    const MON: usize = 4;
    const DOW: usize = 5;
    const YEAR: usize = 6;

    fn digit(c: u8) -> R<i32> {
        if c.is_ascii_digit() { Ok((c - b'0') as i32) } else { Err((ErrorKind::Syntax, "expected a digit")) }
    }

    fn at(s: &[u8], i: usize) -> R<u8> {
        s.get(i).copied().ok_or((ErrorKind::Syntax, "unexpected end of field"))
    }

    /// `getValue`: append the digits at s[i..] to `v`.
    fn value(v: i32, s: &[u8], mut i: usize) -> R<(i32, usize)> {
        let mut n: i64 = v as i64;
        let mut c = at(s, i)?;
        while c.is_ascii_digit() {
            n = n * 10 + (c - b'0') as i64;
            if n > i32::MAX as i64 {
                return Err((ErrorKind::Range, "number too large"));
            }
            i += 1;
            if i >= s.len() {
                break;
            }
            c = s[i];
        }
        Ok((n as i32, if i < s.len() { i } else { i + 1 }))
    }

    fn parse_int(s: &[u8]) -> Option<i32> {
        // Java Integer.parseInt: optional sign, decimal digits, no overflow.
        let (neg, d) = match s.first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        if d.is_empty() || !d.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut v: i64 = 0;
        for &c in d {
            v = v * 10 + (c - b'0') as i64;
            if v > i32::MAX as i64 + 1 {
                return None;
            }
        }
        let v = if neg { -v } else { v };
        (i32::MIN as i64..=i32::MAX as i64).contains(&v).then_some(v as i32)
    }

    fn incr_ok(incr: i32, t: usize) -> R<()> {
        let bad = match t {
            SEC | MIN => incr > 59,
            HOUR => incr > 23,
            DOM => incr > 31,
            DOW => incr > 7,
            MON => incr > 12,
            _ => false,
        };
        if bad { Err((ErrorKind::Step, "increment too large")) } else { Ok(()) }
    }

    impl Q {
        fn add(&mut self, val: i32, end: i32, incr: i32, t: usize) -> R<()> {
            let bad = match t {
                SEC | MIN => (!(0..=59).contains(&val) || end > 59) && val != ALL,
                HOUR => (!(0..=23).contains(&val) || end > 23) && val != ALL,
                DOM => (!(1..=31).contains(&val) || end > 31) && val != ALL && val != NO,
                MON => (!(1..=12).contains(&val) || end > 12) && val != ALL,
                DOW => (val == 0 || val > 7 || end > 7) && val != ALL && val != NO,
                _ => false,
            };
            if bad {
                return Err((ErrorKind::Range, "value out of range"));
            }
            let set = &mut self.sets[t];
            let mut incr = incr;
            if (incr == 0 || incr == -1) && val != ALL {
                set.insert(if val != -1 { val } else { NO });
                return Ok(());
            }
            let (mut start, mut stop) = (val, end);
            if val == ALL && incr <= 0 {
                incr = 1;
                set.insert(ALL);
            }
            let (lo, hi) = match t {
                SEC | MIN => (0, 59),
                HOUR => (0, 23),
                DOM => (1, 31),
                MON => (1, 12),
                DOW => (1, 7),
                _ => (1970, 2026 + 100),
            };
            if stop == -1 {
                stop = hi;
            }
            if start == -1 || start == ALL {
                start = lo;
            }
            let mut max = -1;
            if stop < start {
                max = match t {
                    SEC | MIN => 60,
                    HOUR => 24,
                    MON => 12,
                    DOW => 7,
                    DOM => 31,
                    _ => return Err((ErrorKind::Reversed, "start year must be less than stop year")),
                };
                stop += max;
            }
            let mut i = start;
            while i <= stop {
                if max == -1 {
                    set.insert(i);
                } else {
                    let mut v = i % max;
                    if v == 0 && matches!(t, MON | DOW | DOM) {
                        v = max;
                    }
                    set.insert(v);
                }
                i += incr;
            }
            Ok(())
        }

        fn check_next(&mut self, pos: usize, s: &[u8], val: i32, t: usize) -> R<()> {
            let mut i = pos;
            if i >= s.len() {
                return self.add(val, -1, -1, t);
            }
            let c = s[i];
            match c {
                b'L' => {
                    if t != DOW {
                        return Err((ErrorKind::Syntax, "'L' not valid here"));
                    }
                    if !(1..=7).contains(&val) {
                        return Err((ErrorKind::Range, "day-of-week must be 1-7"));
                    }
                    self.last_dow = true;
                    self.sets[t].insert(val);
                    Ok(())
                }
                b'W' => {
                    if t != DOM {
                        return Err((ErrorKind::Syntax, "'W' not valid here"));
                    }
                    if val > 31 {
                        return Err((ErrorKind::Range, "W day above 31"));
                    }
                    if val == 0 {
                        self.erratic.get_or_insert("Quartz 2.5.2 accepts `0W` and then never runs it");
                    }
                    self.near.insert(val);
                    Ok(())
                }
                b'#' => {
                    if t != DOW {
                        return Err((ErrorKind::Syntax, "'#' not valid here"));
                    }
                    match parse_int(&s[i + 1..]) {
                        Some(n) if (1..=5).contains(&n) => self.nth = n,
                        _ => return Err((ErrorKind::Syntax, "'#' needs 1-5")),
                    }
                    if !(1..=7).contains(&val) {
                        // Quartz stores it unchecked and then computes
                        // dates from an impossible weekday.
                        self.erratic.get_or_insert("Quartz 2.5.2 accepts a weekday outside 1-7 before `#` (0 acts as Saturday, 8 and above never run)");
                    }
                    self.sets[t].insert(val);
                    Ok(())
                }
                b'-' => {
                    i += 1;
                    let v = digit(at(s, i)?)?;
                    let mut end = v;
                    i += 1;
                    if i >= s.len() {
                        return self.add(val, end, 1, t);
                    }
                    if s[i].is_ascii_digit() {
                        let (e, p) = value(v, s, i)?;
                        end = e;
                        i = p;
                    }
                    if i < s.len() && s[i] == b'/' {
                        i += 1;
                        let v2 = digit(at(s, i)?)?;
                        i += 1;
                        if i >= s.len() {
                            return self.add(val, end, v2, t);
                        }
                        if s[i].is_ascii_digit() {
                            let (v3, _) = value(v2, s, i)?;
                            return self.add(val, end, v3, t);
                        }
                        self.add(val, end, v2, t)
                    } else {
                        self.add(val, end, 1, t)
                    }
                }
                b'/' => {
                    if i + 1 >= s.len() {
                        return Err((ErrorKind::Step, "'/' must be followed by an integer"));
                    }
                    i += 1;
                    let v2 = digit(s[i])?;
                    i += 1;
                    if i >= s.len() {
                        incr_ok(v2, t)?;
                        return self.add(val, -1, v2, t);
                    }
                    if s[i].is_ascii_digit() {
                        let (v3, _) = value(v2, s, i)?;
                        incr_ok(v3, t)?;
                        return self.add(val, -1, v3, t);
                    }
                    Err((ErrorKind::Syntax, "unexpected character after '/'"))
                }
                _ => self.add(val, -1, 0, t),
            }
        }

        fn store(&mut self, s: &[u8], t: usize) -> R<()> {
            let mut i = 0;
            let c = s[0];
            let is_l_form = s == b"L" || s == b"LW" || {
                // ^L-[0-9]*[W]?$
                s.starts_with(b"L-") && {
                    let rest = &s[2..];
                    let rest = rest.strip_suffix(b"W").unwrap_or(rest);
                    rest.iter().all(u8::is_ascii_digit)
                }
            };
            if c.is_ascii_uppercase() && !is_l_form {
                if s.len() < 3 {
                    return Err((ErrorKind::Syntax, "name shorter than 3 letters"));
                }
                let sub = &s[0..3];
                let lookup = |n: &[&str], sub: &[u8]| n.iter().position(|x| x.as_bytes().eq_ignore_ascii_case(sub));
                let sval;
                let mut eval = -1;
                if t == MON {
                    sval = lookup(&MONTHS, sub).ok_or((ErrorKind::Range, "bad month name"))? as i32 + 1;
                    if s.len() > 3 && s[3] == b'-' {
                        i += 4;
                        let sub = s.get(i..i + 3).ok_or((ErrorKind::Syntax, "bad month range"))?;
                        eval = lookup(&MONTHS, sub).ok_or((ErrorKind::Range, "bad month name"))? as i32 + 1;
                    }
                } else if t == DOW {
                    sval = lookup(&DAYS, sub).ok_or((ErrorKind::Range, "bad day name"))? as i32 + 1;
                    if s.len() > 3 {
                        match s[3] {
                            b'-' => {
                                i += 4;
                                let sub = s.get(i..i + 3).ok_or((ErrorKind::Syntax, "bad day range"))?;
                                eval = lookup(&DAYS, sub).ok_or((ErrorKind::Range, "bad day name"))? as i32 + 1;
                            }
                            b'#' => {
                                i += 4;
                                match parse_int(&s[i.min(s.len())..]) {
                                    Some(n) if (1..=5).contains(&n) && i <= s.len() => self.nth = n,
                                    _ => return Err((ErrorKind::Syntax, "'#' needs 1-5")),
                                }
                            }
                            b'L' => self.last_dow = true,
                            _ => {}
                        }
                    }
                } else {
                    return Err((ErrorKind::Syntax, "names are only allowed in month and day-of-week"));
                }
                let incr = if eval != -1 { 1 } else { 0 };
                return self.add(sval, eval, incr, t);
            }
            if c == b'?' {
                i += 1;
                if i + 1 < s.len() && s[i] != b' ' && s[i + 1] != b'\t' {
                    return Err((ErrorKind::Syntax, "illegal character after '?'"));
                }
                if t != DOW && t != DOM {
                    return Err((ErrorKind::Syntax, "'?' only in day-of-month or day-of-week"));
                }
                if t == DOW && self.sets[DOM].last() == Some(&NO) {
                    return Err((ErrorKind::DayFields, "'?' in both day fields"));
                }
                return self.add(NO, -1, 0, t);
            }
            if c == b'*' || c == b'/' {
                if c == b'*' && i + 1 >= s.len() {
                    return self.add(ALL, -1, 0, t);
                } else if c == b'/' && (i + 1 >= s.len() || s[i + 1] == b' ' || s[i + 1] == b'\t') {
                    return Err((ErrorKind::Step, "'/' must be followed by an integer"));
                } else if c == b'*' {
                    i += 1;
                }
                let incr;
                if s[i] == b'/' {
                    i += 1;
                    if i >= s.len() {
                        return Err((ErrorKind::Step, "unexpected end of string"));
                    }
                    incr = parse_int(&s[i..]).ok_or((ErrorKind::Step, "bad increment"))?;
                    incr_ok(incr, t)?;
                    if incr < 0 {
                        self.erratic.get_or_insert("Quartz 2.5.2 accepts a negative step (`*/-2` runs every minute)");
                    }
                } else {
                    incr = 1;
                }
                return self.add(ALL, -1, incr, t);
            }
            if c == b'L' {
                if t < DOM {
                    return Err((ErrorKind::Syntax, "'L' not valid in second, minute or hour"));
                }
                i += 1;
                if t == DOW {
                    return self.add(7, 7, 0, t);
                }
                if t == DOM {
                    let mut dom = LAST;
                    let mut near = false;
                    if s.len() > i {
                        if s[i] == b'-' {
                            let (off, p) = value(0, s, i + 1)?;
                            if off > 30 {
                                return Err((ErrorKind::Range, "offset from last day must be <= 30"));
                            }
                            dom -= off;
                            i = p;
                        }
                        if s.len() > i && s[i] == b'W' {
                            near = true;
                        }
                    }
                    if near {
                        self.near.insert(dom);
                    } else {
                        self.sets[DOM].insert(dom);
                    }
                }
                return Ok(());
            }
            if c.is_ascii_digit() {
                let mut val = (c - b'0') as i32;
                i += 1;
                if i >= s.len() {
                    return self.add(val, -1, -1, t);
                }
                if s[i].is_ascii_digit() {
                    let (v, p) = value(val, s, i)?;
                    val = v;
                    i = p;
                }
                return self.check_next(i, s, val, t);
            }
            Err((ErrorKind::Syntax, "unexpected character"))
        }
    }

    pub fn parse(expr: &str) -> Result<Schedule, ParseError> {
        let d = Dialect::Quartz;
        let up = expr.to_ascii_uppercase();
        let toks: Vec<&str> = up.split([' ', '\t']).filter(|x| !x.is_empty()).collect();
        if toks.len() > 7 || toks.len() < 6 {
            return Err(err(d, ErrorKind::FieldCount, None, format!("expected 6 or 7 fields, found {}", toks.len())));
        }
        let fields = [Field::Second, Field::Minute, Field::Hour, Field::DayOfMonth, Field::Month, Field::DayOfWeek, Field::Year];
        let mut q = Q::default();
        for (t, tok) in toks.iter().enumerate() {
            let fe = |k: ErrorKind, m: &str| err(d, k, Some(fields[t]), m);
            let tb = tok.as_bytes();
            if t == DOW && tb.contains(&b'L') && tb.len() > 1 && tb.contains(&b',') {
                return Err(fe(ErrorKind::Syntax, "'L' with other days of the week is not supported"));
            }
            if t == DOW && tb.iter().filter(|&&c| c == b'#').count() > 1 {
                return Err(fe(ErrorKind::Syntax, "multiple '#' days are not supported"));
            }
            for v in tok.split(',').filter(|x| !x.is_empty()) {
                q.store(v.as_bytes(), t).map_err(|(k, m)| fe(k, m))?;
            }
        }
        if toks.len() == 6 {
            q.add(ALL, -1, 0, YEAR).ok();
        }
        let dom_spec = !q.sets[DOM].contains(&NO);
        let dow_spec = !q.sets[DOW].contains(&NO);
        if dom_spec == dow_spec {
            return Err(err(d, ErrorKind::DayFields, None, "exactly one of day-of-month and day-of-week must be '?'"));
        }
        if let Some(what) = q.erratic {
            return Err(err(d, ErrorKind::Erratic, None, what));
        }
        let mut s = Schedule::empty(d);
        let to_bits = |set: &BTreeSet<i32>, lo: i32, hi: i32| -> u64 { set.iter().filter(|&&v| (lo..=hi).contains(&v)).fold(0u64, |b, &v| b | 1 << v) };
        s.sec = to_bits(&q.sets[SEC], 0, 59);
        s.min = to_bits(&q.sets[MIN], 0, 59);
        s.hour = to_bits(&q.sets[HOUR], 0, 23) as u32;
        s.mon = to_bits(&q.sets[MON], 1, 12) as u16;
        s.dom = to_bits(&q.sets[DOM], 1, 31) as u32;
        for &v in &q.sets[DOM] {
            if (LAST0..=LAST).contains(&v) {
                s.dom_last |= 1 << (LAST - v);
            }
        }
        for &v in &q.near {
            if (1..=31).contains(&v) {
                s.dom_near |= 1 << v;
            } else if (LAST0..=LAST).contains(&v) {
                s.dom_near_last |= 1 << (LAST - v);
            }
        }
        // Quartz uses only the smallest day-of-week value with `L` and `#`.
        let dows: Vec<i32> = q.sets[DOW].iter().copied().filter(|v| (1..=7).contains(v)).collect();
        if q.last_dow || q.nth > 0 {
            if let Some(&first) = q.sets[DOW].iter().next() {
                if (1..=7).contains(&first) {
                    s.dow = 1 << (first - 1);
                }
            }
        } else {
            s.dow = dows.iter().fold(0u8, |b, &v| b | 1 << (v - 1));
        }
        s.dow_last = q.last_dow;
        s.dow_nth = q.nth as u8;
        let mut years = [0u64; YEARS / 64];
        for &y in &q.sets[YEAR] {
            let k = y as i64 - YEAR0;
            if (0..YEARS as i64).contains(&k) {
                years[k as usize / 64] |= 1 << (k % 64);
            }
        }
        if !q.sets[YEAR].contains(&ALL) {
            s.years = Some(years);
        }
        s.rule = if dom_spec { DayRule::DomOnly } else { DayRule::DowOnly };
        if q.sets[DOM].contains(&ALL) {
            s.stars |= DOM_STAR;
        }
        if q.sets[DOW].contains(&ALL) {
            s.stars |= DOW_STAR;
        }
        Ok(s)
    }
}

/// AWS EventBridge `cron(minutes hours day-of-month month day-of-week year)`
/// with exactly the wildcards its field table documents.
mod aws {
    use super::*;

    fn num(t: &str, lo: u32, hi: u32, names: Option<&[&str]>, base: u32) -> Result<u32, ErrorKind> {
        github::value(t, lo, hi, names, base).ok_or(ErrorKind::Range)
    }

    /// `, - * /` with wrap-around ranges (documented `20-2` in hours) and
    /// `N/step` (documented `0/15`).
    fn field(f: &str, lo: u32, hi: u32, names: Option<&[&str]>, base: u32, slash: bool) -> Result<u64, ErrorKind> {
        let mut b = 0u64;
        for e in f.split(',') {
            let (r, step) = match e.split_once('/') {
                Some((r, st)) if slash => {
                    let st: u32 = num(st, 1, hi - lo + 1, None, 0).map_err(|_| ErrorKind::Step)?;
                    (r, Some(st))
                }
                Some(_) => return Err(ErrorKind::Syntax),
                None => (e, None),
            };
            let span = hi - lo + 1;
            let (a, z) = if r == "*" {
                (lo, hi)
            } else if let Some((x, y)) = r.split_once('-') {
                let a = num(x, lo, hi, names, base)?;
                let z = num(y, lo, hi, names, base)?;
                (a, if z < a { z + span } else { z })
            } else {
                let a = num(r, lo, hi, names, base)?;
                (a, if step.is_some() { hi } else { a })
            };
            let mut i = a;
            while i <= z {
                b |= 1 << (if i > hi { i - span } else { i });
                i += step.unwrap_or(1);
            }
        }
        Ok(b)
    }

    pub fn parse(expr: &str) -> Result<Schedule, ParseError> {
        let d = Dialect::Aws;
        let mut e = expr.trim();
        if let Some(inner) = e.strip_prefix("cron(").and_then(|x| x.strip_suffix(')')) {
            e = inner;
        }
        let f: Vec<&str> = e.split([' ', '\t']).filter(|x| !x.is_empty()).collect();
        if f.len() != 6 {
            return Err(err(d, ErrorKind::FieldCount, None, format!("expected 6 fields, found {}", f.len())));
        }
        let mut s = Schedule::empty(d);
        let fe = |field: Field, k: ErrorKind, m: &str| {
            let why = match k {
                ErrorKind::Range => "a value is out of range",
                ErrorKind::Step => "the step must be a positive number that fits the field",
                ErrorKind::Reversed => "the range runs backwards",
                _ => "not understood here",
            };
            err(d, k, Some(field), format!("`{m}`: {why}"))
        };
        s.min = field(f[0], 0, 59, None, 0, true).map_err(|k| fe(Field::Minute, k, f[0]))?;
        s.hour = field(f[1], 0, 23, None, 0, true).map_err(|k| fe(Field::Hour, k, f[1]))? as u32;
        s.mon = field(f[3], 1, 12, Some(&MONTHS), 1, true).map_err(|k| fe(Field::Month, k, f[3]))? as u16;
        // Years: 1970-2199, `, - * /`, no wrap-around.
        if f[5] != "*" {
            let mut years = [0u64; YEARS / 64];
            for e in f[5].split(',') {
                let (r, step) = match e.split_once('/') {
                    Some((r, st)) => (r, num(st, 1, 230, None, 0).map_err(|_| fe(Field::Year, ErrorKind::Step, e))?),
                    None => (e, 1),
                };
                let (a, z) = if r == "*" {
                    (1970, 2199)
                } else if let Some((x, y)) = r.split_once('-') {
                    let a = num(x, 1970, 2199, None, 0).map_err(|k| fe(Field::Year, k, e))?;
                    let z = num(y, 1970, 2199, None, 0).map_err(|k| fe(Field::Year, k, e))?;
                    if z < a {
                        return Err(fe(Field::Year, ErrorKind::Reversed, e));
                    }
                    (a, z)
                } else {
                    let a = num(r, 1970, 2199, None, 0).map_err(|k| fe(Field::Year, k, e))?;
                    (a, if e.contains('/') { 2199 } else { a })
                };
                let mut y = a;
                while y <= z {
                    let k = y as i64 - YEAR0;
                    years[k as usize / 64] |= 1 << (k % 64);
                    y += step;
                }
            }
            s.years = Some(years);
        }
        let (dom, dow) = (f[2], f[4]);
        match (dom == "?", dow == "?") {
            (true, false) => {
                s.rule = DayRule::DowOnly;
                if dow == "*" {
                    s.stars |= DOW_STAR;
                }
                // `, - * L #`; `#` and `dL` stand alone.
                if let Some((a, n)) = dow.split_once('#') {
                    let w = num(a, 1, 7, Some(&DAYS), 1).map_err(|k| fe(Field::DayOfWeek, k, dow))?;
                    let n = num(n, 1, 5, None, 0).map_err(|k| fe(Field::DayOfWeek, k, dow))?;
                    s.dow = 1 << (w - 1);
                    s.dow_nth = n as u8;
                } else if dow == "L" {
                    s.dow = 1 << 6;
                } else if let Some(a) = dow.strip_suffix('L') {
                    let w = num(a, 1, 7, Some(&DAYS), 1).map_err(|k| fe(Field::DayOfWeek, k, dow))?;
                    s.dow = 1 << (w - 1);
                    s.dow_last = true;
                } else {
                    let b = field(dow, 1, 7, Some(&DAYS), 1, false).map_err(|k| fe(Field::DayOfWeek, k, dow))?;
                    s.dow = (b >> 1) as u8;
                }
            }
            (false, true) => {
                s.rule = DayRule::DomOnly;
                if dom == "*" {
                    s.stars |= DOM_STAR;
                }
                // `, - * / L W`: `L` = last day, `dW` = nearest weekday.
                for e in dom.split(',') {
                    if e == "L" {
                        s.dom_last |= 1;
                    } else if let Some(a) = e.strip_suffix('W') {
                        let v = num(a, 1, 31, None, 0).map_err(|k| fe(Field::DayOfMonth, k, e))?;
                        s.dom_near |= 1 << v;
                    } else {
                        s.dom |= field(e, 1, 31, None, 0, true).map_err(|k| fe(Field::DayOfMonth, k, e))? as u32;
                    }
                }
            }
            _ => {
                return Err(err(d, ErrorKind::DayFields, None, "exactly one of day-of-month and day-of-week must be '?'"));
            }
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(d: Dialect, e: &str) -> Schedule {
        parse(d, e).unwrap_or_else(|x| panic!("{e}: {x}"))
    }

    #[test]
    fn cronie_rules() {
        let c = Dialect::Cronie;
        let s = ok(c, "*/15 9-17 * * 1-5");
        assert_eq!(s.min, bits(0, 45, 15));
        assert_eq!(s.rule, DayRule::And);
        assert_eq!(ok(c, "0 0 1 * 1").rule, DayRule::Or);
        assert_eq!(ok(c, "0 0 */2 * 1").rule, DayRule::And);
        assert_eq!(ok(c, "0 0 * * 7").dow, 1);
        assert_eq!(ok(c, "0 0 * * 5-0").dow, 0b110_0001);
        assert_eq!(ok(c, "0 0 * * fri-sun").dow, 0b110_0001);
        assert_eq!(ok(c, "0 0 * * MON").dow, 0b10);
        for bad in [
            "5/15 * * * *",
            "* * * *",
            "60 * * * *",
            "0 0 0 * *",
            "1-234/5678 * * * *",
            "*/0 * * * *",
            "0 0 * * 8",
            "0 22-2 * * *",
            "0 0 * * * *",
            "1,,2 * * * *",
            "~ * * * *",
            "@reboot",
            "@Daily",
        ] {
            assert!(parse(c, bad).is_err(), "{bad}");
        }
        assert_eq!(ok(c, "@weekly").dow, 1);
    }

    #[test]
    fn robfig_rules() {
        let k = Dialect::K8s;
        assert!(parse(k, "0 0 * * 7").is_err());
        assert_eq!(ok(k, "5/15 * * * *").min, bits(5, 59, 15));
        assert_eq!(ok(k, "0 0 */2 * 1").rule, DayRule::Or);
        assert_eq!(ok(k, "0 0 */1 * 1").rule, DayRule::And);
        assert_eq!(ok(k, "1,,2 * * * *").min, 0b110);
        assert_eq!(ok(k, "CRON_TZ=Asia/Seoul 0 9 * * *").tz(), Some("Asia/Seoul"));
        assert_eq!(parse(k, "CRON_TZ=UTC").unwrap_err().kind, ErrorKind::Erratic);
        assert_eq!(ok(k, "? ? ? ? ?").rule, DayRule::And);
    }

    #[test]
    fn quartz_rules() {
        let q = Dialect::Quartz;
        let s = ok(q, "0 0 12 ? * MON-FRI");
        assert_eq!(s.dow, 0b11_1110);
        assert_eq!(s.rule, DayRule::DowOnly);
        assert_eq!(ok(q, "0 0 12 ? * 2-6").dow, 0b11_1110);
        assert_eq!(ok(q, "0 0 22-2 * * ?").hour, 0b1100_0000_0000_0000_0000_0111);
        assert_eq!(ok(q, "0 15 10 L-3 * ?").dom_last, 1 << 3);
        assert!(ok(q, "0 15 10 ? * 6L").dow_last);
        assert_eq!(ok(q, "0 15 10 ? * 6#3").dow_nth, 3);
        assert_eq!(ok(q, "0 0 0 ? * L").dow, 1 << 6);
        assert_eq!(ok(q, "0 */0 * * * ?").min, bits(0, 59, 1));
        assert_eq!(ok(q, "0 5X * * * ?").min, 1 << 5);
        assert!(parse(q, "0 0 12 * * MON").is_err());
        assert!(parse(q, "0 12 * * *").is_err());
        assert_eq!(parse(q, "0 0 0 ? * 9#2").unwrap_err().kind, ErrorKind::Erratic);
    }

    #[test]
    fn github_and_aws() {
        let g = Dialect::Github;
        assert_eq!(ok(g, "20/15 * * * *").min, (1 << 20) | (1 << 35) | (1 << 50));
        assert!(parse(g, "0 0 * * 7").is_err());
        assert!(parse(g, "@daily").is_err());
        let a = Dialect::Aws;
        assert_eq!(ok(a, "cron(0/30 20-2 ? * MON-FRI *)").hour, (1 << 20) | (1 << 21) | (1 << 22) | (1 << 23) | 0b111);
        assert_eq!(ok(a, "15 10 ? * 6L 2019-2022").dow, 1 << 5);
        assert!(parse(a, "0 10 * * * *").is_err());
        assert!(parse(a, "0 10 ? * 3#1,6#3 *").is_err());
    }
}
