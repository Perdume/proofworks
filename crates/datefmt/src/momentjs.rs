//! moment and Day.js `format()` tokens.
//!
//! Both read letter runs whose case meanings differ from LDML: `YYYY` is the
//! calendar year, `DD` the day of the month, `dddd` the weekday, `Do` an
//! ordinal. Both quote with brackets and never reject a pattern.
//!
//! moment 2.31 (`formatMoment`, `expandFormat`, `makeFormatFunction`):
//! first the locale's long formats (`LT`, `LTS`, `L`..`LLLL`, `l`..`llll`)
//! are substituted outside `[...]`; then the result is split by the
//! `formattingTokens` regular expression, whose alternatives are tried in
//! order at each position, not longest first. A token with a formatter
//! prints its field; any other piece prints itself without backslashes, a
//! `[...]` piece without its brackets. The last alternative is `.`, which
//! does not match a line terminator, so `\n`, `\r`, U+2028 and U+2029
//! outside brackets vanish (and a pattern of nothing else throws a
//! TypeError). A bracket runs to the last `]` before the next `[`.
//!
//! Day.js 1.11 without plugins replaces the matches of `REGEX_FORMAT`
//! (`[...]` with at least one character, `YYYY`, `YY`, `M`..`MMMM`, `D`,
//! `DD`, `d`..`dddd`, `H`, `HH`, `h`, `hh`, `a`, `A`, `m`, `mm`, `s`, `ss`,
//! `Z`, `ZZ`, `SSS`) and copies everything else, including the letters it
//! does not know (`Q`, `Do`, `X`, `SS`).
//!
//! An empty pattern formats with each library's default,
//! `YYYY-MM-DDTHH:mm:ssZ`.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::spec::{Case, Names, NumField, OffsetStyle, Pad, Sign, Spec, TextField, Weeks, Width};
use crate::{Dialect, Locale, PatternError, Token, TokenKind};

const DEFAULT_FORMAT: &str = "YYYY-MM-DDTHH:mm:ssZ";

fn num(field: NumField, min: u8) -> Spec {
    Spec::Num { field, min, pad: Some(Pad::Zero), two_digits: false, sign: Sign::Normal }
}

fn two(field: NumField) -> Spec {
    Spec::Num { field, min: 2, pad: Some(Pad::Zero), two_digits: true, sign: Sign::Normal }
}

fn text(field: TextField, width: Width, case: Case) -> Spec {
    Spec::Text { field, width, standalone: false, case, names: Names::Posix }
}

