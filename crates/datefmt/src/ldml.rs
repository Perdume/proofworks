//! LDML-family pattern dialects: java.time, SimpleDateFormat, ICU, date-fns.
//!
//! Each dialect has its own tokenizer (quoting, reserved characters, which
//! letters are fields) and its own table from (letter, count) to [`Spec`].
//! The rules follow the libraries' source (java.time
//! `DateTimeFormatterBuilder.parsePattern` / `parseField`,
//! `SimpleDateFormat.compile` / `subFormat`, ICU4J
//! `SimpleDateFormat.getPatternItems` / `subFormat`, date-fns
//! `format` / `formatters`) and are pinned by the recorded corpus.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::civil::Moment;
use crate::spec::{
    Case, Names, NumField, OffsetStyle, Pad, PeriodRule, Sign, Spec, TextField, Weeks, Width, ZoneNames, ZoneStyle,
};
use crate::{Dialect, Locale, PatternError, RenderError, Token, TokenKind};

/// One lexical item of a pattern with its byte span in the original.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub start: usize,
    pub end: usize,
    pub kind: ItemKind,
    /// date-fns: the `P`/`p` run this item was expanded from.
    pub expanded: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum ItemKind {
    Lit(String),
    Field { letter: char, count: usize, ordinal: bool },
    /// java.time `p` run.
    Pad(usize),
    /// java.time `[` or `]`.
    Opt,
}

fn err(d: Dialect, at: usize, msg: impl Into<String>) -> PatternError {
    PatternError { dialect: d, at, message: msg.into() }
}

fn push_lit(items: &mut Vec<Item>, start: usize, end: usize, s: &str) {
    items.push(Item { start, end, kind: ItemKind::Lit(String::from(s)), expanded: false });
}

// ---------------------------------------------------------------- java.time

fn lex_java(p: &str) -> Result<Vec<Item>, PatternError> {
    let d = Dialect::Java;
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < cs.len() {
        let (at, c) = cs[i];
        if c.is_ascii_alphabetic() {
            let mut j = i;
            while j < cs.len() && cs[j].1 == c {
                j += 1;
            }
            let mut letter = c;
            let mut count = j - i;
            let mut start = at;
            if c == 'p' {
                let mut pad = 0;
                if j < cs.len() && cs[j].1.is_ascii_alphabetic() {
                    pad = count;
                    items.push(Item { start: at, end: end_of(j), kind: ItemKind::Pad(pad), expanded: false });
                    letter = cs[j].1;
                    start = cs[j].0;
                    let k0 = j;
                    while j < cs.len() && cs[j].1 == letter {
                        j += 1;
                    }
                    count = j - k0;
                }
                if pad == 0 {
                    return Err(err(d, at, "pad letter 'p' must be followed by a pattern letter"));
                }
            }
            items.push(Item { start, end: end_of(j), kind: ItemKind::Field { letter, count, ordinal: false }, expanded: false });
            i = j;
        } else if c == '\'' {
            let mut j = i + 1;
            while j < cs.len() {
                if cs[j].1 == '\'' {
                    if j + 1 < cs.len() && cs[j + 1].1 == '\'' {
                        j += 1;
                    } else {
                        break;
                    }
                }
                j += 1;
            }
            if j >= cs.len() {
                return Err(err(d, at, "pattern ends with an incomplete string literal"));
            }
            let inner = &p[end_of(i + 1)..cs[j].0];
            let text = if inner.is_empty() { String::from("'") } else { inner.replace("''", "'") };
            items.push(Item { start: at, end: end_of(j + 1), kind: ItemKind::Lit(text), expanded: false });
            i = j + 1;
        } else if c == '[' {
            depth += 1;
            items.push(Item { start: at, end: end_of(i + 1), kind: ItemKind::Opt, expanded: false });
            i += 1;
        } else if c == ']' {
            if depth == 0 {
                return Err(err(d, at, "']' without a previous '['"));
            }
            depth -= 1;
            items.push(Item { start: at, end: end_of(i + 1), kind: ItemKind::Opt, expanded: false });
            i += 1;
        } else if c == '{' || c == '}' || c == '#' {
            return Err(err(d, at, format!("reserved character '{c}'")));
        } else {
            push_lit(&mut items, at, end_of(i + 1), &p[at..end_of(i + 1)]);
            i += 1;
        }
    }
    Ok(items)
}

fn year_java(field: NumField, count: usize) -> Spec {
    match count {
        2 => Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal },
        1 | 3 => Spec::num(field, count),
        _ => Spec::Num { field, min: count as u8, pad: Some(Pad::Zero), two_digits: false, sign: Sign::ExceedsPad },
    }
}

