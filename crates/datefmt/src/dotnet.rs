//! .NET date and time format strings, as `DateTimeOffset.ToString(format,
//! culture)` reads them (.NET 8, `DateTimeFormat.FormatCustomized` and
//! `ExpandStandardFormatToCustomPattern`, ICU culture data).
//!
//! A format of one character is a standard format (`d`, `D`, `f`, `F`,
//! `g`, `G`, `M`, `O`, `R`, `s`, `t`, `T`, `u`, `Y`); any other single
//! character, and `U` (which needs a `DateTime`), throws `FormatException`.
//! Longer formats are custom: runs of `d`, `f`, `F`, `g`, `h`, `H`, `K`, `m`,
//! `M`, `s`, `t`, `y`, `z` are fields, `:` and `/` print the culture's
//! separators, `'...'` and `"..."` quote, `\` escapes one character and
//! `%c` formats `c` alone; every other character is copied. More than seven
//! `f` or `F`, an unterminated quote, a trailing `\` or `%`, and `%%` throw.
//! An `F` run whose digits are all zero prints nothing and also deletes a `.`
//! that the output ends with.
//!
//! Local mean time keeps whole minutes in .NET: the offset is truncated
//! toward the zone's base offset (`lib.rs` applies it before rendering).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Width};
use crate::{Dialect, Locale, PatternError, Token, TokenKind};

fn num(field: NumField, min: usize) -> Spec {
    Spec::Num { field, min: min.min(255) as u8, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
}

fn text(field: TextField, width: Width, names: Names) -> Spec {
    Spec::Text { field, width, standalone: false, case: Case::AsIs, names }
}

fn err(at: usize, msg: &str) -> PatternError {
    PatternError { dialect: Dialect::Dotnet, at, message: String::from(msg) }
}

/// The culture's pattern behind a standard format letter.
fn standard_pattern(c: char, locale: Locale) -> Option<String> {
    let gb = locale == Locale::EnGb;
    let (short_date, long_date, short_time, long_time, month_day) = if gb {
        ("dd/MM/yyyy", "dddd d MMMM yyyy", "HH:mm", "HH:mm:ss", "d MMMM")
    } else {
        ("M/d/yyyy", "dddd, MMMM d, yyyy", "h:mm\u{202f}tt", "h:mm:ss\u{202f}tt", "MMMM d")
    };
    Some(match c {
        'd' => String::from(short_date),
        'D' => String::from(long_date),
        'f' => alloc::format!("{long_date} {short_time}"),
        'F' => alloc::format!("{long_date} {long_time}"),
        'g' => alloc::format!("{short_date} {short_time}"),
        'G' => alloc::format!("{short_date} {long_time}"),
        'm' | 'M' => String::from(month_day),
        't' => String::from(short_time),
        'T' => String::from(long_time),
        'y' | 'Y' => String::from("MMMM yyyy"),
        _ => return None,
    })
}

/// Standard formats that do not depend on the culture.
fn invariant_standard(c: char) -> Option<Vec<Spec>> {
    let lit = |s: &str| Spec::Literal(String::from(s));
    let z = |f: NumField, n: usize| num(f, n);
    let utc = |s: Spec| Spec::Utc(alloc::boxed::Box::new(s));
    let iso_offset = Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 0 });
    use NumField::*;
    Some(match c {
        'o' | 'O' => vec![
            z(Year, 4),
            lit("-"),
            z(Month, 2),
            lit("-"),
            z(DayOfMonth, 2),
            lit("T"),
            z(Hour23, 2),
            lit(":"),
            z(Minute, 2),
            lit(":"),
            z(Second, 2),
            lit("."),
            Spec::Fraction { digits: 7, precision: 7 },
            iso_offset,
        ],
        'r' | 'R' => vec![
            utc(text(TextField::Weekday, Width::Abbreviated, Names::Posix)),
            lit(", "),
            utc(z(DayOfMonth, 2)),
            lit(" "),
            utc(text(TextField::Month, Width::Abbreviated, Names::Posix)),
            lit(" "),
            utc(z(Year, 4)),
            lit(" "),
            utc(z(Hour23, 2)),
            lit(":"),
            utc(z(Minute, 2)),
            lit(":"),
            utc(z(Second, 2)),
            lit(" GMT"),
        ],
        's' => vec![z(Year, 4), lit("-"), z(Month, 2), lit("-"), z(DayOfMonth, 2), lit("T"), z(Hour23, 2), lit(":"), z(Minute, 2), lit(":"), z(Second, 2)],
        'u' => vec![
            utc(z(Year, 4)),
            lit("-"),
            utc(z(Month, 2)),
            lit("-"),
            utc(z(DayOfMonth, 2)),
            lit(" "),
            utc(z(Hour23, 2)),
            lit(":"),
            utc(z(Minute, 2)),
            lit(":"),
            utc(z(Second, 2)),
            lit("Z"),
        ],
        _ => return None,
    })
}

