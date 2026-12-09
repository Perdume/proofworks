//! Cross-dialect translation.
//!
//! Every source token is matched with the target dialect's shortest token
//! that prints the same text: first by [`Spec::canonical`] equality, then
//! by rendering both at a fixed sample of instants (every month, weekday
//! and hour, year ends, half-hour offsets, DST in both hemispheres) in the
//! requested locale. The finished pattern is rendered in both dialects at
//! the same sample and reported as verified only when every output agrees.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::civil::{Instant, Moment};
use crate::spec::{Case, Sign, Spec};
use crate::tz::Zone;
use crate::{Dialect, Family, Locale, PatternError, RenderError, Token, TokenKind, dotnet_local, render_moment, tokens_in};

/// A source token without an equivalent in the target dialect. It is copied
/// into the translation as a quoted literal of its source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untranslatable {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub reason: String,
}

/// Result of [`translate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation {
    pub pattern: String,
    pub untranslatable: Vec<Untranslatable>,
    /// Both dialects print the same text for every sample instant (always
    /// false when a token is untranslatable).
    pub verified: bool,
}

/// Sample instants (seconds, nanoseconds, zone) the equivalence check and
/// the final verification render.
fn samples() -> Vec<(Instant, Zone)> {
    const ZONES: [&str; 9] =
        ["UTC", "America/New_York", "Asia/Kolkata", "America/St_Johns", "Europe/London", "Australia/Sydney", "Asia/Seoul", "Pacific/Chatham", "Europe/Dublin"];
    let mut out = Vec::new();
    let fixed: [(i64, u32, &str); 16] = [
        (1767013509, 123456789, "UTC"),              // 2025-12-29T13:05:09Z Mon, ISO week 2026-W01
        (1735484400, 0, "America/New_York"),         // 2024-12-29T15:00Z Sun
        (1609545599, 999000000, "Asia/Kolkata"),     // 2021-01-01T23:59:59.999Z
        (1709208000, 0, "America/St_Johns"),         // 2024-02-29T12:00Z
        (1672531200, 0, "Europe/London"),            // 2023-01-01T00:00Z
        (1798804800, 0, "Australia/Sydney"),         // 2027-01-01T12:00Z
        (1262541600, 0, "Asia/Seoul"),               // 2010-01-03T18:00Z
        (253402300799, 999999999, "UTC"),            // 9999-12-31T23:59:59.999999999Z
        (-11670965513, 6000000, "America/New_York"), // 1600-02-29T09:08:07.006Z, LMT -4:56:02
        (1230508800, 0, "Asia/Kolkata"),             // 2008-12-29T00:00Z
        (946684799, 1, "America/St_Johns"),          // 1999-12-31T23:59:59.000000001Z
        (0, 0, "Europe/London"),                     // 1970-01-01T00:00Z
        (1756635072, 10000000, "Australia/Sydney"),  // 2025-08-31T10:11:12.01Z
        (1757260800, 250000000, "Asia/Seoul"),       // 2025-09-07T16:00:00.25Z
        (1767182400, 0, "Pacific/Chatham"),          // 2025-12-31T12:00Z, 2026-01-01T01:45+13:45
        (1751587200, 0, "Europe/Dublin"),            // 2025-07-04T00:00Z, IST (negative DST)
    ];
    for &(s, n, z) in fixed.iter() {
        out.push((Instant::new(s, n), Zone::builtin(z).unwrap()));
    }
    // Every hour of the day, month and weekday, at varied minutes, seconds
    // and fractions, in every sample zone.
    let base = 1704067200; // 2024-01-01T00:00Z
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for i in 0..96i64 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let secs = base + i * (33 * 86_400 + 3_600 + 61) + (x % 3_600) as i64;
        let nanos = (x >> 20) as u32 % 1_000_000_000;
        out.push((Instant::new(secs, nanos), Zone::builtin(ZONES[i as usize % ZONES.len()]).unwrap()));
    }
    out
}