fn lit(s: &str) -> Spec {
    Spec::Literal(String::from(s))
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

// ------------------------------------------------------------------ moment

/// A moment format token with a formatter.
fn moment_token(t: &str) -> Option<TokenKind> {
    use NumField::*;
    let f = |s: Spec| Some(TokenKind::Field(s));
    let comp = |v: Vec<Spec>| Some(TokenKind::Composite(v));
    match t {
        "M" => f(num(Month, 1)),
        "MM" => f(num(Month, 2)),
        "Mo" => f(Spec::Ordinal(Month)),
        "MMM" => f(text(TextField::Month, Width::Abbreviated, Case::AsIs)),
        "MMMM" => f(text(TextField::Month, Width::Wide, Case::AsIs)),
        "Q" => f(num(Quarter, 1)),
        "Qo" => f(Spec::Ordinal(Quarter)),
        "D" => f(num(DayOfMonth, 1)),
        "DD" => f(num(DayOfMonth, 2)),
        "Do" => f(Spec::Ordinal(DayOfMonth)),
        "DDD" => f(num(DayOfYear, 1)),
        "DDDD" => f(num(DayOfYear, 3)),
        "DDDo" => f(Spec::Ordinal(DayOfYear)),
        "d" => f(num(Weekday0, 1)),
        "do" => f(Spec::Ordinal(Weekday0)),
        "dd" => f(text(TextField::Weekday, Width::Short, Case::AsIs)),
        "ddd" => f(text(TextField::Weekday, Width::Abbreviated, Case::AsIs)),
        "dddd" => f(text(TextField::Weekday, Width::Wide, Case::AsIs)),
        "e" => f(num(LocalWeekday0, 1)),
        "E" => f(num(IsoWeekday, 1)),
        "eHHmm" => comp(vec![num(LocalWeekday0, 1), num(Hour23, 2), num(Minute, 2)]),
        "w" => f(num(WeekOfYear(Weeks::Locale), 1)),
        "ww" => f(num(WeekOfYear(Weeks::Locale), 2)),
        "wo" => f(Spec::Ordinal(WeekOfYear(Weeks::Locale))),
        "W" => f(num(WeekOfYear(Weeks::Iso), 1)),
        "WW" => f(num(WeekOfYear(Weeks::Iso), 2)),
        "Wo" => f(Spec::Ordinal(WeekOfYear(Weeks::Iso))),
        "Y" => f(Spec::Num { field: Year, min: 4, pad: Some(Pad::Zero), two_digits: false, sign: Sign::ExceedsPad }),
        "YY" => f(two(Year)),
        "YYYY" => f(num(Year, 4)),
        "YYYYY" => f(num(Year, 5)),
        "YYYYYY" => comp(vec![lit("+"), num(Year, 6)]),
        "y" => f(num(YearOfEra, 1)),
        "yy" => f(num(YearOfEra, 2)),
        "yyy" => f(num(YearOfEra, 3)),
        "yyyy" => f(num(YearOfEra, 4)),
        "yo" => f(Spec::Ordinal(YearOfEra)),
        "N" | "NN" | "NNN" | "NNNNN" => f(text(TextField::Era, Width::Abbreviated, Case::AsIs)),
        "NNNN" => f(text(TextField::Era, Width::Wide, Case::AsIs)),
        "gg" => f(two(WeekYear(Weeks::Locale))),
        "gggg" => f(num(WeekYear(Weeks::Locale), 4)),
        "ggggg" => f(num(WeekYear(Weeks::Locale), 5)),
        "GG" => f(two(WeekYear(Weeks::Iso))),
        "GGGG" => f(num(WeekYear(Weeks::Iso), 4)),
        "GGGGG" => f(num(WeekYear(Weeks::Iso), 5)),
        "a" => f(text(TextField::AmPm, Width::Abbreviated, Case::Lower)),
        "A" => f(text(TextField::AmPm, Width::Abbreviated, Case::AsIs)),
        "H" => f(num(Hour23, 1)),
        "HH" => f(num(Hour23, 2)),
        "h" => f(num(Hour12, 1)),
        "hh" => f(num(Hour12, 2)),
        "k" => f(num(Hour24, 1)),
        "kk" => f(num(Hour24, 2)),
        "hmm" => comp(vec![num(Hour12, 1), num(Minute, 2)]),
        "hmmss" => comp(vec![num(Hour12, 1), num(Minute, 2), num(Second, 2)]),
        "Hmm" => comp(vec![num(Hour23, 1), num(Minute, 2)]),
        "Hmmss" => comp(vec![num(Hour23, 1), num(Minute, 2), num(Second, 2)]),
        "m" => f(num(Minute, 1)),
        "mm" => f(num(Minute, 2)),
        "s" => f(num(Second, 1)),
        "ss" => f(num(Second, 2)),
        "S" | "SS" | "SSS" | "SSSS" | "SSSSS" | "SSSSSS" | "SSSSSSS" | "SSSSSSSS" | "SSSSSSSSS" => f(Spec::Fraction { digits: t.len() as u8, precision: 3 }),
        "z" | "zz" => Some(TokenKind::Quirk {
            text: String::new(),
            note: "moment prints a zone name only with moment-timezone or in UTC mode; a local moment prints nothing",
        }),
        "Z" => f(Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: true, minutes: 1, seconds: 0 })),
        "ZZ" => f(Spec::Offset(OffsetStyle::Iso { z_for_zero: false, colon: false, minutes: 1, seconds: 0 })),
        "X" => f(num(EpochSeconds, 1)),
        "x" => f(num(EpochMillis, 1)),
        _ => None,
    }
}