/// Parse a custom format into tokens (spans relative to `base`).
fn custom(p: &str, base: usize, locale: Locale, out: &mut Vec<Token>) -> Result<(), PatternError> {
    use NumField::*;
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let mut i = 0;
    while i < cs.len() {
        let (pos, ch) = cs[i];
        let run = cs[i..].iter().take_while(|x| x.1 == ch).count();
        let field_run = |k: TokenKind| (run, k);
        let (len, kind): (usize, TokenKind) = match ch {
            'g' => field_run(TokenKind::Field(text(TextField::Era, Width::Abbreviated, Names::Cldr))),
            'h' => field_run(TokenKind::Field(num(Hour12, run.min(2)))),
            'H' => field_run(TokenKind::Field(num(Hour23, run.min(2)))),
            'm' => field_run(TokenKind::Field(num(Minute, run.min(2)))),
            's' => field_run(TokenKind::Field(num(Second, run.min(2)))),
            'f' | 'F' => {
                if run > 7 {
                    return Err(err(base + pos, "more than seven fraction digits (f or F) throw FormatException"));
                }
                if ch == 'f' {
                    field_run(TokenKind::Field(Spec::Fraction { digits: run as u8, precision: 7 }))
                } else {
                    let trimmed = Spec::FractionTrimmed { digits: run as u8, separator: None };
                    // A zero fraction also deletes the '.' the output ends with:
                    // fold that '.' into the token.
                    if let Some(TokenKind::Literal(s)) = out.last().map(|t| &t.kind) {
                        if s.ends_with('.') {
                            let mut last = out.pop().unwrap();
                            let dotted = Spec::FractionTrimmed { digits: run as u8, separator: Some('.') };
                            let start = if last.text.ends_with('.') && last.end == base + pos {
                                // An unquoted '.' right before the run.
                                last.end -= 1;
                                last.text.pop();
                                if let TokenKind::Literal(s) = &mut last.kind {
                                    s.pop();
                                }
                                let at = last.end;
                                if !last.text.is_empty() {
                                    out.push(last);
                                }
                                at
                            } else {
                                // A quoted or escaped '.': one composite.
                                let mut prefix = match &last.kind {
                                    TokenKind::Literal(s) => s.clone(),
                                    _ => String::new(),
                                };
                                prefix.pop();
                                let mut parts = Vec::new();
                                if !prefix.is_empty() {
                                    parts.push(Spec::Literal(prefix));
                                }
                                parts.push(dotted);
                                let end = base + end_of(i + run);
                                let mut text = last.text.clone();
                                text.push_str(&p[pos..end_of(i + run)]);
                                out.push(Token { start: last.start, end, text, kind: TokenKind::Composite(parts) });
                                i += run;
                                continue;
                            };
                            let end = base + end_of(i + run);
                            out.push(Token { start, end, text: alloc::format!(".{}", &p[pos..end_of(i + run)]), kind: TokenKind::Field(dotted) });
                            i += run;
                            continue;
                        }
                    }
                    field_run(TokenKind::Field(trimmed))
                }
            }
            't' => {
                let case = if locale == Locale::EnGb { Case::AsIs } else { Case::Upper };
                if run == 1 {
                    (1, TokenKind::Field(Spec::Text { field: TextField::AmPm, width: Width::Narrow, standalone: false, case, names: Names::Cldr }))
                } else {
                    field_run(TokenKind::Field(text(TextField::AmPm, Width::Abbreviated, Names::Cldr)))
                }
            }
            'd' => field_run(TokenKind::Field(match run {
                1 | 2 => num(DayOfMonth, run),
                3 => text(TextField::Weekday, Width::Abbreviated, Names::Cldr),
                _ => text(TextField::Weekday, Width::Wide, Names::Cldr),
            })),
            'M' => field_run(TokenKind::Field(match run {
                1 | 2 => num(Month, run),
                3 => text(TextField::Month, Width::Abbreviated, Names::Cldr),
                _ => text(TextField::Month, Width::Wide, Names::Cldr),
            })),
            'y' => field_run(TokenKind::Field(match run {
                1 => Spec::Num { field: Year, min: 1, pad: None, two_digits: true, sign: Sign::Normal },
                2 => Spec::Num { field: Year, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal },
                n => num(Year, n),
            })),
            'z' => field_run(TokenKind::Field(Spec::Offset(match run {
                1 => OffsetStyle::Hour,
                2 => OffsetStyle::Iso { z_for_zero: false, colon: false, minutes: 2, seconds: 0 },
                _ => OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 0 },
            }))),
            'K' => (1, TokenKind::Field(Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 0 }))),
            ':' => (1, TokenKind::Literal(String::from(":"))),
            '/' => (1, TokenKind::Literal(String::from("/"))),
            '\'' | '"' => {
                let mut s = String::new();
                let mut j = i + 1;
                let mut closed = false;
                while j < cs.len() {
                    let c = cs[j].1;
                    j += 1;
                    if c == ch {
                        closed = true;
                        break;
                    }
                    if c == '\\' {
                        match cs.get(j) {
                            Some(&(_, n)) => {
                                s.push(n);
                                j += 1;
                            }
                            None => return Err(err(base + pos, "a quoted string ends with a backslash")),
                        }
                    } else {
                        s.push(c);
                    }
                }
                if !closed {
                    return Err(err(base + pos, "unterminated quoted string"));
                }
                (j - i, TokenKind::Literal(s))
            }
            '%' => match cs.get(i + 1) {
                Some(&(npos, n)) if n != '%' => {
                    // `%c` formats the one character c as a custom format.
                    let sub = &p[npos..end_of(i + 2)];
                    custom(sub, base + npos, locale, out)?;
                    // Give the token the span of `%c`.
                    let end = base + end_of(i + 2);
                    if let Some(t) = out.last_mut().filter(|t| t.end == end) {
                        t.start = t.start.min(base + pos);
                        t.text = String::from(&p[t.start - base..end_of(i + 2)]);
                    }
                    i += 2;
                    continue;
                }
                _ => return Err(err(base + pos, "% must be followed by one format character (not %, not the end)")),
            },
            '\\' => match cs.get(i + 1) {
                Some(&(_, n)) => (2, TokenKind::Literal(String::from(n))),
                None => return Err(err(base + pos, "a trailing backslash throws FormatException")),
            },
            c => (1, TokenKind::Literal(String::from(c))),
        };
        let start = base + pos;
        let end = base + end_of(i + len);
        let tok = Token { start, end, text: String::from(&p[pos..end_of(i + len)]), kind };
        // Merge adjacent literals.
        if let (TokenKind::Literal(s), Some(last)) = (&tok.kind, out.last_mut()) {
            if let TokenKind::Literal(prev) = &mut last.kind {
                if last.end == tok.start {
                    prev.push_str(s);
                    last.end = tok.end;
                    last.text.push_str(&tok.text);
                    i += len;
                    continue;
                }
            }
        }
        out.push(tok);
        i += len;
    }
    Ok(())
}