fn text(field: TextField, width: Width, standalone: bool, names: Names) -> Spec {
    Spec::Text { field, width, standalone, case: Case::AsIs, names }
}

fn iso(z_for_zero: bool, colon: bool, minutes: u8, seconds: u8) -> Spec {
    Spec::Offset(OffsetStyle::Iso { z_for_zero, colon, minutes, seconds })
}

fn gmt(long: bool, gmt_for_zero: bool) -> Spec {
    Spec::Offset(OffsetStyle::Gmt { long, gmt_for_zero })
}

/// Text width for the common 3 = abbreviated, 4 = wide, 5 = narrow scheme.
fn w345(count: usize) -> Width {
    match count {
        4 => Width::Wide,
        5 => Width::Narrow,
        _ => Width::Abbreviated,
    }
}

fn spec_java(letter: char, count: usize) -> Result<Spec, String> {
    let too_many = || Err(format!("too many pattern letters: {letter}"));
    let cldr = Names::Cldr;
    Ok(match letter {
        'G' => match count {
            1..=3 => text(TextField::Era, Width::Abbreviated, false, cldr),
            4 | 5 => text(TextField::Era, w345(count), false, cldr),
            _ => return too_many(),
        },
        'y' | 'u' | 'Y' if count > 19 => return Err(String::from("the minimum width must be from 1 to 19")),
        'y' => year_java(NumField::YearOfEra, count),
        'u' => year_java(NumField::Year, count),
        'Y' => match count {
            2 => year_java(NumField::WeekYear(Weeks::Locale), 2),
            1..=3 => Spec::num(NumField::WeekYear(Weeks::Locale), count),
            _ => Spec::Num {
                field: NumField::WeekYear(Weeks::Locale),
                min: count as u8,
                pad: Some(Pad::Zero),
                two_digits: false,
                sign: Sign::ExceedsPad,
            },
        },
        'Q' | 'q' | 'M' | 'L' => {
            let field = if matches!(letter, 'Q' | 'q') { TextField::Quarter } else { TextField::Month };
            let nf = if field == TextField::Quarter { NumField::Quarter } else { NumField::Month };
            match count {
                1 | 2 => Spec::num(nf, count),
                3..=5 => text(field, w345(count), matches!(letter, 'q' | 'L'), cldr),
                _ => return too_many(),
            }
        }
        'E' => match count {
            1..=3 => text(TextField::Weekday, Width::Abbreviated, false, cldr),
            4 | 5 => text(TextField::Weekday, w345(count), false, cldr),
            _ => return too_many(),
        },
        'e' => match count {
            1 | 2 => Spec::num(NumField::LocalWeekday, count),
            3..=5 => text(TextField::Weekday, w345(count), false, cldr),
            _ => return too_many(),
        },
        'c' => match count {
            1 => Spec::num(NumField::LocalWeekday, 1),
            2 => return Err(String::from("invalid pattern \"cc\"")),
            3..=5 => text(TextField::Weekday, w345(count), true, cldr),
            _ => return too_many(),
        },
        'a' => match count {
            1 => text(TextField::AmPm, Width::Abbreviated, false, cldr),
            _ => return too_many(),
        },
        'B' => match count {
            1 | 4 | 5 => text(TextField::DayPeriod(PeriodRule::Java), if count == 1 { Width::Abbreviated } else { w345(count) }, false, cldr),
            _ => return Err(String::from("wrong number of pattern letters: B")),
        },
        'd' | 'h' | 'H' | 'k' | 'K' | 'm' | 's' => match count {
            1 | 2 => Spec::num(simple_num(letter), count),
            _ => return too_many(),
        },
        'D' => match count {
            1..=3 => Spec::num(NumField::DayOfYear, count),
            _ => return too_many(),
        },
        'F' => match count {
            1 => Spec::num(NumField::DayOfWeekInMonth, 1),
            _ => return too_many(),
        },
        'W' => match count {
            1 => Spec::num(NumField::WeekOfMonth, 1),
            _ => return too_many(),
        },
        'w' => match count {
            1 | 2 => Spec::num(NumField::WeekOfYear(Weeks::Locale), count),
            _ => return too_many(),
        },
        'S' => match count {
            1..=9 => Spec::Fraction { digits: count as u8, precision: 9 },
            _ => return Err(String::from("fraction width must be from 1 to 9")),
        },
        'n' | 'N' | 'A' | 'g' if count > 19 => return Err(String::from("the minimum width must be from 1 to 19")),
        'n' => Spec::num(NumField::NanoOfSecond, count),
        'N' => Spec::num(NumField::NanoOfDay, count),
        'A' => Spec::num(NumField::MilliOfDay, count),
        'g' => Spec::num(NumField::ModifiedJulianDay, count),
        'z' => match count {
            1..=3 => Spec::Zone(ZoneStyle::SpecificShort, ZoneNames::Java),
            4 => Spec::Zone(ZoneStyle::SpecificLong, ZoneNames::Java),
            _ => return too_many(),
        },
        'v' => match count {
            1 => Spec::Zone(ZoneStyle::GenericShort, ZoneNames::Java),
            4 => Spec::Zone(ZoneStyle::GenericLong, ZoneNames::Java),
            _ => return Err(String::from("wrong number of pattern letters: v")),
        },
        'V' => match count {
            2 => Spec::Zone(ZoneStyle::Id, ZoneNames::Java),
            _ => return Err(String::from("pattern letter count must be 2: V")),
        },
        'Z' => match count {
            1..=3 => iso(false, false, 1, 0),
            4 => gmt(true, true),
            5 => iso(true, true, 1, 1),
            _ => return too_many(),
        },
        'O' => match count {
            1 => gmt(false, true),
            4 => gmt(true, true),
            _ => return Err(String::from("pattern letter count must be 1 or 4: O")),
        },
        'X' | 'x' => {
            let z = letter == 'X';
            match count {
                1 => iso(z, false, 0, 0),
                2 => iso(z, false, 1, 0),
                3 => iso(z, true, 1, 0),
                4 => iso(z, false, 1, 1),
                5 => iso(z, true, 1, 1),
                _ => return too_many(),
            }
        }
        _ => return Err(format!("unknown pattern letter: {letter}")),
    })
}