/// `\[[^\[]*\]` at `i`: the end (exclusive) of the bracket piece.
fn bracket(cs: &[char], i: usize) -> Option<usize> {
    if cs.get(i) != Some(&'[') {
        return None;
    }
    let mut stop = i + 1;
    while stop < cs.len() && cs[stop] != '[' {
        stop += 1;
    }
    (i + 1..stop).rev().find(|&j| cs[j] == ']').map(|j| j + 1)
}

/// The token group of `formattingTokens` at `p` (no backslash): its length.
fn moment_group(cs: &[char], p: usize) -> Option<usize> {
    let at = |k: usize| cs.get(p + k).copied();
    let run = |c: char, max: usize| (0..max).take_while(|&k| at(k) == Some(c)).count();
    let lit = |s: &str| s.chars().enumerate().all(|(k, c)| at(k) == Some(c));
    let c = at(0)?;
    // eHHmm
    if lit("eHHmm") {
        return Some(5);
    }
    // [Hh]mm(ss)?
    if (c == 'H' || c == 'h') && at(1) == Some('m') && at(2) == Some('m') {
        return Some(if at(3) == Some('s') && at(4) == Some('s') { 5 } else { 3 });
    }
    if lit("Mo") {
        return Some(2);
    }
    if c == 'M' {
        return Some(run('M', 4));
    }
    if lit("Do") {
        return Some(2);
    }
    if lit("DDDo") {
        return Some(4);
    }
    if c == 'D' {
        return Some(run('D', 4));
    }
    if c == 'd' && at(1) == Some('d') {
        return Some(run('d', 4));
    }
    if c == 'd' {
        return Some(if at(1) == Some('o') { 2 } else { 1 });
    }
    // w[o|w]? and W[o|W]? (the class also holds '|')
    if c == 'w' {
        return Some(if matches!(at(1), Some('o' | '|' | 'w')) { 2 } else { 1 });
    }
    if c == 'W' {
        return Some(if matches!(at(1), Some('o' | '|' | 'W')) { 2 } else { 1 });
    }
    if c == 'Q' {
        return Some(if at(1) == Some('o') { 2 } else { 1 });
    }
    if c == 'N' {
        return Some(run('N', 5));
    }
    if c == 'Y' {
        let n = run('Y', 6);
        // YYYYYY|YYYYY|YYYY|YY
        if n >= 2 {
            return Some(if n == 3 { 2 } else { n });
        }
    }
    if c == 'y' {
        let n = run('y', 4);
        if n >= 2 {
            return Some(n);
        }
        return Some(if at(1) == Some('o') { 2 } else { 1 });
    }
    if c == 'g' || c == 'G' {
        let n = run(c, 5);
        if n >= 2 {
            // gg(ggg?)?: 2, 4 or 5.
            return Some(match n {
                5 => 5,
                4 => 4,
                _ => 2,
            });
        }
    }
    if matches!(c, 'e' | 'E' | 'a' | 'A' | 'x' | 'X') {
        return Some(1);
    }
    if matches!(c, 'h' | 'H' | 'k' | 'm' | 's' | 'z' | 'Z') {
        return Some(run(c, 2));
    }
    if c == 'S' {
        return Some(run('S', 9));
    }
    // `.`: any character but a line terminator.
    if is_line_terminator(c) { None } else { Some(1) }
}

