//! PostgreSQL `to_char(timestamptz, text)` template patterns.
//!
//! `parse_format` and `DCH_to_char` in `src/backend/utils/adt/formatting.c`
//! (PostgreSQL 17): at each position an optional prefix modifier (`FM`,
//! `TM`) is taken, then the first keyword of the table that the text starts
//! with (case matters: `Month`, `MONTH` and `month` differ, `mm` is `MM`),
//! then an optional suffix (`TH`, `th`, `SP`). Anything else is copied;
//! `"..."` quotes literal text, with `\` escaping inside it, and `\"`
//! outside quotes prints a quote. `to_char` never rejects a template.
//!
//! Without `FM`, numbers are zero-padded to their usual width and the full
//! month and day names are space-padded to nine characters. `TH` appends the
//! English ordinal suffix to numeric fields and is ignored elsewhere; `SP`
//! is accepted and ignored. `TM` uses the server's `lc_time` names (English
//! here) and turns the name padding off.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Weeks, Width, ZoneNames, ZoneStyle};
use crate::{PatternError, Token, TokenKind};

/// The keyword table in `DCH_keywords` order: the first keyword the text
/// starts with wins.
pub(crate) const KEYWORDS: &[&str] = &[
    "A.D.", "A.M.", "AD", "AM", "B.C.", "BC", "CC", "DAY", "DDD", "DD", "DY", "Day", "Dy", "D", "FF1", "FF2", "FF3", "FF4", "FF5", "FF6", "FX", "HH24", "HH12",
    "HH", "IDDD", "ID", "IW", "IYYY", "IYY", "IY", "I", "J", "MI", "MM", "MONTH", "MON", "MS", "Month", "Mon", "OF", "P.M.", "PM", "Q", "RM", "SSSSS", "SSSS",
    "SS", "TZH", "TZM", "TZ", "US", "WW", "W", "Y,YYY", "YYYY", "YYY", "YY", "Y", "a.d.", "a.m.", "ad", "am", "b.c.", "bc", "cc", "day", "ddd", "dd", "dy",
    "d", "ff1", "ff2", "ff3", "ff4", "ff5", "ff6", "fx", "hh24", "hh12", "hh", "iddd", "id", "iw", "iyyy", "iyy", "iy", "i", "j", "mi", "mm", "month", "mon",
    "ms", "of", "p.m.", "pm", "q", "rm", "sssss", "ssss", "ss", "tzh", "tzm", "tz", "us", "ww", "w", "y,yyy", "yyyy", "yyy", "yy", "y",
];