/// moment tokens, most familiar first.
const MOMENT: &[&str] = &[
    "YYYY",
    "YY",
    "Y",
    "YYYYY",
    "YYYYYY",
    "MM",
    "M",
    "MMMM",
    "MMM",
    "Mo",
    "DD",
    "D",
    "Do",
    "DDDD",
    "DDD",
    "DDDo",
    "dddd",
    "ddd",
    "dd",
    "d",
    "do",
    "E",
    "e",
    "HH",
    "H",
    "hh",
    "h",
    "kk",
    "k",
    "mm",
    "m",
    "ss",
    "s",
    "SSS",
    "S",
    "SS",
    "SSSS",
    "SSSSS",
    "SSSSSS",
    "SSSSSSS",
    "SSSSSSSS",
    "SSSSSSSSS",
    "A",
    "a",
    "Z",
    "ZZ",
    "X",
    "x",
    "Q",
    "Qo",
    "WW",
    "W",
    "Wo",
    "GGGG",
    "GG",
    "GGGGG",
    "ww",
    "w",
    "wo",
    "gggg",
    "gg",
    "ggggg",
    "yyyy",
    "yy",
    "y",
    "yyy",
    "yo",
    "N",
    "NNNN",
    "LTS",
    "LT",
    "L",
    "LL",
    "LLL",
    "LLLL",
    "l",
    "ll",
    "lll",
    "llll",
];

/// Day.js tokens (no plugins).
const DAYJS: &[&str] =
    &["YYYY", "YY", "MM", "M", "MMMM", "MMM", "DD", "D", "dddd", "ddd", "dd", "d", "HH", "H", "hh", "h", "mm", "m", "ss", "s", "SSS", "A", "a", "Z", "ZZ"];

/// Go reference elements (fractions are added by `candidates`).
const GO: &[&str] = &[
    "2006",
    "06",
    "01",
    "1",
    "January",
    "Jan",
    "02",
    "2",
    "_2",
    "Monday",
    "Mon",
    "15",
    "03",
    "3",
    "04",
    "4",
    "05",
    "5",
    "PM",
    "pm",
    "MST",
    "Z07:00",
    "-07:00",
    "Z0700",
    "-0700",
    "Z07",
    "-07",
    "Z07:00:00",
    "-07:00:00",
    "Z070000",
    "-070000",
    "002",
    "__2",
];

/// PostgreSQL keywords tried before the rest of the table.
const PG_FIRST: &[&str] = &["YYYY", "MM", "DD", "HH24", "HH12", "MI", "SS", "MS", "US", "Month", "Mon", "Day", "Dy", "AM", "TZ", "OF", "TZH", "TZM"];

/// .NET custom format runs (one-letter runs are written `%c` alone).
const DOTNET: &[&str] = &[
    "yyyy", "yy", "y", "yyy", "yyyyy", "MM", "M", "MMMM", "MMM", "dd", "d", "dddd", "ddd", "HH", "H", "hh", "h", "mm", "m", "ss", "s", "fff", "f", "ff",
    "ffff", "fffff", "ffffff", "fffffff", "FFF", "F", "FF", "FFFF", "FFFFF", "FFFFFF", "FFFFFFF", "tt", "t", "zzz", "zz", "z", "K", "g",
];

/// Candidates of several tokens, read as one composite.
const MULTI: &[(Dialect, &str)] = &[(Dialect::PhpDate, "jS"), (Dialect::Postgres, "TZH:TZM"), (Dialect::Postgres, "TZHTZM")];

/// The text to tokenize for a piece of a pattern: a .NET format of one
/// character is a standard format, so a lone field letter is read as `%c`.
fn probe(d: Dialect, piece: &str) -> String {
    if d == Dialect::Dotnet && piece.chars().count() == 1 { format!("%{piece}") } else { String::from(piece) }
}