fn simple_num(letter: char) -> NumField {
    match letter {
        'd' => NumField::DayOfMonth,
        'h' => NumField::Hour12,
        'H' => NumField::Hour23,
        'k' => NumField::Hour24,
        'K' => NumField::Hour11,
        'm' => NumField::Minute,
        's' => NumField::Second,
        'D' => NumField::DayOfYear,
        'F' => NumField::DayOfWeekInMonth,
        'w' => NumField::WeekOfYear(Weeks::Locale),
        'W' => NumField::WeekOfMonth,
        'A' => NumField::MilliOfDay,
        _ => unreachable!(),
    }
}

// ------------------------------------------------------- SimpleDateFormat

const SDF_LETTERS: &str = "GyMdkHmsSEDFwWahKzZYuXL";

fn lex_sdf(p: &str) -> Result<Vec<Item>, PatternError> {
    let d = Dialect::JavaSdf;
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut items: Vec<Item> = Vec::new();
    let mut field: Option<(char, usize, usize)> = None; // letter, start index, count
    let mut in_quote = false;
    let mut quote_start = 0;
    let flush = |items: &mut Vec<Item>, field: &mut Option<(char, usize, usize)>| -> Result<(), PatternError> {
        if let Some((c, s, n)) = field.take() {
            if c == 'X' && n >= 4 {
                return Err(err(d, cs[s].0, format!("invalid ISO 8601 format: length={n}")));
            }
            items.push(Item { start: cs[s].0, end: end_of(s + n), kind: ItemKind::Field { letter: c, count: n, ordinal: false }, expanded: false });
        }
        Ok(())
    };
    let mut i = 0;
    while i < cs.len() {
        let (at, c) = cs[i];
        if c == '\'' {
            if i + 1 < cs.len() && cs[i + 1].1 == '\'' {
                flush(&mut items, &mut field)?;
                push_lit(&mut items, at, end_of(i + 2), "'");
                i += 2;
                continue;
            }
            flush(&mut items, &mut field)?;
            in_quote = !in_quote;
            if in_quote {
                quote_start = at;
            }
            push_lit(&mut items, at, end_of(i + 1), "");
            i += 1;
            continue;
        }
        if in_quote || !c.is_ascii_alphabetic() {
            flush(&mut items, &mut field)?;
            push_lit(&mut items, at, end_of(i + 1), &p[at..end_of(i + 1)]);
            i += 1;
            continue;
        }
        if !SDF_LETTERS.contains(c) {
            return Err(err(d, at, format!("illegal pattern character '{c}'")));
        }
        match field {
            Some((l, _, ref mut n)) if l == c => *n += 1,
            _ => {
                flush(&mut items, &mut field)?;
                field = Some((c, i, 1));
            }
        }
        i += 1;
    }
    if in_quote {
        return Err(err(d, quote_start, "unterminated quote"));
    }
    flush(&mut items, &mut field)?;
    Ok(items)
}