fn num(field: NumField, width: u8, fm: bool) -> Spec {
    if fm {
        Spec::Num { field, min: 1, pad: None, two_digits: false, sign: Sign::Normal }
    } else {
        Spec::Num { field, min: width, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
    }
}

fn two(field: NumField, fm: bool) -> Spec {
    Spec::Num { field, min: 2, pad: if fm { None } else { Some(Pad::Zero) }, two_digits: true, sign: Sign::Normal }
}

fn text(field: TextField, width: Width, case: Case) -> Spec {
    Spec::Text { field, width, standalone: false, case, names: Names::Posix }
}

/// A month or day name, padded to nine characters unless `FM` or `TM`.
fn name(field: TextField, case: Case, unpadded: bool) -> Spec {
    let t = text(field, Width::Wide, case);
    if unpadded { t } else { Spec::Padded(Box::new(t), 9) }
}

/// The value the `TH` suffix is computed from, for numeric keywords.
fn th_field(spec: &Spec) -> Option<NumField> {
    match spec {
        // TZM is numeric but DCH_to_char does not give it a suffix.
        Spec::Num { field: NumField::OffsetMinutes, .. } => None,
        Spec::Num { field, .. } => Some(*field),
        Spec::Fraction { digits, .. } => Some(NumField::FractionDigits(*digits)),
        _ => None,
    }
}

/// Meaning of a keyword under the `FM` / `TM` prefixes.
fn keyword(k: &str, fm: bool, tm: bool) -> TokenKind {
    use NumField::*;
    let f = TokenKind::Field;
    let case = |k: &str| {
        let mut cs = k.chars().filter(|c| c.is_ascii_alphabetic());
        let first = cs.next().unwrap_or('a');
        if first.is_ascii_lowercase() {
            Case::Lower
        } else if cs.all(|c| c.is_ascii_uppercase()) && k.chars().filter(|c| c.is_ascii_alphabetic()).count() > 1 {
            Case::Upper
        } else {
            Case::AsIs
        }
    };
    match k {
        "A.M." | "P.M." | "a.m." | "p.m." => {
            f(text(TextField::AmPmDotted, Width::Abbreviated, if k.starts_with(['a', 'p']) { Case::Lower } else { Case::AsIs }))
        }
        "AM" | "PM" => f(text(TextField::AmPm, Width::Abbreviated, Case::AsIs)),
        "am" | "pm" => f(text(TextField::AmPm, Width::Abbreviated, Case::Lower)),
        "A.D." | "B.C." | "a.d." | "b.c." => {
            f(text(TextField::EraDotted, Width::Abbreviated, if k.starts_with(['a', 'b']) { Case::Lower } else { Case::AsIs }))
        }
        "AD" | "BC" => f(text(TextField::Era, Width::Abbreviated, Case::AsIs)),
        "ad" | "bc" => f(text(TextField::Era, Width::Abbreviated, Case::Lower)),
        "HH" | "HH12" | "hh" | "hh12" => f(num(Hour12, 2, fm)),
        "HH24" | "hh24" => f(num(Hour23, 2, fm)),
        "MI" | "mi" => f(num(Minute, 2, fm)),
        "SS" | "ss" => f(num(Second, 2, fm)),
        "FF1" | "FF2" | "FF3" | "FF4" | "FF5" | "FF6" | "ff1" | "ff2" | "ff3" | "ff4" | "ff5" | "ff6" => {
            f(Spec::Fraction { digits: k.as_bytes()[2] - b'0', precision: 6 })
        }
        "MS" | "ms" => f(Spec::Fraction { digits: 3, precision: 6 }),
        "US" | "us" => f(Spec::Fraction { digits: 6, precision: 6 }),
        "SSSS" | "SSSSS" | "ssss" | "sssss" => f(num(SecondOfDay, 1, true)),
        "tz" => f(Spec::Zone(ZoneStyle::AbbreviationLower, ZoneNames::Java)),
        "TZ" => f(Spec::Zone(ZoneStyle::Abbreviation, ZoneNames::Java)),
        "TZH" | "tzh" => f(Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: false, minutes: 2, seconds: 0 })),
        "TZM" | "tzm" => f(num(OffsetMinutes, 2, false)),
        "OF" | "of" => f(Spec::Offset(OffsetStyle::WholeHours { pad: !fm })),
        "MONTH" | "Month" | "month" => f(name(TextField::Month, case(k), fm || tm)),
        "MON" | "Mon" | "mon" => f(text(TextField::Month, Width::Abbreviated, case(k))),
        "MM" | "mm" => f(num(Month, 2, fm)),
        "DAY" | "Day" | "day" => f(name(TextField::Weekday, case(k), fm || tm)),
        "DY" | "Dy" | "dy" => f(text(TextField::Weekday, Width::Abbreviated, case(k))),
        "DDD" | "ddd" => f(num(DayOfYear, 3, fm)),
        "IDDD" | "iddd" => f(num(IsoDayOfYear, 3, fm)),
        "DD" | "dd" => f(num(DayOfMonth, 2, fm)),
        "D" | "d" => f(num(Weekday1, 1, true)),
        "ID" | "id" => f(num(IsoWeekday, 1, true)),
        "WW" | "ww" => f(num(WeekOfYearFromJan1, 2, fm)),
        "IW" | "iw" => f(num(WeekOfYear(Weeks::Iso), 2, fm)),
        "Q" | "q" => f(num(Quarter, 1, true)),
        "CC" | "cc" => f(num(CenturyCount, 2, fm)),
        "Y,YYY" | "y,yyy" => TokenKind::Composite(vec![num(YearThousands, 1, true), Spec::Literal(String::from(",")), num(YearMod1000, 3, false)]),
        "YYYY" | "yyyy" => f(num(Year, 4, fm)),
        "IYYY" | "iyyy" => f(num(WeekYear(Weeks::Iso), 4, fm)),
        "YYY" | "yyy" => f(num(YearMod1000, 3, fm)),
        "IYY" | "iyy" => f(num(IsoYearMod1000, 3, fm)),
        "YY" | "yy" => f(two(Year, fm)),
        "IY" | "iy" => f(two(WeekYear(Weeks::Iso), fm)),
        "Y" | "y" => f(num(YearMod10, 1, true)),
        "I" | "i" => f(num(IsoYearMod10, 1, true)),
        "RM" | "rm" => {
            let t = text(TextField::RomanMonth, Width::Abbreviated, if k == "rm" { Case::Lower } else { Case::AsIs });
            f(if fm { t } else { Spec::Padded(Box::new(t), 4) })
        }
        "W" | "w" => f(num(DayOfWeekInMonth, 1, true)),
        "J" | "j" => f(num(JulianDay, 1, true)),
        // FX only matters to to_timestamp.
        _ => TokenKind::Literal(String::new()),
    }
}