fn flatten(toks: Vec<Token>) -> Vec<Spec> {
    let mut parts = Vec::new();
    for t in toks {
        match t.kind {
            TokenKind::Literal(s) => parts.push(Spec::Literal(s)),
            TokenKind::Field(s) => parts.push(s),
            TokenKind::Composite(v) => parts.extend(v),
            _ => {}
        }
    }
    parts
}

pub(crate) fn tokens(p: &str, locale: Locale) -> Result<Vec<Token>, PatternError> {
    if p.is_empty() {
        // DateTimeOffset's default: the short date, the long time, zzz.
        let short_date = standard_pattern('d', locale).unwrap_or_default();
        let long_time = standard_pattern('T', locale).unwrap_or_default();
        let mut toks = Vec::new();
        custom(&alloc::format!("{short_date} {long_time} zzz"), 0, locale, &mut toks)?;
        return Ok(vec![Token { start: 0, end: 0, text: String::new(), kind: TokenKind::Composite(flatten(toks)) }]);
    }
    let mut chars = p.chars();
    let single = match (chars.next(), chars.next()) {
        // One UTF-16 unit: a standard format.
        (Some(c), None) if (c as u32) < 0x1_0000 => Some(c),
        _ => None,
    };
    if let Some(c) = single {
        let parts = if let Some(v) = invariant_standard(c) {
            v
        } else if let Some(pat) = standard_pattern(c, locale) {
            let mut toks = Vec::new();
            custom(&pat, 0, locale, &mut toks)?;
            flatten(toks)
        } else if c == 'U' {
            return Err(err(0, "U (universal full date/time) throws FormatException for DateTimeOffset"));
        } else {
            return Err(err(0, "a one-character format must be a standard format specifier (d D f F g G M O R s t T u Y)"));
        };
        return Ok(vec![Token { start: 0, end: p.len(), text: String::from(p), kind: TokenKind::Composite(parts) }]);
    }
    let mut out = Vec::new();
    custom(p, 0, locale, &mut out)?;
    Ok(out)
}