fn spec_sdf(letter: char, count: usize) -> Result<Spec, String> {
    let cldr = Names::Cldr;
    let two = |field| Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal };
    Ok(match letter {
        'G' => text(TextField::Era, Width::Abbreviated, false, cldr),
        'y' if count == 2 => two(NumField::YearOfEra),
        'y' => Spec::num(NumField::YearOfEra, count),
        'Y' if count == 2 => two(NumField::WeekYear(Weeks::Locale)),
        'Y' => Spec::num(NumField::WeekYear(Weeks::Locale), count),
        'M' | 'L' => match count {
            1 | 2 => Spec::num(NumField::Month, count),
            3 => text(TextField::Month, Width::Abbreviated, letter == 'L', cldr),
            _ => text(TextField::Month, Width::Wide, letter == 'L', cldr),
        },
        'E' => text(TextField::Weekday, if count >= 4 { Width::Wide } else { Width::Abbreviated }, false, cldr),
        'a' => text(TextField::AmPm, Width::Abbreviated, false, cldr),
        'S' => Spec::num(NumField::MilliOfSecond, count),
        'u' => Spec::num(NumField::IsoWeekday, count),
        'z' => Spec::Zone(if count >= 4 { ZoneStyle::SpecificLong } else { ZoneStyle::SpecificShort }, ZoneNames::Sdf),
        'Z' => iso(false, false, 1, 0),
        'X' => match count {
            1 => iso(true, false, 2, 0),
            2 => iso(true, false, 1, 0),
            _ => iso(true, true, 1, 0),
        },
        'd' | 'k' | 'H' | 'm' | 's' | 'D' | 'F' | 'w' | 'W' | 'K' | 'h' => Spec::num(simple_num(letter), count),
        _ => return Err(format!("illegal pattern character '{letter}'")),
    })
}

// --------------------------------------------------------------------- ICU

fn lex_icu(p: &str) -> Vec<Item> {
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut items = Vec::new();
    let mut prev_quote = false;
    let mut in_quote = false;
    let mut field: Option<(char, usize, usize)> = None;
    let flush = |items: &mut Vec<Item>, field: &mut Option<(char, usize, usize)>| {
        if let Some((c, s, n)) = field.take() {
            items.push(Item { start: cs[s].0, end: end_of(s + n), kind: ItemKind::Field { letter: c, count: n, ordinal: false }, expanded: false });
        }
    };
    for (i, &(at, c)) in cs.iter().enumerate() {
        if c == '\'' {
            flush(&mut items, &mut field);
            if prev_quote {
                push_lit(&mut items, at, end_of(i + 1), "'");
                prev_quote = false;
            } else {
                prev_quote = true;
                push_lit(&mut items, at, end_of(i + 1), "");
            }
            in_quote = !in_quote;
            continue;
        }
        prev_quote = false;
        if !in_quote && c.is_ascii_alphabetic() {
            match field {
                Some((l, _, ref mut n)) if l == c => *n += 1,
                _ => {
                    flush(&mut items, &mut field);
                    field = Some((c, i, 1));
                }
            }
        } else {
            flush(&mut items, &mut field);
            push_lit(&mut items, at, end_of(i + 1), &p[at..end_of(i + 1)]);
        }
    }
    flush(&mut items, &mut field);
    items
}

/// ICU's `fHasMinute` / `fHasSecond`: an `m` / `s` outside quotes, where
/// every `'` toggles quoting.
fn icu_has_minute_second(p: &str) -> (bool, bool) {
    let (mut q, mut m, mut s) = (false, false, false);
    for c in p.chars() {
        if c == '\'' {
            q = !q;
        }
        if !q {
            m |= c == 'm';
            s |= c == 's';
        }
    }
    (m, s)
}

/// What ICU prints where `subFormat` leaves its result unset.
pub(crate) const ICU_NULL: &str = "null";

