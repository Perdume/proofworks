//! PHP `date()` / `DateTimeInterface::format()` format letters.
//!
//! The format is read one byte at a time (`date_format` in
//! `ext/date/php_date.c`, PHP 8.3): a letter with a meaning prints a field,
//! `\` prints the next byte as is, every other byte is copied. Nothing is
//! ever rejected. A trailing `\` prints the NUL byte that terminates the
//! format string in memory.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Weeks, Width, ZoneNames, ZoneStyle};
use crate::{PatternError, Token, TokenKind};

fn num(field: NumField, min: u8) -> Spec {
    Spec::Num { field, min, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
}

fn text(field: TextField, width: Width, case: Case) -> Spec {
    Spec::Text { field, width, standalone: false, case, names: Names::Posix }
}

fn lit(s: &str) -> Spec {
    Spec::Literal(String::from(s))
}

fn iso(colon: bool) -> Spec {
    Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon, minutes: 1, seconds: 0 })
}

/// The meaning of one format letter, or None for a copied byte.
pub(crate) fn letter(c: char) -> Option<TokenKind> {
    use NumField::*;
    let f = |s: Spec| Some(TokenKind::Field(s));
    match c {
        'd' => f(num(DayOfMonth, 2)),
        'D' => f(text(TextField::Weekday, Width::Abbreviated, Case::AsIs)),
        'j' => f(num(DayOfMonth, 1)),
        'l' => f(text(TextField::Weekday, Width::Wide, Case::AsIs)),
        'N' => f(num(IsoWeekday, 1)),
        'S' => f(Spec::OrdinalSuffix(DayOfMonth, Case::AsIs)),
        'w' => f(num(Weekday0, 1)),
        'z' => f(num(DayOfYear0, 1)),
        'W' => f(num(WeekOfYear(Weeks::Iso), 2)),
        'o' => f(num(WeekYear(Weeks::Iso), 1)),
        'F' => f(text(TextField::Month, Width::Wide, Case::AsIs)),
        'm' => f(num(Month, 2)),
        'M' => f(text(TextField::Month, Width::Abbreviated, Case::AsIs)),
        'n' => f(num(Month, 1)),
        't' => f(num(DaysInMonth, 1)),
        'L' => f(num(LeapYear, 1)),
        'y' => f(Spec::Num { field: Year, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal }),
        'Y' => f(num(Year, 4)),
        'x' => f(Spec::Num { field: Year, min: 4, pad: Some(Pad::Zero), two_digits: false, sign: Sign::ExceedsPad }),
        'X' => Some(TokenKind::Composite(vec![lit("+"), num(Year, 4)])),
        'a' => f(text(TextField::AmPm, Width::Abbreviated, Case::Lower)),
        'A' => f(text(TextField::AmPm, Width::Abbreviated, Case::AsIs)),
        'B' => f(num(Swatch, 3)),
        'g' => f(num(Hour12, 1)),
        'G' => f(num(Hour23, 1)),
        'h' => f(num(Hour12, 2)),
        'H' => f(num(Hour23, 2)),
        'i' => f(num(Minute, 2)),
        's' => f(num(Second, 2)),
        'u' => f(Spec::Fraction { digits: 6, precision: 6 }),
        'v' => f(Spec::Fraction { digits: 3, precision: 3 }),
        'e' => f(Spec::Zone(ZoneStyle::Id, ZoneNames::Java)),
        'I' => f(num(Dst, 1)),
        'O' => f(iso(false)),
        'P' => f(iso(true)),
        'p' => f(Spec::Offset(OffsetStyle::UtcZ)),
        'T' => f(Spec::Zone(ZoneStyle::Abbreviation, ZoneNames::Java)),
        'Z' => f(num(OffsetSeconds, 1)),
        'c' => Some(TokenKind::Composite(vec![
            num(Year, 4),
            lit("-"),
            num(Month, 2),
            lit("-"),
            num(DayOfMonth, 2),
            lit("T"),
            num(Hour23, 2),
            lit(":"),
            num(Minute, 2),
            lit(":"),
            num(Second, 2),
            iso(true),
        ])),
        'r' => Some(TokenKind::Composite(vec![
            text(TextField::Weekday, Width::Abbreviated, Case::AsIs),
            lit(", "),
            num(DayOfMonth, 2),
            lit(" "),
            text(TextField::Month, Width::Abbreviated, Case::AsIs),
            lit(" "),
            num(Year, 4),
            lit(" "),
            num(Hour23, 2),
            lit(":"),
            num(Minute, 2),
            lit(":"),
            num(Second, 2),
            lit(" "),
            iso(false),
        ])),
        'U' => f(num(EpochSeconds, 1)),
        _ => None,
    }
}

pub(crate) fn tokens(p: &str) -> Result<Vec<Token>, PatternError> {
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let (start, c) = cs[i];
        let (end, kind) = if c == '\\' {
            match cs.get(i + 1) {
                Some(&(_, n)) => {
                    i += 2;
                    (end_of(i), TokenKind::Literal(String::from(n)))
                }
                None => {
                    i += 1;
                    (p.len(), TokenKind::Quirk { text: String::from("\0"), note: "a trailing backslash prints the NUL byte that ends the format string" })
                }
            }
        } else {
            i += 1;
            (end_of(i), letter(c).unwrap_or_else(|| TokenKind::Literal(String::from(c))))
        };
        let text = String::from(&p[start..end]);
        // Merge adjacent literals into one token.
        if let (TokenKind::Literal(s), Some(last)) = (&kind, out.last_mut()) {
            if let TokenKind::Literal(prev) = &mut last.kind {
                if last.end == start {
                    prev.push_str(s);
                    last.end = end;
                    last.text.push_str(&text);
                    continue;
                }
            }
        }
        out.push(Token { start, end, text, kind });
    }
    Ok(out)
}