/// What a sequence of tokens prints, as specs with adjacent literals merged.
fn flat_tokens(toks: &[Token]) -> Vec<Spec> {
    let mut out = Vec::new();
    for t in toks {
        match &t.kind {
            TokenKind::Literal(s) => add_spec(&mut out, Spec::Literal(s.clone())),
            TokenKind::Field(s) => add_spec(&mut out, s.clone()),
            TokenKind::Composite(v) => v.iter().for_each(|s| add_spec(&mut out, s.clone())),
            // A quirk is kept apart from the literals around it.
            TokenKind::Quirk { text, .. } => out.push(Spec::Literal(format!("\u{1}{text}"))),
            TokenKind::PadNext(_) | TokenKind::Optional => out.push(Spec::Literal(format!("\u{2}{}", t.text))),
        }
    }
    out
}

fn add_spec(out: &mut Vec<Spec>, s: Spec) {
    if let Spec::Literal(t) = &s {
        if t.is_empty() {
            return;
        }
        if let Some(Spec::Literal(prev)) = out.last_mut() {
            if !prev.starts_with(['\u{1}', '\u{2}']) {
                prev.push_str(t);
                return;
            }
        }
    }
    out.push(s);
}

/// The specs a piece of a pattern prints, or None when the dialect rejects it.
fn flat(d: Dialect, piece: &str, locale: Locale) -> Option<Vec<Spec>> {
    tokens_in(d, &probe(d, piece), locale).ok().map(|t| flat_tokens(&t))
}

/// `b` written right after `a` keeps both meanings (`D` then `DD` would
/// read as `DDD`, Go `1` then `5` as `15`).
fn joins(d: Dialect, a: &str, b: &str, locale: Locale) -> bool {
    let (Some(x), Some(y), Some(both)) = (flat(d, a, locale), flat(d, b, locale), flat(d, &format!("{a}{b}"), locale)) else { return false };
    let mut sep = x;
    for s in y {
        add_spec(&mut sep, s);
    }
    sep == both
}

/// Text that prints nothing and separates two tokens, where the dialect has it.
fn empty_separator(d: Dialect) -> Option<&'static str> {
    match d {
        Dialect::Moment => Some("[]"),
        Dialect::Postgres => Some("\"\""),
        Dialect::Dotnet => Some("''"),
        _ => None,
    }
}

/// `n` then the suffix of `n` (PHP `jS`, MySQL `%D`, PostgreSQL `FMDDth`)
/// is the English ordinal of `n` (moment `Do`).
fn fuse_ordinal(a: &Spec, b: &Spec) -> Option<Spec> {
    match (a, b) {
        (Spec::Num { field, min: 1, two_digits: false, sign: Sign::Normal, .. }, Spec::OrdinalSuffix(f, Case::AsIs)) if field == f => Some(Spec::Ordinal(*f)),
        _ => None,
    }
}

fn fuse_parts(parts: &[Spec]) -> Vec<Spec> {
    let mut out: Vec<Spec> = Vec::new();
    for p in parts {
        if let Some(f) = out.last().and_then(|l| fuse_ordinal(l, p)) {
            out.pop();
            out.push(f);
        } else {
            out.push(p.clone());
        }
    }
    out
}

/// Source tokens with ordinals fused (see [`fuse_ordinal`]).
fn fuse_ordinals(toks: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for mut t in toks {
        if let TokenKind::Composite(parts) = &t.kind {
            let fused = fuse_parts(parts);
            if fused.len() != parts.len() {
                t.kind = match fused.as_slice() {
                    [one] => TokenKind::Field(one.clone()),
                    _ => TokenKind::Composite(fused),
                };
            }
        }
        if let (Some(prev), TokenKind::Field(b)) = (out.last_mut(), &t.kind) {
            if let TokenKind::Field(a) = &prev.kind {
                if let (Some(f), true) = (fuse_ordinal(a, b), prev.end == t.start) {
                    prev.kind = TokenKind::Field(f);
                    prev.end = t.end;
                    prev.text.push_str(&t.text);
                    continue;
                }
            }
        }
        out.push(t);
    }
    out
}

fn renders_equal(a: &Spec, b: &Spec, locale: Locale, samples: &[(Instant, Zone)]) -> bool {
    samples.iter().all(|(t, z)| {
        let m = Moment::new(*t, z);
        a.render(&m, locale) == b.render(&m, locale)
    })
}

