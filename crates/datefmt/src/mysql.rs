//! MySQL `DATE_FORMAT()` specifiers.
//!
//! `make_date_time` in `sql/item_timefunc.cc` (MySQL 8.4): `%` and the next
//! character form a specifier; an unknown one prints the character without
//! the `%` (`%%` prints `%`, `%q` prints `q`), and a `%` at the very end is
//! copied. Names come from `lc_time_names`; `en_US` and `en_GB` share the
//! English tables. `DATE_FORMAT` has no time zone fields: it formats the
//! wall clock it is given.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, Pad, Sign, Spec, TextField, Weeks, Width};
use crate::{PatternError, Token, TokenKind};

fn num(field: NumField, min: u8) -> Spec {
    Spec::Num { field, min, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
}

fn text(field: TextField, width: Width) -> Spec {
    Spec::Text { field, width, standalone: false, case: Case::AsIs, names: Names::Posix }
}

fn lit(s: &str) -> Spec {
    Spec::Literal(String::from(s))
}

fn spec(c: char) -> Option<TokenKind> {
    use NumField::*;
    let f = |s: Spec| Some(TokenKind::Field(s));
    let ampm = text(TextField::AmPm, Width::Abbreviated);
    match c {
        'M' => f(text(TextField::Month, Width::Wide)),
        'b' => f(text(TextField::Month, Width::Abbreviated)),
        'W' => f(text(TextField::Weekday, Width::Wide)),
        'a' => f(text(TextField::Weekday, Width::Abbreviated)),
        'D' => Some(TokenKind::Composite(vec![num(DayOfMonth, 1), Spec::OrdinalSuffix(DayOfMonth, Case::AsIs)])),
        'Y' => f(num(Year, 4)),
        'y' => f(Spec::Num { field: Year, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal }),
        'm' => f(num(Month, 2)),
        'c' => f(num(Month, 1)),
        'd' => f(num(DayOfMonth, 2)),
        'e' => f(num(DayOfMonth, 1)),
        'f' => f(Spec::Fraction { digits: 6, precision: 6 }),
        'H' => f(num(Hour23, 2)),
        'h' | 'I' => f(num(Hour12, 2)),
        'i' => f(num(Minute, 2)),
        'j' => f(num(DayOfYear, 3)),
        'k' => f(num(Hour23, 1)),
        'l' => f(num(Hour12, 1)),
        'p' => f(ampm),
        'r' => Some(TokenKind::Composite(vec![num(Hour12, 2), lit(":"), num(Minute, 2), lit(":"), num(Second, 2), lit(" "), ampm])),
        'S' | 's' => f(num(Second, 2)),
        'T' => Some(TokenKind::Composite(vec![num(Hour23, 2), lit(":"), num(Minute, 2), lit(":"), num(Second, 2)])),
        'U' => f(num(WeekOfYearSunday0, 2)),
        'u' => f(num(WeekOfYearIsoZero, 2)),
        'V' => f(num(WeekOfYear(Weeks::FirstSunday), 2)),
        'v' => f(num(WeekOfYear(Weeks::Iso), 2)),
        'X' => f(num(WeekYear(Weeks::FirstSunday), 4)),
        'x' => f(num(WeekYear(Weeks::Iso), 4)),
        'w' => f(num(Weekday0, 1)),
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
        let kind = if c != '%' || i + 1 == cs.len() {
            i += 1;
            TokenKind::Literal(String::from(c))
        } else {
            let n = cs[i + 1].1;
            i += 2;
            match spec(n) {
                Some(k) => k,
                None if n == '%' => TokenKind::Literal(String::from("%")),
                None => TokenKind::Quirk { text: String::from(n), note: "unknown specifier: MySQL prints the character without the %" },
            }
        };
        let end = end_of(i);
        let text = String::from(&p[start..end]);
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