/// The long formats of the locale (`en`: the US ones).
fn long_format(key: &str, locale: Locale) -> Option<&'static str> {
    let gb = locale == Locale::EnGb;
    Some(match (key, gb) {
        ("LTS", false) => "h:mm:ss A",
        ("LT", false) => "h:mm A",
        ("L", false) => "MM/DD/YYYY",
        ("LL", false) => "MMMM D, YYYY",
        ("LLL", false) => "MMMM D, YYYY h:mm A",
        ("LLLL", false) => "dddd, MMMM D, YYYY h:mm A",
        ("l", false) => "M/D/YYYY",
        ("ll", false) => "MMM D, YYYY",
        ("lll", false) => "MMM D, YYYY h:mm A",
        ("llll", false) => "ddd, MMM D, YYYY h:mm A",
        ("LTS", true) => "HH:mm:ss",
        ("LT", true) => "HH:mm",
        ("L", true) => "DD/MM/YYYY",
        ("LL", true) => "D MMMM YYYY",
        ("LLL", true) => "D MMMM YYYY HH:mm",
        ("LLLL", true) => "dddd, D MMMM YYYY HH:mm",
        ("l", true) => "D/M/YYYY",
        ("ll", true) => "D MMM YYYY",
        ("lll", true) => "D MMM YYYY HH:mm",
        ("llll", true) => "ddd, D MMM YYYY HH:mm",
        _ => return None,
    })
}

/// One character of the expanded format and where it came from: a span of
/// the pattern, and whether it was produced by a long-format expansion.
#[derive(Clone, Copy)]
struct Src {
    c: char,
    start: usize,
    end: usize,
    expanded: bool,
}

/// `expandFormat`: substitute long-format tokens outside brackets. The
/// substitutions contain no further long-format tokens, so one pass is
/// what moment's repeated passes amount to.
fn expand(p: &str, locale: Locale) -> Vec<Src> {
    let cs: Vec<(usize, char)> = p.char_indices().collect();
    let chars: Vec<char> = cs.iter().map(|x| x.1).collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { p.len() };
    let plain = |i: usize| Src { c: chars[i], start: cs[i].0, end: end_of(i + 1), expanded: false };
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(e) = bracket(&chars, i) {
            out.extend((i..e).map(plain));
            i = e;
            continue;
        }
        let esc = chars[i] == '\\';
        let s = if esc { i + 1 } else { i };
        let at = |k: usize| chars.get(s + k).copied();
        let len = if at(0) == Some('L') {
            if at(1) == Some('T') { if at(2) == Some('S') { 3 } else { 2 } } else { (0..4).take_while(|&k| at(k) == Some('L')).count() }
        } else if at(0) == Some('l') {
            (0..4).take_while(|&k| at(k) == Some('l')).count()
        } else {
            0
        };
        if len == 0 {
            out.push(plain(i));
            i += 1;
            continue;
        }
        let e = s + len;
        let key: String = chars[s..e].iter().collect();
        match (esc, long_format(&key, locale)) {
            (false, Some(f)) => {
                let (start, end) = (cs[i].0, end_of(e));
                out.extend(f.chars().map(|c| Src { c, start, end, expanded: true }));
            }
            _ => out.extend((i..e).map(plain)),
        }
        i = e;
    }
    out
}

/// A piece of the expanded format and what it prints.
struct Piece {
    start: usize,
    end: usize,
    expanded: bool,
    kind: TokenKind,
}