/// `strict`: the same canonical meaning; otherwise the same output at every
/// sample instant.
fn equivalent(a: &Spec, b: &Spec, locale: Locale, samples: &[(Instant, Zone)], strict: bool) -> bool {
    if matches!(a, Spec::Literal(_)) || matches!(b, Spec::Literal(_)) {
        return false;
    }
    let (ca, cb) = (a.canonical(), b.canonical());
    // Zone names come from per-library tables that agree in most zones and
    // differ in some (java.time LHDT, tzdata +11): only the same table counts.
    if strict || matches!(ca, Spec::Zone(..)) || matches!(cb, Spec::Zone(..)) { ca == cb } else { renders_equal(&ca, &cb, locale, samples) }
}

/// Candidate tokens of a dialect, shortest and most familiar first.
fn candidates(d: Dialect, locale: Locale) -> Vec<(String, TokenKind)> {
    let mut texts: Vec<String> = Vec::new();
    match d.family() {
        Family::Ldml => {
            const LETTERS: &str = "yMdHmsSEahKkLcexXZzOGQqwWYuDFgABbVvnNrUlIiRtT";
            // Common widths first (yyyy before y, MM before M).
            for n in [4, 3, 2, 1, 5, 6] {
                for c in LETTERS.chars() {
                    texts.push(core::iter::repeat_n(c, n).collect());
                }
            }
            for n in 7..=9 {
                texts.push(core::iter::repeat_n('S', n).collect());
            }
            if d == Dialect::DateFns {
                for c in "dyMQqLwIDecihHKkms".chars() {
                    texts.push(format!("{c}o"));
                }
                for p in ["P", "PP", "PPP", "PPPP", "p", "pp", "ppp", "pppp", "Pp", "PPpp", "PPPppp", "PPPPpppp"] {
                    texts.push(String::from(p));
                }
            }
        }
        Family::Strftime => {
            const CONVS: &str = "YmdHMSjaAbBpPIlkeyCzZsuwUWVGgcDFTRrxXhfLNv";
            for f in ["", "-", "_", "0", "^", "#"] {
                for c in CONVS.chars() {
                    texts.push(format!("%{f}{c}"));
                }
            }
            for s in ["%:z", "%::z", "%:::z", "%1N", "%2N", "%3N", "%4N", "%5N", "%6N", "%7N", "%8N", "%1Y", "%4Y"] {
                texts.push(String::from(s));
            }
        }
        Family::Moment => {
            let list: &[&str] = if d == Dialect::Dayjs { DAYJS } else { MOMENT };
            texts.extend(list.iter().map(|t| String::from(*t)));
        }
        Family::Go => {
            texts.extend(GO.iter().map(|t| String::from(*t)));
            for n in 1..=9 {
                for (sep, digit) in [('.', "0"), (',', "0"), ('.', "9"), (',', "9")] {
                    texts.push(format!("{sep}{}", digit.repeat(n)));
                }
            }
        }
        Family::PhpDate => texts.extend("YymnMFdjDlHGhgisvuAaPOpeTZUNwzWoStLxXBIcr".chars().map(String::from)),
        Family::Postgres => {
            let kws = crate::pgchar::KEYWORDS.iter().filter(|k| !k.eq_ignore_ascii_case("FX"));
            for k in PG_FIRST.iter().copied().chain(kws.clone().copied()) {
                texts.push(String::from(k));
                texts.push(format!("FM{k}"));
            }
            for k in kws {
                for th in ["th", "TH"] {
                    texts.push(format!("FM{k}{th}"));
                    texts.push(format!("{k}{th}"));
                }
            }
        }
        Family::Mysql => {
            texts.extend("YymcMbdeDWaHkhlisfpTrjwUuVvXxIS".chars().map(|c| format!("%{c}")));
        }
        Family::Dotnet => {
            texts.extend(DOTNET.iter().map(|t| String::from(*t)));
            for n in 1..=7 {
                texts.push(format!(".{}", "F".repeat(n)));
            }
        }
    }
    texts.extend(MULTI.iter().filter(|(x, _)| *x == d).map(|(_, t)| String::from(*t)));
    let mut out: Vec<(String, TokenKind)> = Vec::new();
    for t in texts {
        let Ok(toks) = tokens_in(d, &probe(d, &t), locale) else { continue };
        let kind = match toks.as_slice() {
            [one] if matches!(one.kind, TokenKind::Field(_) | TokenKind::Composite(_)) => one.kind.clone(),
            // PHP `jS`: the day and its suffix, two letters.
            [_, _, ..] if MULTI.contains(&(d, t.as_str())) => TokenKind::Composite(flat_tokens(&toks)),
            _ => continue,
        };
        if !out.iter().any(|(_, k)| *k == kind) {
            out.push((t, kind));
        }
    }
    // java.time pads with `p`: `ppd` is the day of month padded with spaces.
    if d == Dialect::Java {
        for c in "dHhKkmsMD".chars() {
            let t = format!("pp{c}");
            if let Ok(toks) = tokens_in(d, &t, locale) {
                if let [_, crate::Token { kind: TokenKind::Field(Spec::Num { field, sign, .. }), .. }] = toks.as_slice() {
                    let s = Spec::Num { field: *field, min: 2, pad: Some(crate::spec::Pad::Space), two_digits: false, sign: *sign };
                    out.push((t, TokenKind::Field(s)));
                }
            }
        }
    }
    out
}

