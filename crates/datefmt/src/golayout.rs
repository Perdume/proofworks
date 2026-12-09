//! Go `time.Time.Format` layouts: the reference time
//! `Mon Jan 2 15:04:05 MST 2006` written the way the output should look.
//!
//! The scanner is `nextStdChunk` of Go 1.24 `time/format.go`: it walks the
//! layout byte by byte and takes the first reference element it recognizes;
//! everything else is copied. Go has no locale and no escape, and `Format`
//! never fails, so every layout is valid; text that merely contains a
//! reference digit (`"1"`, `"Jan"`) is a field whether or not it was meant
//! as one.

use alloc::string::String;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Width, ZoneNames, ZoneStyle};
use crate::{PatternError, Token, TokenKind};

fn num(field: NumField, min: u8, pad: Option<Pad>) -> Spec {
    Spec::Num { field, min, pad, two_digits: false, sign: Sign::Normal }
}

fn text(field: TextField, width: Width, case: Case) -> Spec {
    Spec::Text { field, width, standalone: false, case, names: Names::Posix }
}

fn iso(z_for_zero: bool, colon: bool, minutes: u8, seconds: u8) -> Spec {
    Spec::Offset(OffsetStyle::Iso { z_for_zero, colon, minutes, seconds })
}

fn starts_lower(b: &[u8], i: usize) -> bool {
    b.get(i).is_some_and(|c| c.is_ascii_lowercase())
}

/// The next reference element at or after `from`: `(start, end, spec)`.
fn next_std(b: &[u8], from: usize) -> Option<(usize, usize, Spec)> {
    use NumField::*;
    let at = |i: usize, s: &str| b.len() >= i + s.len() && &b[i..i + s.len()] == s.as_bytes();
    let z = Some(Pad::Zero);
    for i in from..b.len() {
        let hit = match b[i] {
            b'J' if at(i, "Jan") => {
                if at(i, "January") {
                    Some((7, text(TextField::Month, Width::Wide, Case::AsIs)))
                } else if !starts_lower(b, i + 3) {
                    Some((3, text(TextField::Month, Width::Abbreviated, Case::AsIs)))
                } else {
                    None
                }
            }
            b'M' if at(i, "Mon") => {
                if at(i, "Monday") {
                    Some((6, text(TextField::Weekday, Width::Wide, Case::AsIs)))
                } else if !starts_lower(b, i + 3) {
                    Some((3, text(TextField::Weekday, Width::Abbreviated, Case::AsIs)))
                } else {
                    None
                }
            }
            b'M' if at(i, "MST") => Some((3, Spec::Zone(ZoneStyle::Abbreviation, ZoneNames::Java))),
            b'0' if b.len() >= i + 2 && (b'1'..=b'6').contains(&b[i + 1]) => Some((
                2,
                match b[i + 1] {
                    b'1' => num(Month, 2, z),
                    b'2' => num(DayOfMonth, 2, z),
                    b'3' => num(Hour12, 2, z),
                    b'4' => num(Minute, 2, z),
                    b'5' => num(Second, 2, z),
                    _ => Spec::Num { field: Year, min: 2, pad: z, two_digits: true, sign: Sign::Normal },
                },
            )),
            b'0' if at(i, "002") => Some((3, num(DayOfYear, 3, z))),
            b'1' if at(i, "15") => Some((2, num(Hour23, 2, z))),
            b'1' => Some((1, num(Month, 1, None))),
            b'2' if at(i, "2006") => Some((4, num(Year, 4, z))),
            b'2' => Some((1, num(DayOfMonth, 1, None))),
            b'_' if at(i, "_2006") => {
                // A literal `_` followed by the year.
                return Some((i + 1, i + 5, num(Year, 4, z)));
            }
            b'_' if at(i, "_2") => Some((2, num(DayOfMonth, 2, Some(Pad::Space)))),
            b'_' if at(i, "__2") => Some((3, num(DayOfYear, 3, Some(Pad::Space)))),
            b'3' => Some((1, num(Hour12, 1, None))),
            b'4' => Some((1, num(Minute, 1, None))),
            b'5' => Some((1, num(Second, 1, None))),
            b'P' if at(i, "PM") => Some((2, text(TextField::AmPm, Width::Abbreviated, Case::AsIs))),
            b'p' if at(i, "pm") => Some((2, text(TextField::AmPm, Width::Abbreviated, Case::Lower))),
            b'-' if at(i, "-070000") => Some((7, iso(false, false, 1, 2))),
            b'-' if at(i, "-07:00:00") => Some((9, iso(false, true, 1, 2))),
            b'-' if at(i, "-0700") => Some((5, iso(false, false, 1, 0))),
            b'-' if at(i, "-07:00") => Some((6, iso(false, true, 1, 0))),
            b'-' if at(i, "-07") => Some((3, iso(false, false, 2, 0))),
            b'Z' if at(i, "Z070000") => Some((7, iso(true, false, 1, 2))),
            b'Z' if at(i, "Z07:00:00") => Some((9, iso(true, true, 1, 2))),
            b'Z' if at(i, "Z0700") => Some((5, iso(true, false, 1, 0))),
            b'Z' if at(i, "Z07:00") => Some((6, iso(true, true, 1, 0))),
            b'Z' if at(i, "Z07") => Some((3, iso(true, false, 2, 0))),
            c @ (b'.' | b',') if b.get(i + 1).is_some_and(|&d| d == b'0' || d == b'9') => {
                let ch = b[i + 1];
                let mut j = i + 1;
                while j < b.len() && b[j] == ch {
                    j += 1;
                }
                // The run of digits must end the number.
                if b.get(j).is_some_and(|d| d.is_ascii_digit()) {
                    None
                } else {
                    // Go prints at most nine digits, whatever the run length.
                    let n = (j - i - 1).min(9) as u8;
                    let spec =
                        if ch == b'0' { Spec::Fraction { digits: n, precision: 9 } } else { Spec::FractionTrimmed { digits: n, separator: Some(c as char) } };
                    Some((j - i, spec))
                }
            }
            _ => None,
        };
        if let Some((len, spec)) = hit {
            return Some((i, i + len, spec));
        }
    }
    None
}

pub(crate) fn tokens(p: &str) -> Result<Vec<Token>, PatternError> {
    let b = p.as_bytes();
    let mut out: Vec<Token> = Vec::new();
    let mut lit_start = 0;
    let mut i = 0;
    let push_lit = |out: &mut Vec<Token>, s: usize, e: usize| {
        if s < e {
            let text = String::from(&p[s..e]);
            out.push(Token { start: s, end: e, text: text.clone(), kind: TokenKind::Literal(text) });
        }
    };
    while let Some((s, e, spec)) = next_std(b, i) {
        push_lit(&mut out, lit_start, s);
        let text = String::from(&p[s..e]);
        let kind = match spec {
            // `.000`: the separator, then the digits.
            f @ Spec::Fraction { .. } => TokenKind::Composite(alloc::vec![Spec::Literal(String::from(&p[s..s + 1])), f]),
            other => TokenKind::Field(other),
        };
        out.push(Token { start: s, end: e, text, kind });
        i = e;
        lit_start = e;
    }
    push_lit(&mut out, lit_start, b.len());
    Ok(out)
}