fn moment_pieces(p: &str, locale: Locale) -> Result<Vec<Piece>, PatternError> {
    let src = if p.is_empty() { expand(DEFAULT_FORMAT, locale) } else { expand(p, locale) };
    let chars: Vec<char> = src.iter().map(|s| s.c).collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut any = false;
    while i < chars.len() {
        let len = if let Some(e) = bracket(&chars, i) {
            Some(e - i)
        } else if chars[i] == '\\' && chars.get(i + 1) == Some(&'e') {
            Some(2)
        } else if chars[i] == '\\' {
            match moment_group(&chars, i + 1) {
                Some(n) => Some(n + 1),
                None => Some(1),
            }
        } else {
            moment_group(&chars, i)
        };
        let Some(len) = len else {
            // A line terminator outside brackets is not matched: dropped.
            let s = src[i];
            out.push(Piece {
                start: s.start,
                end: s.end,
                expanded: s.expanded,
                kind: TokenKind::Quirk { text: String::new(), note: "moment drops line breaks outside brackets" },
            });
            i += 1;
            continue;
        };
        any = true;
        let tok: String = chars[i..i + len].iter().collect();
        let kind = match moment_token(&tok) {
            Some(k) => k,
            None => {
                // removeFormattingTokens
                let has_bracket = tok.chars().zip(tok.chars().skip(1)).any(|(a, _)| a == '[');
                let t = if has_bracket {
                    let t = tok.strip_prefix('[').unwrap_or(&tok);
                    String::from(t.strip_suffix(']').unwrap_or(t))
                } else {
                    tok.replace('\\', "")
                };
                if tok == "w|" || tok == "W|" {
                    TokenKind::Quirk { text: t, note: "moment's token pattern w[o|w]? also takes '|': the pair prints as typed" }
                } else {
                    TokenKind::Literal(t)
                }
            }
        };
        let span = &src[i..i + len];
        let start = span.iter().map(|s| s.start).min().unwrap_or(0);
        let end = span.iter().map(|s| s.end).max().unwrap_or(0);
        out.push(Piece { start, end, expanded: span.iter().any(|s| s.expanded), kind });
        i += len;
    }
    if !any && !chars.is_empty() {
        return Err(PatternError {
            dialect: Dialect::Moment,
            at: 0,
            message: String::from("moment throws a TypeError: the pattern has nothing but line breaks, which its token pattern does not match"),
        });
    }
    Ok(out)
}

// ------------------------------------------------------------------- dayjs

fn dayjs_token(t: &str) -> Option<Spec> {
    use NumField::*;
    Some(match t {
        "YY" => two(Year),
        "YYYY" => num(Year, 4),
        "M" => num(Month, 1),
        "MM" => num(Month, 2),
        "MMM" => text(TextField::Month, Width::Abbreviated, Case::AsIs),
        "MMMM" => text(TextField::Month, Width::Wide, Case::AsIs),
        "D" => num(DayOfMonth, 1),
        "DD" => num(DayOfMonth, 2),
        "d" => num(Weekday0, 1),
        "dd" => text(TextField::Weekday, Width::Short, Case::AsIs),
        "ddd" => text(TextField::Weekday, Width::Abbreviated, Case::AsIs),
        "dddd" => text(TextField::Weekday, Width::Wide, Case::AsIs),
        "H" => num(Hour23, 1),
        "HH" => num(Hour23, 2),
        "h" => num(Hour12, 1),
        "hh" => num(Hour12, 2),
        "a" => text(TextField::AmPm, Width::Abbreviated, Case::Lower),
        "A" => text(TextField::AmPm, Width::Abbreviated, Case::AsIs),
        "m" => num(Minute, 1),
        "mm" => num(Minute, 2),
        "s" => num(Second, 1),
        "ss" => num(Second, 2),
        "SSS" => Spec::Fraction { digits: 3, precision: 3 },
        "Z" => Spec::Offset(OffsetStyle::Quarter { colon: true }),
        "ZZ" => Spec::Offset(OffsetStyle::Quarter { colon: false }),
        _ => return None,
    })
}

/// `REGEX_FORMAT` at `i`: (length, bracket content or token).
fn dayjs_match(cs: &[char], i: usize) -> Option<(usize, Result<String, Spec>)> {
    let c = cs[i];
    if c == '[' {
        // \[([^\]]+)]
        let mut j = i + 1;
        while j < cs.len() && cs[j] != ']' {
            j += 1;
        }
        if j < cs.len() && j > i + 1 {
            return Some((j + 1 - i, Ok(cs[i + 1..j].iter().collect())));
        }
        return None;
    }
    let run = |c: char, max: usize| (0..max).take_while(|&k| cs.get(i + k) == Some(&c)).count();
    let len = match c {
        'Y' => match run('Y', 4) {
            4 => 4,
            2 | 3 => 2,
            _ => 0,
        },
        'M' | 'd' => run(c, 4),
        'D' | 'H' | 'h' | 'm' | 's' | 'Z' => run(c, 2),
        'a' | 'A' => 1,
        'S' if run('S', 3) == 3 => 3,
        _ => 0,
    };
    if len == 0 {
        return None;
    }
    let t: String = cs[i..i + len].iter().collect();
    Some((len, Err(dayjs_token(&t).unwrap())))
}