/// An untranslatable token, copied as one literal so the result shows it.
fn quoted_whole(d: Dialect, text: &str) -> String {
    match d.family() {
        Family::Strftime => text.replace('%', "%%"),
        Family::Ldml => format!("'{}'", text.replace('\'', "''")),
        // Go has no quoting: the text is copied as it is.
        _ => literal(d, text).unwrap_or_else(|_| String::from(text)),
    }
}

/// Quote the runs of `s` that hold a `special` character with `open` and
/// `close`, escaping inside with `esc`; copy the rest.
fn quote_runs(s: &str, special: impl Fn(char) -> bool, open: &str, close: &str, esc: impl Fn(char) -> Option<&'static str>) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |out: &mut String, run: &mut String| {
        if !run.is_empty() {
            out.push_str(open);
            out.push_str(run);
            out.push_str(close);
            run.clear();
        }
    };
    for c in s.chars() {
        if special(c) {
            match esc(c) {
                Some(e) => run.push_str(e),
                None => run.push(c),
            }
        } else {
            flush(&mut out, &mut run);
            out.push(c);
        }
    }
    flush(&mut out, &mut run);
    out
}

/// Literal text in the target dialect's syntax, or why the dialect cannot
/// print it (date-fns drops line breaks, Go has no escape).
fn literal(d: Dialect, s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    let line_break = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    match d.family() {
        Family::Strftime => Ok(s.replace('%', "%%")),
        Family::Ldml => {
            if d == Dialect::DateFns && s.chars().any(line_break) {
                return Err(format!("{d} cannot print line breaks"));
            }
            let special = |c: char| c.is_ascii_alphabetic() || (d == Dialect::Java && matches!(c, '[' | ']' | '{' | '}' | '#'));
            let mut out = String::new();
            let mut run = String::new();
            let flush = |out: &mut String, run: &mut String| {
                if !run.is_empty() {
                    out.push('\'');
                    out.push_str(run);
                    out.push('\'');
                    run.clear();
                }
            };
            for c in s.chars() {
                if c == '\'' {
                    flush(&mut out, &mut run);
                    out.push_str("''");
                } else if special(c) {
                    run.push(c);
                } else {
                    flush(&mut out, &mut run);
                    out.push(c);
                }
            }
            flush(&mut out, &mut run);
            Ok(out)
        }
        Family::Moment if d == Dialect::Dayjs => {
            // A bracket holds at least one character and no `]`; Day.js
            // copies every character its tokens do not match.
            let mut out = String::new();
            for (i, run) in s.split(']').enumerate() {
                if i > 0 {
                    out.push(']');
                }
                out.push_str(&quote_runs(run, |c| c.is_ascii_alphabetic() || c == '[', "[", "]", |_| None));
            }
            Ok(out)
        }
        Family::Moment => {
            // A bracket runs to the last `]` before the next `[`; outside
            // brackets `\[` prints `[`, backslashes vanish and so do line
            // breaks.
            let special = |c: char| c.is_ascii_alphabetic() || matches!(c, '\\' | ']') || line_break(c);
            let mut out = String::new();
            for (i, run) in s.split('[').enumerate() {
                if i > 0 {
                    out.push_str("\\[");
                }
                out.push_str(&quote_runs(run, special, "[", "]", |_| None));
            }
            Ok(out)
        }
        Family::Go => {
            let toks = tokens_in(d, s, Locale::En).map_err(|e| e.message)?;
            match toks.iter().find(|t| !matches!(t.kind, TokenKind::Literal(_))) {
                None => Ok(String::from(s)),
                Some(t) => Err(format!("Go has no escape and reads {:?} in the text as a reference element", t.text)),
            }
        }
        Family::PhpDate => {
            let mut out = String::new();
            for c in s.chars() {
                if c == '\\' || crate::phpdate::letter(c).is_some() {
                    out.push('\\');
                }
                out.push(c);
            }
            Ok(out)
        }
        Family::Postgres => Ok(quote_runs(
            s,
            |c| c.is_ascii_alphabetic() || c == '"' || c == '\\',
            "\"",
            "\"",
            |c| match c {
                '"' => Some("\\\""),
                '\\' => Some("\\\\"),
                _ => None,
            },
        )),
        Family::Mysql => Ok(s.replace('%', "%%")),
        Family::Dotnet => Ok(quote_runs(
            s,
            |c| c.is_ascii_alphabetic() || matches!(c, '%' | '\\' | '\'' | '"'),
            "'",
            "'",
            |c| match c {
                '\'' => Some("\\'"),
                '\\' => Some("\\\\"),
                _ => None,
            },
        )),
    }
}