fn spec_icu(letter: char, count: usize, minute: bool, second: bool) -> Result<Spec, String> {
    let cldr = Names::Cldr;
    let two = |field| Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal };
    let null = || Spec::Literal(String::from(ICU_NULL));
    let period_width = |count: usize| match count {
        1..=3 => Width::Abbreviated,
        5 => Width::Narrow,
        _ => Width::Wide,
    };
    Ok(match letter {
        'G' => match count {
            4 => text(TextField::Era, Width::Wide, false, cldr),
            5 => text(TextField::Era, Width::Narrow, false, cldr),
            _ => text(TextField::Era, Width::Abbreviated, false, cldr),
        },
        'y' | 'U' if count == 2 => two(NumField::YearOfEra),
        'y' | 'U' => Spec::num(NumField::YearOfEra, count),
        'Y' if count == 2 => two(NumField::WeekYear(Weeks::Locale)),
        'Y' => Spec::num(NumField::WeekYear(Weeks::Locale), count),
        'u' | 'r' => Spec::num(NumField::Year, count),
        'M' | 'L' => match count {
            3..=5 => text(TextField::Month, w345(count), letter == 'L', cldr),
            _ => Spec::num(NumField::Month, count),
        },
        'Q' | 'q' => match count {
            3 | 4 => text(TextField::Quarter, w345(count), letter == 'q', cldr),
            5.. => text(TextField::Quarter, Width::Narrow, letter == 'q', cldr),
            _ => Spec::num(NumField::Quarter, count),
        },
        'E' | 'e' | 'c' => {
            if letter == 'e' && count < 3 {
                Spec::num(NumField::LocalWeekday, count)
            } else if letter == 'c' && count < 3 {
                Spec::num(NumField::LocalWeekday, 1)
            } else {
                let w = match count {
                    4 => Width::Wide,
                    5 => Width::Narrow,
                    6 => Width::Short,
                    _ => Width::Abbreviated,
                };
                text(TextField::Weekday, w, letter == 'c', cldr)
            }
        }
        'a' => text(TextField::AmPm, if count == 5 { Width::Narrow } else { Width::Abbreviated }, false, cldr),
        'b' => text(TextField::DayPeriod(PeriodRule::IcuNoon { minute, second }), period_width(count), false, cldr),
        'B' => text(TextField::DayPeriod(PeriodRule::Icu { minute, second }), period_width(count), false, cldr),
        'S' => Spec::Fraction { digits: count.min(255) as u8, precision: 3 },
        'g' => Spec::num(NumField::JulianDay, count),
        'd' | 'k' | 'H' | 'm' | 's' | 'D' | 'F' | 'w' | 'W' | 'K' | 'h' | 'A' => Spec::num(simple_num(letter), count),
        'z' => Spec::Zone(if count >= 4 { ZoneStyle::SpecificLong } else { ZoneStyle::SpecificShort }, ZoneNames::Icu),
        'Z' => match count {
            1..=3 => iso(false, false, 1, 1),
            5 => iso(true, true, 1, 1),
            _ => gmt(true, false),
        },
        'v' => match count {
            1 => Spec::Zone(ZoneStyle::GenericShort, ZoneNames::Icu),
            4 => Spec::Zone(ZoneStyle::GenericLong, ZoneNames::Icu),
            _ => null(),
        },
        'V' => match count {
            1 => Spec::Zone(ZoneStyle::ShortId, ZoneNames::Icu),
            2 => Spec::Zone(ZoneStyle::Id, ZoneNames::Icu),
            3 => Spec::Zone(ZoneStyle::City, ZoneNames::Icu),
            4 => Spec::Zone(ZoneStyle::GenericLocation, ZoneNames::Icu),
            _ => null(),
        },
        'O' => match count {
            1 => gmt(false, false),
            4 => gmt(true, false),
            _ => null(),
        },
        'X' | 'x' => {
            let z = letter == 'X';
            match count {
                1 => iso(z, false, 0, 0),
                2 => iso(z, false, 1, 0),
                3 => iso(z, true, 1, 0),
                4 => iso(z, false, 1, 1),
                5 => iso(z, true, 1, 1),
                _ => null(),
            }
        }
        'l' => Spec::Literal(String::new()),
        _ => return Err(format!("illegal pattern character '{letter}'")),
    })
}

// ---------------------------------------------------------------- date-fns

const DATEFNS_FORMATTERS: &str = "GyYRuQqMLwIdDEecSiabBhHKkmsXxOztT";
const DATEFNS_ORDINAL: &str = "yYQqMLwIdDecihHKkms";

fn datefns_long(c: char, n: usize, locale: Locale) -> &'static str {
    let gb = locale == Locale::EnGb;
    let w = n.min(4);
    match (c, w, gb) {
        ('P', 1, false) => "MM/dd/yyyy",
        ('P', 2, false) => "MMM d, y",
        ('P', 3, false) => "MMMM do, y",
        ('P', _, false) => "EEEE, MMMM do, y",
        ('P', 1, true) => "dd/MM/yyyy",
        ('P', 2, true) => "d MMM yyyy",
        ('P', 3, true) => "d MMMM yyyy",
        ('P', _, true) => "EEEE, d MMMM yyyy",
        ('p', 1, false) => "h:mm a",
        ('p', 2, false) => "h:mm:ss a",
        ('p', 3, false) => "h:mm:ss a z",
        (_, _, false) => "h:mm:ss a zzzz",
        ('p', 1, true) => "HH:mm",
        ('p', 2, true) => "HH:mm:ss",
        ('p', 3, true) => "HH:mm:ss z",
        _ => "HH:mm:ss zzzz",
    }
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Length in chars of a quoted string at `cs[i] == '\''` under
/// `'(''|[^'])+('|$)`, or None when it does not match.
fn datefns_quoted(cs: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut n = 0;
    while j < cs.len() {
        if cs[j] == '\'' {
            if j + 1 < cs.len() && cs[j + 1] == '\'' {
                j += 2;
                n += 1;
                continue;
            }
            break;
        }
        j += 1;
        n += 1;
    }
    if n == 0 {
        return None;
    }
    if j < cs.len() {
        j += 1; // closing quote
    }
    Some(j - i)
}