fn dayjs_tokens(p: &str) -> Vec<Token> {
    let pat = if p.is_empty() { DEFAULT_FORMAT } else { p };
    let cs: Vec<(usize, char)> = pat.char_indices().collect();
    let chars: Vec<char> = cs.iter().map(|x| x.1).collect();
    let end_of = |i: usize| if i < cs.len() { cs[i].0 } else { pat.len() };
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (len, kind) = match dayjs_match(&chars, i) {
            Some((n, Ok(s))) => (n, TokenKind::Literal(s)),
            Some((n, Err(spec))) => (n, TokenKind::Field(spec)),
            None => (1, TokenKind::Literal(String::from(chars[i]))),
        };
        let (start, end) = if p.is_empty() { (0, 0) } else { (cs[i].0, end_of(i + len)) };
        let text = String::from(&pat[cs[i].0..end_of(i + len)]);
        push(&mut out, Token { start, end, text, kind });
        i += len;
    }
    if p.is_empty() {
        // The default format, as one composite token for the empty pattern.
        return vec![composite(&out, 0, 0, String::new())];
    }
    out
}

fn composite(toks: &[Token], start: usize, end: usize, text: String) -> Token {
    let mut parts = Vec::new();
    for t in toks {
        match &t.kind {
            TokenKind::Literal(s) | TokenKind::Quirk { text: s, .. } => {
                if !s.is_empty() {
                    parts.push(Spec::Literal(s.clone()));
                }
            }
            TokenKind::Field(s) => parts.push(s.clone()),
            TokenKind::Composite(v) => parts.extend(v.iter().cloned()),
            _ => {}
        }
    }
    Token { start, end, text, kind: TokenKind::Composite(parts) }
}

/// Append, merging adjacent literals.
fn push(out: &mut Vec<Token>, t: Token) {
    if let (TokenKind::Literal(s), Some(last)) = (&t.kind, out.last_mut()) {
        if let TokenKind::Literal(prev) = &mut last.kind {
            if last.end == t.start {
                prev.push_str(s);
                last.end = t.end;
                last.text.push_str(&t.text);
                return;
            }
        }
    }
    out.push(t);
}

pub(crate) fn tokens(d: Dialect, p: &str, locale: Locale) -> Result<Vec<Token>, PatternError> {
    if d == Dialect::Dayjs {
        return Ok(dayjs_tokens(p));
    }
    let pieces = moment_pieces(p, locale)?;
    if p.is_empty() {
        let toks: Vec<Token> = pieces.into_iter().map(|pc| Token { start: 0, end: 0, text: String::new(), kind: pc.kind }).collect();
        return Ok(vec![composite(&toks, 0, 0, String::new())]);
    }
    // Pieces from a long-format expansion (and pieces that straddle one,
    // such as `dddd` from `dLLLL`) become one composite token per span.
    let mut groups: Vec<(usize, usize, bool, Vec<Token>)> = Vec::new();
    for pc in pieces {
        let tok = Token { start: pc.start, end: pc.end, text: String::from(&p[pc.start..pc.end]), kind: pc.kind };
        match groups.last_mut() {
            Some(g) if pc.start < g.1 => {
                g.1 = g.1.max(pc.end);
                g.2 = true;
                g.3.push(tok);
            }
            _ => groups.push((pc.start, pc.end, pc.expanded, vec![tok])),
        }
    }
    let mut out: Vec<Token> = Vec::new();
    for (s, e, composed, mut toks) in groups {
        if composed {
            out.push(composite(&toks, s, e, String::from(&p[s..e])));
        } else {
            push(&mut out, toks.pop().unwrap());
        }
    }
    Ok(out)
}