/// The last letter of an LDML pattern piece outside quotes (adjacent runs
/// of one letter would merge into one field).
fn last_field_letter(piece: &str) -> Option<char> {
    let c = piece.chars().last()?;
    if c.is_ascii_alphabetic() { Some(c) } else { None }
}

/// Translate `pattern` from one dialect to another for `locale` (names and
/// week rules differ between locales, so a translation can hold in en-GB and
/// not in en-US).
pub fn translate(from: Dialect, to: Dialect, src: &str, locale: Locale) -> Result<Translation, PatternError> {
    let toks = fuse_ordinals(tokens_in(from, src, locale)?);
    let samples = samples();
    let cands = candidates(to, locale);
    let find = |s: &Spec| -> Option<String> {
        if matches!(s, Spec::Literal(_)) {
            return None;
        }
        [true, false]
            .into_iter()
            .find_map(|strict| {
                cands.iter().find(|(_, k)| matches!(k, TokenKind::Field(t) if equivalent(s, t, locale, &samples, strict))).map(|(t, _)| t.clone())
            })
            .or_else(|| {
                // A field the target writes as several (PHP `jS`, PostgreSQL
                // `FMDDth` for moment `Do`).
                cands
                    .iter()
                    .find(|(_, k)| match k {
                        TokenKind::Composite(q) => samples.iter().all(|(t, z)| {
                            let m = Moment::new(*t, z);
                            s.render(&m, locale) == q.iter().map(|p| p.render(&m, locale)).collect::<String>()
                        }),
                        _ => false,
                    })
                    .map(|(t, _)| t.clone())
            })
    };
    let find_composite = |parts: &[Spec]| -> Option<String> {
        cands
            .iter()
            .find(|(_, k)| match k {
                TokenKind::Composite(q) => {
                    q.len() == parts.len()
                        && q.iter().zip(parts).all(|(a, b)| match (a, b) {
                            (Spec::Literal(x), Spec::Literal(y)) => x == y,
                            _ => equivalent(a, b, locale, &samples, false),
                        })
                }
                _ => false,
            })
            .map(|(t, _)| t.clone())
    };
    // Go writes a fraction together with the '.' or ',' before it: take that
    // separator off the text written so far.
    let go_fraction = |s: &Spec, before: &mut Vec<String>| -> Option<String> {
        if to.family() != Family::Go || !matches!(s, Spec::Fraction { .. } | Spec::FractionTrimmed { separator: None, .. }) {
            return None;
        }
        let last = before.last_mut()?;
        let sep = last.chars().last().filter(|c| matches!(c, '.' | ','))?;
        let want: Vec<Spec> = match s {
            Spec::FractionTrimmed { digits, .. } => alloc::vec![Spec::FractionTrimmed { digits: *digits, separator: Some(sep) }],
            _ => alloc::vec![Spec::Literal(String::from(sep)), s.clone()],
        };
        let hit = cands.iter().find(|(_, k)| match (k, want.as_slice()) {
            (TokenKind::Field(f), [w]) => f == w,
            (TokenKind::Composite(q), [Spec::Literal(l), w]) => {
                q.len() == 2 && q[0] == Spec::Literal(l.clone()) && equivalent(&q[1], w, locale, &samples, false)
            }
            _ => false,
        })?;
        last.pop();
        if last.is_empty() {
            before.pop();
        }
        Some(hit.0.clone())
    };
    let new_family = !matches!(to.family(), Family::Ldml | Family::Strftime);
    let mut pieces: Vec<String> = Vec::new();
    let mut bad: Vec<Untranslatable> = Vec::new();
    let push = |pieces: &mut Vec<String>, bad: &mut Vec<Untranslatable>, piece: String, tok: &Token| {
        if piece.is_empty() {
            return;
        }
        if to.family() == Family::Ldml {
            if let (Some(prev), Some(first)) = (pieces.last().and_then(|p| last_field_letter(p)), piece.chars().next()) {
                if prev == first {
                    bad.push(Untranslatable {
                        start: tok.start,
                        end: tok.end,
                        text: tok.text.clone(),
                        reason: format!("{to} would read it together with the field before it ({prev} runs merge)"),
                    });
                    pieces.push(quoted_whole(to, &tok.text));
                    return;
                }
            }
        }
        if new_family {
            if let Some(prev) = pieces.last() {
                if !joins(to, prev, &piece, locale) {
                    match empty_separator(to) {
                        Some(sep) if joins(to, &format!("{prev}{sep}"), &piece, locale) => pieces.push(String::from(sep)),
                        _ => {
                            bad.push(Untranslatable {
                                start: tok.start,
                                end: tok.end,
                                text: tok.text.clone(),
                                reason: format!("{to} would read {piece:?} together with the {prev:?} before it"),
                            });
                            pieces.push(quoted_whole(to, &tok.text));
                            return;
                        }
                    }
                }
            }
        }
        pieces.push(piece);
    };
    for tok in &toks {
        let mark = |bad: &mut Vec<Untranslatable>, reason: String| {
            bad.push(Untranslatable { start: tok.start, end: tok.end, text: tok.text.clone(), reason });
        };
        match &tok.kind {
            TokenKind::Literal(s) => match literal(to, s) {
                Ok(l) if new_family => push(&mut pieces, &mut bad, l, tok),
                Ok(l) => pieces.push(l),
                Err(why) => mark(&mut bad, why),
            },
            TokenKind::Optional => {}
            TokenKind::PadNext(_) => {
                if to == Dialect::Java {
                    pieces.push(tok.text.clone());
                } else {
                    mark(&mut bad, format!("{to} has no pad modifier"));
                }
            }
            TokenKind::Quirk { note, .. } => {
                mark(&mut bad, format!("{from} quirk: {note}"));
                pieces.push(quoted_whole(to, &tok.text));
            }
            TokenKind::Field(s) => match find(s).or_else(|| go_fraction(s, &mut pieces)) {
                Some(t) => push(&mut pieces, &mut bad, t, tok),
                None => {
                    // Locale week fields are ISO weeks in en-GB: say so when
                    // that is what the source needs.
                    let gb = if locale == Locale::EnGb {
                        None
                    } else {
                        let gb_cands = candidates(to, Locale::EnGb);
                        gb_cands
                            .iter()
                            .find(|(_, k)| matches!(k, TokenKind::Field(t) if equivalent(s, t, Locale::EnGb, &samples, false)))
                            .map(|(t, _)| format!("; in en-GB {t} does"))
                    };
                    mark(&mut bad, format!("no {to} token prints the {}{}", s.describe(), gb.unwrap_or_default()));
                    pieces.push(quoted_whole(to, &tok.text));
                }
            },
            TokenKind::Composite(parts) => {
                if let Some(t) = find_composite(parts) {
                    push(&mut pieces, &mut bad, t, tok);
                    continue;
                }
                let mut sub = Vec::new();
                let mut missing = None;
                for p in parts {
                    match p {
                        Spec::Literal(s) => match literal(to, s) {
                            Ok(l) => sub.push(l),
                            Err(why) => missing = Some(why),
                        },
                        s => match find(s).or_else(|| go_fraction(s, &mut sub)) {
                            Some(t) => sub.push(t),
                            None => missing = Some(format!("no {to} token prints the {} inside {}", s.describe(), tok.text)),
                        },
                    }
                }
                match missing {
                    None => {
                        for s in sub {
                            push(&mut pieces, &mut bad, s, tok);
                        }
                    }
                    Some(why) => {
                        mark(&mut bad, why);
                        pieces.push(quoted_whole(to, &tok.text));
                    }
                }
            }
        }
    }
    // Merge adjacent quoted literals ('a''b' would read as a'b).
    let mut out = String::new();
    for p in pieces {
        if to.family() == Family::Ldml && out.ends_with('\'') && p.starts_with('\'') && !out.ends_with("''") && !p.starts_with("''") {
            out.pop();
            out.push_str(&p[1..]);
        } else {
            out.push_str(&p);
        }
    }
    // An empty pattern means the default format in moment and .NET, and a
    // .NET format of one character is a standard format.
    match (to, out.chars().count()) {
        (Dialect::Moment, 0) if !toks.is_empty() => out.push_str("[]"),
        (Dialect::Dotnet, 0) if !toks.is_empty() => out.push_str("''"),
        (Dialect::Dotnet, 1) => {
            let c = out.chars().next().unwrap_or(' ');
            out = if "dfFghHKmMstyz".contains(c) { format!("%{c}") } else { format!("\\{c}") };
        }
        _ => {}
    }
    let verified = bad.is_empty() && differs(from, src, to, &out, locale, &samples).is_none();
    Ok(Translation { pattern: out, untranslatable: bad, verified })
}

/// Render both patterns at each sample; the zone conversion is done once,
/// .NET's (whole-minute local mean time) when either side is .NET, so that
/// the patterns are compared on the same wall clock.
fn differs(from: Dialect, src: &str, to: Dialect, dst: &str, locale: Locale, samples: &[(Instant, Zone)]) -> Option<String> {
    for (t, z) in samples {
        let m = Moment::new(*t, z);
        let m = if from == Dialect::Dotnet || to == Dialect::Dotnet { dotnet_local(m, z) } else { m };
        let (a, b) = if (1583..=9999).contains(&m.year) {
            (render_moment(from, src, &m, locale), render_moment(to, dst, &m, locale))
        } else {
            (Err(RenderError::OutOfRange), Err(RenderError::OutOfRange))
        };
        if a != b {
            return Some(format!("{} in {}", t.to_rfc3339(), z.id()));
        }
    }
    None
}

/// Render the source and the translation at every sample instant; `None`
/// when they agree, else the first instant (RFC 3339) where they differ.
pub fn check(from: Dialect, src: &str, to: Dialect, dst: &str, locale: Locale) -> Option<String> {
    differs(from, src, to, dst, locale, &samples())
}