fn lex_datefns(p: &str, locale: Locale) -> Result<Vec<Item>, PatternError> {
    let d = Dialect::DateFns;
    // Phase 1: expand P/p runs; record for every char of the expanded text
    // the span of the original it came from and whether it is expanded.
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let only: Vec<char> = cs.iter().map(|x| x.1).collect();
    let mut text: Vec<char> = Vec::new();
    let mut src: Vec<(usize, usize, bool)> = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i].1;
        if c == 'P' || c == 'p' {
            let mut j = i;
            while j < cs.len() && cs[j].1 == c {
                j += 1;
            }
            let np = j - i;
            let expansion: String = if c == 'P' {
                let mut k = j;
                while k < cs.len() && cs[k].1 == 'p' {
                    k += 1;
                }
                let nt = k - j;
                let date = datefns_long('P', np, locale);
                let s = if nt == 0 {
                    String::from(date)
                } else {
                    let time = datefns_long('p', nt, locale);
                    let sep = if np >= 3 { " 'at' " } else { ", " };
                    format!("{date}{sep}{time}")
                };
                j = k;
                s
            } else {
                String::from(datefns_long('p', np, locale))
            };
            let span = (cs[i].0, end_of(j), true);
            for ch in expansion.chars() {
                text.push(ch);
                src.push(span);
            }
            i = j;
        } else if c == '\'' {
            let n = if i + 1 < cs.len() && cs[i + 1].1 == '\'' { 2 } else { datefns_quoted(&only, i).unwrap_or(1) };
            for k in i..i + n {
                text.push(cs[k].1);
                src.push((cs[k].0, end_of(k + 1), false));
            }
            i += n;
        } else {
            if !is_line_terminator(c) {
                text.push(c);
                src.push((cs[i].0, end_of(i + 1), false));
            }
            i += 1;
        }
    }
    // Phase 2: formattingTokensRegExp over the expanded text.
    let mut items = Vec::new();
    let span = |a: usize, b: usize| -> (usize, usize, bool) {
        let s = src[a..b].iter().map(|x| x.0).min().unwrap();
        let e = src[a..b].iter().map(|x| x.1).max().unwrap();
        (s, e, src[a..b].iter().all(|x| x.2))
    };
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let n;
        let kind;
        if DATEFNS_ORDINAL.contains(c) && i + 1 < text.len() && text[i + 1] == 'o' {
            n = 2;
            kind = ItemKind::Field { letter: c, count: 1, ordinal: true };
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let mut j = i;
            while j < text.len() && text[j] == c {
                j += 1;
            }
            n = j - i;
            if DATEFNS_FORMATTERS.contains(c) {
                kind = ItemKind::Field { letter: c, count: n, ordinal: false };
            } else if c.is_ascii_alphabetic() {
                return Err(err(d, span(i, j).0, format!("format string contains an unescaped latin alphabet character `{c}`")));
            } else {
                kind = ItemKind::Lit(text[i..j].iter().collect());
            }
        } else if c == '\'' && i + 1 < text.len() && text[i + 1] == '\'' {
            n = 2;
            kind = ItemKind::Lit(String::from("'"));
        } else if c == '\'' {
            match datefns_quoted(&text, i) {
                Some(len) => {
                    n = len;
                    let mut inner: String = text[i + 1..i + len].iter().collect();
                    if inner.ends_with('\'') && i + len <= text.len() && text[i + len - 1] == '\'' && len >= 2 {
                        inner.pop();
                    }
                    kind = ItemKind::Lit(inner.replace("''", "'"));
                }
                None => {
                    // A lone quote: cleanEscapedString("'") is "".
                    n = 1;
                    kind = ItemKind::Lit(String::new());
                }
            }
        } else if is_line_terminator(c) {
            i += 1;
            continue;
        } else {
            n = 1;
            kind = ItemKind::Lit(c.to_string());
        }
        let (s, e, expanded) = span(i, i + n);
        items.push(Item { start: s, end: e, kind, expanded });
        i += n;
    }
    Ok(items)
}