pub(crate) fn tokens(p: &str) -> Result<Vec<Token>, PatternError> {
    let b = p.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let next_char = |i: usize| p[i..].chars().next().map_or(1, |c| c.len_utf8());
    while i < b.len() {
        let start = i;
        let rest = &p[i..];
        let prefix = ["FM", "fm", "TM", "tm"].into_iter().find(|s| rest.starts_with(s));
        if prefix.is_some() {
            i += 2;
        }
        let (fm, tm) = (prefix.is_some_and(|s| s.eq_ignore_ascii_case("fm")), prefix.is_some_and(|s| s.eq_ignore_ascii_case("tm")));
        let kw = KEYWORDS.iter().find(|k| p[i..].starts_with(**k));
        let kind = if let Some(k) = kw {
            i += k.len();
            let mut kind = keyword(k, fm, tm);
            let post = ["TH", "th", "SP"].into_iter().find(|s| p[i..].starts_with(s));
            if let Some(s) = post {
                i += 2;
                if s != "SP" {
                    if let TokenKind::Field(spec) = &kind {
                        if let Some(field) = th_field(spec) {
                            let case = if s == "TH" { Case::Upper } else { Case::AsIs };
                            kind = TokenKind::Composite(vec![spec.clone(), Spec::OrdinalSuffix(field, case)]);
                        }
                    } else if let TokenKind::Composite(parts) = &mut kind {
                        // Y,YYY: the suffix of the whole year.
                        parts.push(Spec::OrdinalSuffix(NumField::Year, if s == "TH" { Case::Upper } else { Case::AsIs }));
                    }
                }
            }
            kind
        } else if i < b.len() && b[i] == b'"' {
            // Quoted text up to the closing quote (or the end).
            i += 1;
            let mut s = String::new();
            while i < b.len() {
                if b[i] == b'"' {
                    i += 1;
                    break;
                }
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                }
                let n = next_char(i);
                s.push_str(&p[i..i + n]);
                i += n;
            }
            TokenKind::Literal(s)
        } else if i < b.len() {
            if b[i] == b'\\' && b.get(i + 1) == Some(&b'"') {
                i += 1;
            }
            let n = next_char(i);
            let s = String::from(&p[i..i + n]);
            i += n;
            TokenKind::Literal(s)
        } else {
            // A prefix at the very end prints nothing.
            TokenKind::Literal(String::new())
        };
        let text = String::from(&p[start..i]);
        if let (TokenKind::Literal(s), Some(last)) = (&kind, out.last_mut()) {
            if let TokenKind::Literal(prev) = &mut last.kind {
                if last.end == start && kw.is_none() {
                    prev.push_str(s);
                    last.end = i;
                    last.text.push_str(&text);
                    continue;
                }
            }
        }
        out.push(Token { start, end: i, text, kind });
    }
    Ok(out)
}