fn spec_datefns(letter: char, count: usize, ordinal: bool) -> Result<Spec, String> {
    let names = Names::DateFns;
    if ordinal {
        let f = match letter {
            'y' => NumField::YearOfEra,
            'Y' => NumField::WeekYear(Weeks::Locale),
            'Q' | 'q' => NumField::Quarter,
            'M' | 'L' => NumField::Month,
            'w' => NumField::WeekOfYear(Weeks::Locale),
            'I' => NumField::WeekOfYear(Weeks::Iso),
            'd' => NumField::DayOfMonth,
            'D' => NumField::DayOfYear,
            'e' | 'c' => NumField::LocalWeekday,
            'i' => NumField::IsoWeekday,
            'h' => NumField::Hour12,
            'H' => NumField::Hour23,
            'K' => NumField::Hour11,
            'k' => NumField::Hour24,
            'm' => NumField::Minute,
            _ => NumField::Second,
        };
        return Ok(Spec::Ordinal(f));
    }
    let two = |field| Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal };
    let wide_default = |count: usize| match count {
        1..=3 => Width::Abbreviated,
        5 => Width::Narrow,
        6 => Width::Short,
        _ => Width::Wide,
    };
    let protected = |what: &str, tok: String| {
        Err(format!(
            "use `{}` instead of `{tok}` ({what}); date-fns throws unless useAdditional{}Tokens is set",
            if tok.starts_with('Y') { tok.to_ascii_lowercase() } else { tok.replace('D', "d") },
            if tok.starts_with('Y') { "WeekYear" } else { "DayOfYear" }
        ))
    };
    Ok(match letter {
        'G' => match count {
            1..=3 => text(TextField::Era, Width::Abbreviated, false, names),
            5 => text(TextField::Era, Width::Narrow, false, names),
            _ => text(TextField::Era, Width::Wide, false, names),
        },
        'y' if count == 2 => two(NumField::YearOfEra),
        'y' => Spec::num(NumField::YearOfEra, count),
        'Y' if count == 2 || count == 4 => return protected("week-numbering year", "Y".repeat(count)),
        'Y' => Spec::num(NumField::WeekYear(Weeks::Locale), count),
        'R' => Spec::num(NumField::WeekYear(Weeks::Iso), count),
        'u' => Spec::num(NumField::Year, count),
        'Q' | 'q' | 'M' | 'L' => {
            let (tf, nf) = if matches!(letter, 'Q' | 'q') { (TextField::Quarter, NumField::Quarter) } else { (TextField::Month, NumField::Month) };
            match count {
                1 | 2 => Spec::num(nf, count),
                3 => text(tf, Width::Abbreviated, matches!(letter, 'q' | 'L'), names),
                5 => text(tf, Width::Narrow, matches!(letter, 'q' | 'L'), names),
                _ => text(tf, Width::Wide, matches!(letter, 'q' | 'L'), names),
            }
        }
        'w' => Spec::num(NumField::WeekOfYear(Weeks::Locale), count),
        'I' => Spec::num(NumField::WeekOfYear(Weeks::Iso), count),
        'd' => Spec::num(NumField::DayOfMonth, count),
        'D' if count <= 2 => return protected("day of year", "D".repeat(count)),
        'D' => Spec::num(NumField::DayOfYear, count),
        'E' => text(TextField::Weekday, wide_default(count), false, names),
        'e' | 'c' | 'i' => match count {
            1 | 2 => Spec::num(if letter == 'i' { NumField::IsoWeekday } else { NumField::LocalWeekday }, count),
            _ => text(TextField::Weekday, wide_default(count), letter == 'c', names),
        },
        'a' | 'b' => {
            let field = if letter == 'a' { TextField::AmPm } else { TextField::DayPeriod(PeriodRule::DateFnsNoon) };
            match count {
                1 | 2 => text(field, Width::Abbreviated, false, names),
                3 => Spec::Text { field, width: Width::Abbreviated, standalone: false, case: Case::Lower, names },
                5 => text(field, Width::Narrow, false, names),
                _ => text(field, Width::Wide, false, names),
            }
        }
        'B' => match count {
            1..=3 => text(TextField::DayPeriod(PeriodRule::DateFns), Width::Abbreviated, false, names),
            5 => text(TextField::DayPeriod(PeriodRule::DateFns), Width::Narrow, false, names),
            _ => text(TextField::DayPeriod(PeriodRule::DateFns), Width::Wide, false, names),
        },
        'h' | 'H' | 'K' | 'k' | 'm' | 's' => Spec::num(simple_num(letter), count),
        'S' => Spec::Fraction { digits: count.min(255) as u8, precision: 3 },
        'X' | 'x' => {
            let z = letter == 'X';
            match count {
                1 => iso(z, false, 0, 0),
                2 | 4 => iso(z, false, 1, 0),
                _ => iso(z, true, 1, 0),
            }
        }
        'O' | 'z' => gmt(count >= 4, false),
        't' => Spec::num(NumField::EpochSecondsTrunc, count),
        'T' => Spec::num(NumField::EpochMillis, count),
        _ => return Err(format!("unknown token {letter}")),
    })
}

// ------------------------------------------------------------------ shared

/// A lexed pattern with every field resolved to its [`Spec`].
pub(crate) struct Compiled {
    pub items: Vec<(Item, Option<Spec>)>,
}

pub(crate) fn compile(d: Dialect, p: &str, locale: Locale) -> Result<Compiled, PatternError> {
    let items = match d {
        Dialect::Java => lex_java(p)?,
        Dialect::JavaSdf => lex_sdf(p)?,
        Dialect::Icu => lex_icu(p),
        Dialect::DateFns => lex_datefns(p, locale)?,
        _ => unreachable!("not an LDML dialect"),
    };
    let (minute, second) = icu_has_minute_second(p);
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let spec = match it.kind {
            ItemKind::Field { letter, count, ordinal } => {
                let r = match d {
                    Dialect::Java => spec_java(letter, count),
                    Dialect::JavaSdf => spec_sdf(letter, count),
                    Dialect::Icu => spec_icu(letter, count, minute, second),
                    _ => spec_datefns(letter, count, ordinal),
                };
                Some(r.map_err(|m| err(d, it.start, m))?)
            }
            _ => None,
        };
        out.push((it, spec));
    }
    Ok(Compiled { items: out })
}

pub(crate) fn render(d: Dialect, p: &str, m: &Moment, locale: Locale) -> Result<String, RenderError> {
    let c = compile(d, p, locale)?;
    let mut out = String::new();
    let mut pad: Option<usize> = None;
    for (it, spec) in &c.items {
        match (&it.kind, spec) {
            (ItemKind::Lit(s), _) => out.push_str(s),
            (ItemKind::Pad(n), _) => pad = Some(*n),
            (ItemKind::Opt, _) => {}
            (ItemKind::Field { .. }, Some(spec)) => {
                let s = spec.render(m, locale);
                if let Some(w) = pad.take() {
                    let len = s.chars().count();
                    if len > w {
                        return Err(RenderError::Format(format!("cannot print as output of {len} characters exceeds pad width of {w}")));
                    }
                    for _ in len..w {
                        out.push(' ');
                    }
                }
                out.push_str(&s);
            }
            (ItemKind::Field { .. }, None) => unreachable!(),
        }
    }
    Ok(out)
}

pub(crate) fn tokens(d: Dialect, p: &str, locale: Locale) -> Result<Vec<Token>, PatternError> {
    let c = compile(d, p, locale)?;
    let mut out: Vec<Token> = Vec::new();
    for (it, spec) in c.items {
        let text = String::from(&p[it.start..it.end]);
        // date-fns P/p expansions become one composite token.
        if it.expanded {
            let part = match (&it.kind, spec) {
                (ItemKind::Lit(s), _) => Spec::Literal(s.clone()),
                (_, Some(s)) => s,
                _ => continue,
            };
            if let Some(last) = out.last_mut() {
                if last.start == it.start && last.end == it.end {
                    if let TokenKind::Composite(parts) = &mut last.kind {
                        parts.push(part);
                        continue;
                    }
                }
            }
            out.push(Token { start: it.start, end: it.end, text, kind: TokenKind::Composite(alloc::vec![part]) });
            continue;
        }
        let kind = match (it.kind, spec) {
            (ItemKind::Lit(s), _) => TokenKind::Literal(s),
            (ItemKind::Pad(n), _) => TokenKind::PadNext(n),
            (ItemKind::Opt, _) => TokenKind::Optional,
            (ItemKind::Field { .. }, Some(Spec::Literal(s))) if d == Dialect::Icu => {
                if s == ICU_NULL {
                    TokenKind::Quirk { text: s, note: "ICU has no format for this letter count and prints the text \"null\"" }
                } else {
                    TokenKind::Quirk { text: s, note: "ICU accepts `l` (a deprecated Chinese-calendar leap month marker) and prints nothing" }
                }
            }
            (ItemKind::Field { .. }, Some(s)) => TokenKind::Field(s),
            (ItemKind::Field { .. }, None) => unreachable!(),
        };
        // Merge adjacent literals into one token.
        if let (TokenKind::Literal(s), Some(last)) = (&kind, out.last_mut()) {
            if let TokenKind::Literal(prev) = &mut last.kind {
                if last.end == it.start {
                    prev.push_str(s);
                    last.end = it.end;
                    last.text.push_str(&text);
                    continue;
                }
            }
        }
        out.push(Token { start: it.start, end: it.end, text, kind });
    }
    Ok(out)
}
