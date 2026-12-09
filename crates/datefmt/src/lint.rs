//! Trap lint: patterns that parse but do not mean what they look like.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::civil::Instant;
use crate::spec::{NumField, Spec, TextField, Weeks};
use crate::tz::Zone;
use crate::{Dialect, Family, Locale, Token, TokenKind, render, tokens_in};

/// How bad a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Worth knowing: locale-dependent output, two-digit years, portability.
    Low,
    /// Likely surprising: 12-hour clock without AM/PM, padded fractions.
    Medium,
    /// Almost certainly a bug: week-based year as the year, day of year as
    /// the day, minutes as the month, a pattern the library rejects.
    High,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Severity> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

/// One lint finding. `start..end` is the byte range of the token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Kebab-case rule name, e.g. `week-year`.
    pub rule: &'static str,
    pub severity: Severity,
    pub start: usize,
    pub end: usize,
    pub message: String,
}

/// The instant the messages' examples use: Monday 2025-12-29 13:05:09.123456789
/// UTC, in ISO week 2026-W01 and US week 1 of 2026.
fn example(d: Dialect, p: &str, locale: Locale) -> String {
    // A .NET format of one character is a standard format; `%c` is the field.
    let p = if d == Dialect::Dotnet && p.chars().count() == 1 { format!("%{p}") } else { String::from(p) };
    render(d, &p, Instant::new(1767013509, 123456789), &Zone::utc(), locale).unwrap_or_default()
}

fn letter(t: &Token) -> Option<char> {
    match t.kind {
        TokenKind::Field(_) | TokenKind::Quirk { .. } => t.text.chars().find(|c| c.is_ascii_alphabetic()),
        _ => None,
    }
}

/// Lint `pattern` as `dialect` reads it, in locale `en`.
pub fn lint(dialect: Dialect, pattern: &str) -> Vec<Finding> {
    lint_in(dialect, pattern, Locale::En)
}

/// Lint `pattern` as `dialect` reads it in `locale`.
pub fn lint_in(dialect: Dialect, pattern: &str, locale: Locale) -> Vec<Finding> {
    let toks = match tokens_in(dialect, pattern, locale) {
        Ok(t) => t,
        Err(e) => {
            let end = pattern[e.at..].chars().next().map_or(e.at, |c| e.at + c.len_utf8());
            return alloc::vec![Finding {
                rule: "rejected",
                severity: Severity::High,
                start: e.at,
                end,
                message: format!("{} rejects the pattern: {}", dialect.reference(), e.message),
            }];
        }
    };
    let mut out = match dialect.family() {
        Family::Ldml => ldml(dialect, pattern, &toks, locale),
        Family::Strftime => strftime(dialect, &toks),
        _ => others(dialect, pattern, &toks, locale),
    };
    out.sort_by_key(|f| (f.start, core::cmp::Reverse(f.severity)));
    out
}

fn push(out: &mut Vec<Finding>, rule: &'static str, severity: Severity, t: &Token, message: String) {
    out.push(Finding { rule, severity, start: t.start, end: t.end, message });
}

fn ldml(d: Dialect, p: &str, toks: &[Token], locale: Locale) -> Vec<Finding> {
    let mut out = Vec::new();
    let has = |set: &str| toks.iter().any(|t| letter(t).is_some_and(|c| set.contains(c)));
    let numeric = |t: &Token| matches!(t.kind, TokenKind::Field(Spec::Num { .. }));
    let date_fields = has("yuUdDEcegGLQq") || toks.iter().any(|t| letter(t) == Some('M') && !numeric(t));
    let hour = has("HhKk");
    let marker = has("abB");
    let mut localized: Vec<&str> = Vec::new();
    let mut reasons: Vec<&str> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(c) = letter(t) else {
            if let TokenKind::Literal(s) = &t.kind {
                if s == "Z" && t.text.contains('\'') && hour {
                    push(
                        &mut out,
                        "literal-z",
                        Severity::High,
                        t,
                        String::from(
                            "'Z' is literal text: the output claims UTC whatever the zone is; print the offset instead (XXX prints Z for UTC and +09:00 elsewhere)",
                        ),
                    );
                }
            }
            if let TokenKind::PadNext(n) = t.kind {
                push(&mut out, "pad", Severity::Low, t, format!("pads the next field with spaces to {n} characters and throws when the value is wider"));
            }
            if let TokenKind::Composite(_) = t.kind {
                localized.push(t.text.as_str());
                reasons.push("long-format layouts");
            }
            continue;
        };
        let n = t.text.chars().filter(|x| *x == c).count();
        match (&t.kind, c) {
            (TokenKind::Quirk { note, .. }, _) => push(&mut out, "quirk", Severity::High, t, format!("{}: {note}", t.text)),
            (TokenKind::Field(Spec::Num { field: NumField::WeekYear(Weeks::Locale), .. }), 'Y') => {
                if has("w") {
                    push(&mut out, "week-year", Severity::Low, t, format!("{} is the week-based year of the w week number (locale week rules)", t.text));
                } else {
                    let ex = example(d, &t.text, locale);
                    push(
                        &mut out,
                        "week-year",
                        Severity::High,
                        t,
                        format!("{} is the week-based year, not the calendar year: it prints {ex} on 2025-12-29 ({locale}); use {}", t.text, "y".repeat(n)),
                    );
                }
            }
            (TokenKind::Field(Spec::Num { field: NumField::DayOfYear, .. }), 'D') if n <= 2 => {
                let sev = if has("ML") { Severity::High } else { Severity::Low };
                push(
                    &mut out,
                    "day-of-year",
                    sev,
                    t,
                    format!("{} is the day of the year (363 on 2025-12-29), not the day of the month; use {}", t.text, "d".repeat(n)),
                );
            }
            (TokenKind::Field(Spec::Num { field: NumField::Minute, .. }), 'm') if date_fields && !hour => {
                push(
                    &mut out,
                    "minute-as-month",
                    Severity::High,
                    t,
                    format!("{} is the minute, in a pattern with only date fields; the month is {}", t.text, "M".repeat(n)),
                );
            }
            (TokenKind::Field(Spec::Num { field: NumField::Month, .. }), 'M') => {
                let after_hour =
                    i >= 2 && matches!(&toks[i - 1].kind, TokenKind::Literal(s) if s == ":") && letter(&toks[i - 2]).is_some_and(|x| "HhKk".contains(x));
                if after_hour || (hour && !date_fields && !has("d")) {
                    push(&mut out, "month-as-minute", Severity::High, t, format!("{} is the month, in a time of day; minutes are {}", t.text, "m".repeat(n)));
                }
            }
            (TokenKind::Field(Spec::Num { field: NumField::MilliOfSecond, .. }), 'S') if d == Dialect::JavaSdf && n != 3 => {
                let ex = example(d, &t.text, locale);
                push(
                    &mut out,
                    "sdf-millis",
                    if n > 3 { Severity::High } else { Severity::Medium },
                    t,
                    format!(
                        "SimpleDateFormat {} is the millisecond count zero-padded to {n} digits, not a fraction: .123 prints {ex} (java.time prints {})",
                        t.text,
                        example(Dialect::Java, &t.text, locale)
                    ),
                );
            }
            (TokenKind::Field(Spec::Num { field: NumField::IsoWeekday, .. }), 'u') if d == Dialect::JavaSdf => {
                push(
                    &mut out,
                    "sdf-u-weekday",
                    Severity::High,
                    t,
                    format!(
                        "SimpleDateFormat {} is the day-of-week number (1 = Monday): {} on 2025-12-29; java.time and ICU read u as the year",
                        t.text,
                        example(d, &t.text, locale)
                    ),
                );
            }
            (TokenKind::Field(Spec::Fraction { digits, precision }), 'S') if digits > precision => {
                push(
                    &mut out,
                    "fraction-zeros",
                    Severity::Medium,
                    t,
                    format!("{} keeps only {precision} digits of the fraction (milliseconds); the other {} digits are always 0", t.text, digits - precision),
                );
            }
            (TokenKind::Field(Spec::Num { field: NumField::Hour12 | NumField::Hour11, .. }), 'h' | 'K') if !marker => {
                push(
                    &mut out,
                    "hour12-without-marker",
                    Severity::Medium,
                    t,
                    format!("{} is a 12-hour clock and the pattern has no AM/PM marker (a): 01:00 and 13:00 print the same", t.text),
                );
            }
            (TokenKind::Field(Spec::Num { field: NumField::Hour24, .. }), 'k') => {
                push(&mut out, "hour-1-24", Severity::Medium, t, format!("{} counts hours 1-24: midnight prints 24; use {}", t.text, "H".repeat(n)));
            }
            (TokenKind::Field(Spec::Num { field: NumField::Hour11, .. }), 'K') if marker => {
                push(&mut out, "hour-0-11", Severity::Medium, t, format!("{} counts hours 0-11: noon prints 0 PM; use {}", t.text, "h".repeat(n)));
            }
            (TokenKind::Field(Spec::Num { field: NumField::Hour23, .. }), 'H') if has("a") => {
                push(&mut out, "hour24-with-marker", Severity::Low, t, format!("{} already runs 0-23; the AM/PM marker is redundant (or h was meant)", t.text));
            }
            (TokenKind::Field(Spec::Num { two_digits: true, .. }), 'y' | 'u' | 'U' | 'Y') => {
                push(&mut out, "two-digit-year", Severity::Low, t, format!("{} keeps two digits of the year: 1925 and 2025 print the same", t.text));
            }
            (TokenKind::Field(Spec::Zone(crate::spec::ZoneStyle::SpecificShort | crate::spec::ZoneStyle::GenericShort, _)), 'z' | 'v') => {
                push(
                    &mut out,
                    "zone-abbreviation",
                    Severity::Low,
                    t,
                    format!(
                        "{} prints a zone abbreviation, which is ambiguous (CST, IST) and differs between java.time and ICU; an offset (XXX) or the zone ID (VV) round-trips",
                        t.text
                    ),
                );
            }
            (TokenKind::Field(Spec::Text { field: TextField::DayPeriod(_), .. }), 'b' | 'B') => {
                // What each library prints at midnight, from the renderers.
                let midnight = Instant::new(1766966400, 0); // 2025-12-29T00:00:00Z
                let seen: Vec<String> = [Dialect::Java, Dialect::Icu, Dialect::DateFns]
                    .into_iter()
                    .filter_map(|o| render(o, &t.text, midnight, &Zone::utc(), locale).ok().map(|s| format!("{o} {s:?}")))
                    .collect();
                push(&mut out, "day-period-rules", Severity::Low, t, format!("{} day periods differ by library; at 00:00: {}", t.text, seen.join(", ")));
            }
            _ => {}
        }
        if let TokenKind::Field(s) = &t.kind {
            if s.locale_dependent() {
                localized.push(t.text.as_str());
                reasons.push(locale_reason(s));
            }
        }
    }
    if p.contains("''''") {
        let at = p.find("''''").unwrap();
        out.push(Finding {
            rule: "quote-escaping",
            severity: Severity::Low,
            start: at,
            end: at + 4,
            message: String::from(
                "'''' prints one quote in java.time (a quoted section holding '') and two in SimpleDateFormat, ICU and date-fns (two '' pairs)",
            ),
        });
    }
    if !localized.is_empty() {
        let mut list = String::new();
        for (i, s) in localized.iter().enumerate() {
            if i > 0 {
                list.push_str(", ");
            }
            list.push_str(s);
        }
        let first = toks.iter().find(|t| localized.first() == Some(&t.text.as_str())).unwrap();
        let mut why: Vec<&str> = Vec::new();
        for r in reasons {
            if !why.contains(&r) {
                why.push(r);
            }
        }
        push(&mut out, "locale-dependent", Severity::Low, first, format!("output depends on the locale: {list} use {}", why.join(", ")));
    }
    out
}

fn locale_reason(s: &Spec) -> &'static str {
    match s {
        Spec::Text { field: TextField::AmPm | TextField::DayPeriod(_), .. } => "AM/PM and day-period words",
        Spec::Text { .. } => "month and weekday names (en-GB writes Sept for September)",
        Spec::Zone(..) => "zone names",
        _ => "week rules (en and en-US: weeks start on Sunday, week 1 holds 1 January; en-GB: ISO weeks)",
    }
}

fn strftime(d: Dialect, toks: &[Token]) -> Vec<Finding> {
    let mut out = Vec::new();
    let conv = |t: &Token| -> Option<char> {
        if !t.text.starts_with('%') {
            return None;
        }
        t.text.chars().last()
    };
    let has = |set: &str| toks.iter().any(|t| conv(t).is_some_and(|c| set.contains(c)));
    let date = has("YyCdejmbBhaADFxGgu");
    let hour = has("HIklTRrXc");
    let mut localized = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let Some(c) = conv(t) else { continue };
        if let TokenKind::Quirk { note, .. } = &t.kind {
            let mut msg = format!("{}: {note}", t.text);
            if note.starts_with("unknown conversion") {
                let elsewhere: Vec<&str> = [Dialect::Glibc, Dialect::Python, Dialect::Ruby]
                    .into_iter()
                    .filter(|o| {
                        *o != d
                            && tokens_in(*o, &t.text, Locale::En)
                                .is_ok_and(|v| v.len() == 1 && matches!(v[0].kind, TokenKind::Field(_) | TokenKind::Composite(_)))
                    })
                    .map(|o| o.name())
                    .collect();
                if !elsewhere.is_empty() {
                    msg.push_str(&format!(" (it is a conversion in {})", elsewhere.join(", ")));
                }
            }
            push(&mut out, if note.starts_with("unknown") || note.contains("not defined") { "unknown-conversion" } else { "quirk" }, Severity::High, t, msg);
            continue;
        }
        let flagged = t.text.len() > 2;
        match c {
            'G' | 'g' if !has("V") => push(
                &mut out,
                "iso-week-year",
                Severity::High,
                t,
                format!(
                    "{} is the ISO week-based year, not the calendar year: it prints {} on 2025-12-29; use {}",
                    t.text,
                    example(d, &t.text, Locale::En),
                    if c == 'G' { "%Y" } else { "%y" }
                ),
            ),
            'V' if has("Yy") && !has("Gg") => push(
                &mut out,
                "iso-week-with-calendar-year",
                Severity::High,
                t,
                format!(
                    "{} numbers ISO weeks; with %Y the year is wrong around New Year (2025-12-29 prints {}); pair it with %G",
                    t.text,
                    example(d, "%Y-W%V", Locale::En)
                ),
            ),
            'U' | 'W' if has("GgV") => push(
                &mut out,
                "week-systems-mixed",
                Severity::Medium,
                t,
                format!("{} (weeks from the first Sunday/Monday, week 00 before it) mixed with ISO weeks (%G/%V)", t.text),
            ),
            'M' if date && !hour => {
                push(&mut out, "minute-as-month", Severity::High, t, format!("{} is the minute, in a pattern with only date fields; the month is %m", t.text))
            }
            'm' if i >= 2 && toks[i - 1].text == ":" && conv(&toks[i - 2]).is_some_and(|x| "HIkl".contains(x)) => {
                push(&mut out, "month-as-minute", Severity::High, t, format!("{} is the month, in a time of day; minutes are %M", t.text))
            }
            'I' | 'l' if !has("pP") && !has("r") => push(
                &mut out,
                "hour12-without-marker",
                Severity::Medium,
                t,
                format!("{} is a 12-hour clock and the pattern has no %p: 01:00 and 13:00 print the same", t.text),
            ),
            's' if matches!(d, Dialect::Python | Dialect::Php) => push(
                &mut out,
                "epoch-wall-clock",
                Severity::High,
                t,
                format!(
                    "{} %s ignores the time zone of the value: glibc runs mktime() on the wall-clock fields in the process's TZ (the recorded runs use TZ=UTC), so the result is off by the UTC offset, an hour less during daylight saving time; use {}",
                    if d == Dialect::Python { "Python" } else { "PHP" },
                    if d == Dialect::Python { "int(dt.timestamp())" } else { "$dt->getTimestamp()" }
                ),
            ),
            'y' | 'g' => push(&mut out, "two-digit-year", Severity::Low, t, format!("{} keeps two digits of the year: 1925 and 2025 print the same", t.text)),
            'D' | 'x' => push(&mut out, "two-digit-year", Severity::Low, t, format!("{} is %m/%d/%y: US month-first order and a two-digit year", t.text)),
            'Z' => push(
                &mut out,
                "zone-abbreviation",
                Severity::Low,
                t,
                String::from("%Z prints the zone abbreviation, which is ambiguous (CST, IST) and cannot be parsed back; %z round-trips"),
            ),
            _ => {}
        }
        if "aAbBhpcrxX".contains(c) {
            localized.push(t.text.clone());
        }
        if flagged && d != Dialect::Ruby && (t.text.contains(['-', '_', '0', '^', '#']) || t.text[1..].starts_with(|ch: char| ch.is_ascii_digit())) {
            push(
                &mut out,
                "gnu-extension",
                Severity::Low,
                t,
                format!("{}: flags and widths are GNU extensions (Windows strftime and Python on Windows reject or ignore them)", t.text),
            );
        }
        if matches!(c, 'k' | 'l' | 'P' | 's') && !flagged && d != Dialect::Ruby {
            push(&mut out, "gnu-extension", Severity::Low, t, format!("{} is a GNU extension (not in C99 or Windows strftime)", t.text));
        }
    }
    if !localized.is_empty() {
        let first = toks.iter().find(|t| t.text == localized[0]).unwrap();
        push(
            &mut out,
            "locale-dependent",
            Severity::Low,
            first,
            format!("output depends on LC_TIME: {} print C-locale English here and other words in other locales", localized.join(", ")),
        );
    }
    out
}

// ------------------------------------------------- moment, Go, PHP, SQL, .NET

/// The token spelling of common fields in one dialect, for suggestions.
struct Words {
    year: &'static str,
    month: &'static str,
    day: &'static str,
    hour24: &'static str,
    minute: &'static str,
    marker: &'static str,
}

fn words(d: Dialect) -> Words {
    let w = |year, month, day, hour24, minute, marker| Words { year, month, day, hour24, minute, marker };
    match d.family() {
        Family::Moment => w("YYYY", "MM", "DD", "HH", "mm", "A"),
        Family::Go => w("2006", "01", "02", "15", "04", "PM"),
        Family::PhpDate => w("Y", "m", "d", "H", "i", "A"),
        Family::Postgres => w("YYYY", "MM", "DD", "HH24", "MI", "AM"),
        Family::Mysql => w("%Y", "%m", "%d", "%H", "%i", "%p"),
        _ => w("yyyy", "MM", "dd", "HH", "mm", "tt"),
    }
}

/// `word` as literal text in the dialect.
fn quoted(d: Dialect, word: &str) -> String {
    match d.family() {
        Family::Moment => format!("[{word}]"),
        Family::PhpDate => word.chars().map(|c| format!("\\{c}")).collect(),
        Family::Postgres => format!("\"{word}\""),
        _ => format!("'{word}'"),
    }
}

/// The fields a token prints (a composite's parts, a padded field's field).
fn fields(t: &Token) -> Vec<&Spec> {
    let mut out = Vec::new();
    let parts: &[Spec] = match &t.kind {
        TokenKind::Field(s) => core::slice::from_ref(s),
        TokenKind::Composite(v) => v,
        _ => &[],
    };
    for s in parts {
        match s {
            Spec::Padded(inner, _) | Spec::Utc(inner) => out.push(&**inner),
            Spec::Literal(_) => {}
            s => out.push(s),
        }
    }
    out
}

fn num_of(t: &Token) -> Option<NumField> {
    match (&t.kind, fields(t).as_slice()) {
        (TokenKind::Field(_), [Spec::Num { field, .. }]) => Some(*field),
        _ => None,
    }
}

/// The run of ASCII letters around byte `at` of `p`.
fn word_at(p: &str, at: usize) -> (usize, usize) {
    let b = p.as_bytes();
    let mut s = at;
    while s > 0 && b[s - 1].is_ascii_alphabetic() {
        s -= 1;
    }
    let mut e = at;
    while e < b.len() && b[e].is_ascii_alphabetic() {
        e += 1;
    }
    (s, e)
}

fn others(d: Dialect, p: &str, toks: &[Token], locale: Locale) -> Vec<Finding> {
    use NumField::*;
    let mut out = Vec::new();
    let w = words(d);
    let fam = d.family();
    let any = |f: &dyn Fn(&Spec) -> bool| toks.iter().any(|t| fields(t).into_iter().any(f));
    let is_num = |s: &Spec, set: &[NumField]| matches!(s, Spec::Num { field, .. } if set.contains(field));
    let date = any(&|s| {
        is_num(s, &[Year, YearOfEra, Month, DayOfMonth, DayOfYear, WeekYear(Weeks::Iso), WeekYear(Weeks::Locale)])
            || matches!(s, Spec::Text { field: TextField::Month | TextField::Weekday, .. } | Spec::Ordinal(DayOfMonth))
    });
    let hour = any(&|s| is_num(s, &[Hour23, Hour12, Hour11, Hour24]));
    let marker = any(&|s| matches!(s, Spec::Text { field: TextField::AmPm | TextField::AmPmDotted, .. }));
    let literal_at =
        |pos: usize| toks.iter().find(|t| t.start <= pos && pos < t.end).filter(|t| matches!(t.kind, TokenKind::Literal(_) | TokenKind::Quirk { .. }));
    let escaped = |pos: usize| pos > 0 && p.as_bytes()[pos - 1] == b'\\' && fam != Family::Postgres;
    let mut localized: Vec<&str> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let prev = if i > 0 { Some(&toks[i - 1]) } else { None };
        if let TokenKind::Quirk { note, .. } = &t.kind {
            let rule = if fam == Family::Mysql { "unknown-conversion" } else { "quirk" };
            let mut msg = format!("{}: {note}", if t.text.is_empty() { "the pattern" } else { t.text.as_str() });
            if fam == Family::Mysql {
                let conv = format!("%{}", t.text.trim_start_matches('%'));
                if let Ok(v) = tokens_in(Dialect::Glibc, &conv, Locale::En) {
                    if let [one] = v.as_slice() {
                        if let TokenKind::Field(s) = &one.kind {
                            msg.push_str(&format!(" (strftime {conv} is the {})", s.describe()));
                        }
                    }
                }
            }
            push(&mut out, rule, Severity::High, t, msg);
            continue;
        }
        if let TokenKind::Literal(s) = &t.kind {
            // A literal Z after the time claims UTC.
            let after_time = prev.is_some_and(|q| {
                fields(q).last().is_some_and(|s| is_num(s, &[Second, Minute]) || matches!(s, Spec::Fraction { .. } | Spec::FractionTrimmed { .. }))
            });
            if s.starts_with('Z') && after_time && fam != Family::Mysql {
                let fix = match fam {
                    Family::Moment => "Z",
                    Family::Go => "Z07:00",
                    Family::PhpDate => "P (or p, which prints Z for UTC)",
                    Family::Postgres => "OF or TZH:TZM",
                    _ => "K or zzz",
                };
                push(
                    &mut out,
                    "literal-z",
                    Severity::High,
                    t,
                    format!("Z here is literal text: the output claims UTC whatever the offset is; print the offset with {fix}"),
                );
            }
            if fam == Family::Go {
                go_literal(&mut out, t, s);
            }
            if d == Dialect::Dotnet {
                dotnet_literal(&mut out, p, t);
            }
            continue;
        }
        let Some(first) = fields(t).first().copied() else { continue };
        // PHP `Y-m-dTH:i:s`: T is the zone abbreviation.
        if d == Dialect::PhpDate
            && t.text == "T"
            && prev.is_some_and(|q| q.end == t.start && num_of(q) == Some(DayOfMonth))
            && toks.get(i + 1).is_some_and(|q| q.start == t.end && matches!(num_of(q), Some(Hour23 | Hour12)))
        {
            push(
                &mut out,
                "unescaped-t",
                Severity::High,
                t,
                format!("T prints the zone abbreviation ({}), not a literal T; write \\T (or use c / DATE_ATOM)", example(d, "T", locale)),
            );
            continue;
        }
        // A field letter inside a word of literal text.
        if t.text.starts_with(|c: char| c.is_ascii_alphabetic()) && fam != Family::Go {
            let before = p[..t.start].chars().last().filter(|c| c.is_ascii_alphabetic()).map(|_| t.start - 1);
            let after = p[t.end..].chars().next().filter(|c| c.is_ascii_alphabetic()).map(|_| t.end);
            // The letters of literal text next to the field (a lone T between
            // the date and the time is the ISO separator).
            let glued = [before, after].into_iter().flatten().any(|pos| {
                literal_at(pos).is_some_and(|lt| {
                    let (s, e) = word_at(p, pos);
                    !escaped(pos) && !matches!(&p[s.max(lt.start)..e.min(lt.end)], "T" | "Z") && !matches!(p.as_bytes()[pos], b'T' | b'Z')
                })
            }) && d != Dialect::Dayjs;
            let th = fam == Family::Postgres && (t.text.ends_with("TH") || t.text.ends_with("th")) && after.is_some();
            if th {
                let kw = &t.text[..t.text.len() - 2];
                push(
                    &mut out,
                    "th-suffix",
                    Severity::High,
                    t,
                    format!(
                        "{} is {kw} with the ordinal suffix {} ({}): a T meant as text joins the keyword before it; quote it: \"T\"",
                        t.text,
                        &t.text[t.text.len() - 2..],
                        example(d, &t.text, locale)
                    ),
                );
            } else if glued {
                let (s, e) = word_at(p, if before.is_some() { t.start - 1 } else { t.end });
                let word = &p[s..e];
                {
                    push(
                        &mut out,
                        "letters-in-word",
                        Severity::High,
                        t,
                        format!(
                            "{word}: {d} reads {} inside the word as a field ({}, it prints {}); quote literal text: {}",
                            t.text,
                            if matches!(t.kind, TokenKind::Composite(_)) { String::from("a long format") } else { first.describe() },
                            example(d, &t.text, locale),
                            quoted(d, word)
                        ),
                    );
                }
            }
        }
        match num_of(t) {
            Some(Hour12 | Hour11) if !marker => {
                let pg = fam == Family::Postgres;
                push(
                    &mut out,
                    "hour12-without-marker",
                    if pg { Severity::High } else { Severity::Medium },
                    t,
                    format!(
                        "{} is a 12-hour clock{} and the pattern has no AM/PM marker ({}): 01:00 and 13:00 print the same; the 24-hour clock is {}",
                        t.text,
                        if pg { " in to_char (HH means HH12)" } else { "" },
                        w.marker,
                        w.hour24
                    ),
                );
            }
            Some(Minute) if date && !hour && !out.iter().any(|f| f.rule == "th-suffix") => push(
                &mut out,
                "minute-as-month",
                Severity::High,
                t,
                format!("{} is the minute, in a pattern with only date fields; the month is {}", t.text, w.month),
            ),
            Some(Month) => {
                let after_hour = i >= 2
                    && matches!(&toks[i - 1].kind, TokenKind::Literal(s) if s == ":")
                    && matches!(num_of(&toks[i - 2]), Some(Hour23 | Hour12 | Hour11 | Hour24));
                if after_hour {
                    push(&mut out, "month-as-minute", Severity::High, t, format!("{} is the month, in a time of day; minutes are {}", t.text, w.minute));
                }
            }
            Some(DayOfYear | DayOfYear0) if fam != Family::Go && any(&|s| is_num(s, &[Month]) || matches!(s, Spec::Text { field: TextField::Month, .. })) => {
                push(
                    &mut out,
                    "day-of-year",
                    Severity::High,
                    t,
                    format!("{} is the day of the year ({} on 2025-12-29), not the day of the month; use {}", t.text, example(d, &t.text, locale), w.day),
                );
            }
            Some(WeekYear(_)) if !any(&|s| matches!(s, Spec::Num { field: WeekOfYear(_), .. })) => push(
                &mut out,
                "week-year",
                Severity::High,
                t,
                format!(
                    "{} is the week-based year, not the calendar year: it prints {} on 2025-12-29 ({locale}); use {}",
                    t.text,
                    example(d, &t.text, locale),
                    w.year
                ),
            ),
            Some(WeekOfYear(wk)) if any(&|s| is_num(s, &[Year])) && !any(&|s| matches!(s, Spec::Num { field: WeekYear(_), .. })) => push(
                &mut out,
                "week-with-calendar-year",
                Severity::High,
                t,
                format!(
                    "{} numbers {} weeks; with the calendar year the label is wrong around New Year (2025-12-29 is in week 1 of 2026); pair it with the week-based year",
                    t.text,
                    if wk == Weeks::Iso { "ISO" } else { "week-based" }
                ),
            ),
            Some(SecondOfDay) => push(
                &mut out,
                "seconds-of-day",
                Severity::Medium,
                t,
                format!("{} is the number of seconds since midnight ({}); fractions of a second are MS and US", t.text, example(d, &t.text, locale)),
            ),
            Some(Second) if d == Dialect::Mysql && t.text == "%s" && !matches!(prev.map(|q| &q.kind), Some(TokenKind::Literal(s)) if s.ends_with(':')) => push(
                &mut out,
                "seconds-not-epoch",
                Severity::Medium,
                t,
                String::from("%s is the seconds of the minute in MySQL (as %S), not the Unix time; use UNIX_TIMESTAMP()"),
            ),
            _ => {}
        }
        match first {
            Spec::Text { field: TextField::Month, width: crate::spec::Width::Wide, .. }
                if d == Dialect::Mysql
                    && (matches!(prev.map(|q| &q.kind), Some(TokenKind::Literal(s)) if s.ends_with(':')) || (hour && !any(&|s| is_num(s, &[Minute])))) =>
            {
                push(
                    &mut out,
                    "month-name-as-minute",
                    Severity::High,
                    t,
                    String::from("%M is the month name in MySQL (December), not the minute as in strftime; minutes are %i"),
                )
            }
            Spec::Num { two_digits: true, field: Year | WeekYear(_), .. } => {
                push(&mut out, "two-digit-year", Severity::Low, t, format!("{} keeps two digits of the year: 1925 and 2025 print the same", t.text))
            }
            Spec::Fraction { digits, precision } if digits > precision => push(
                &mut out,
                "fraction-zeros",
                Severity::Medium,
                t,
                format!("{} keeps only {precision} digits of the fraction; the other {} digits are always 0", t.text, digits - precision),
            ),
            Spec::Fraction { digits: 6, .. } if d == Dialect::PhpDate => push(
                &mut out,
                "date-function-micros",
                Severity::Low,
                t,
                String::from("u prints the microseconds of a DateTime object; the date() function always prints 000000"),
            ),
            Spec::Padded(..) => {}
            Spec::Zone(crate::spec::ZoneStyle::Abbreviation | crate::spec::ZoneStyle::AbbreviationLower, _) => push(
                &mut out,
                "zone-abbreviation",
                Severity::Low,
                t,
                format!("{} prints the zone abbreviation, which is ambiguous (CST, IST) and cannot be parsed back; print the offset", t.text),
            ),
            Spec::Offset(crate::spec::OffsetStyle::Iso { minutes: 2, .. }) if fam == Family::Go => {
                push(&mut out, "offset-hours-only", Severity::Medium, t, format!("{} prints the hours of the offset only: +05:30 prints +05", t.text))
            }
            Spec::Text { field: TextField::Weekday, width: crate::spec::Width::Short, .. } if fam == Family::Moment && date => push(
                &mut out,
                "weekday-as-day",
                Severity::High,
                t,
                format!("{} is the two-letter weekday name ({}), not the day of the month; use DD", t.text, example(d, &t.text, locale)),
            ),
            Spec::Num { field: Weekday0, .. } if fam == Family::Moment && t.text == "d" && any(&|s| is_num(s, &[Month])) => {
                push(&mut out, "weekday-as-day", Severity::High, t, String::from("d is the weekday number (0 = Sunday), not the day of the month; use D or DD"))
            }
            _ => {}
        }
        if let TokenKind::Field(Spec::Padded(inner, n)) = &t.kind {
            if matches!(**inner, Spec::Text { .. }) {
                push(
                    &mut out,
                    "padded-name",
                    Severity::Medium,
                    t,
                    format!(
                        "{} pads the name with spaces to {n} characters (\"{}\"); FM{} prints it without padding",
                        t.text,
                        example(d, &t.text, locale),
                        t.text
                    ),
                );
            }
        }
        let localized_here = match fam {
            Family::Moment => fields(t).iter().any(|s| s.locale_dependent()) || matches!(t.kind, TokenKind::Composite(_)),
            // Standard formats other than the invariant o, r, s, u.
            Family::Dotnet if matches!(t.kind, TokenKind::Composite(_)) => t.text.chars().count() == 1 && !"oOrRsu".contains(t.text.as_str()),
            Family::Dotnet => fields(t).iter().any(|s| s.locale_dependent()),
            Family::Mysql => fields(t).iter().any(|s| matches!(s, Spec::Text { .. } | Spec::Ordinal(_))),
            Family::Postgres => t.text.starts_with("TM") || t.text.starts_with("tm"),
            _ => false,
        };
        if localized_here {
            localized.push(t.text.as_str());
        }
    }
    if d == Dialect::PhpDate {
        php_words(&mut out, p, locale);
    }
    if d == Dialect::Dayjs {
        dayjs_words(&mut out, p, toks, locale);
    }
    if fam == Family::Go {
        go_digits(&mut out, p, toks);
    }
    if d == Dialect::Mysql && !toks.iter().any(|t| !matches!(t.kind, TokenKind::Literal(_))) && p.bytes().any(|c| c.is_ascii_alphabetic()) {
        out.push(Finding {
            rule: "no-specifier",
            severity: Severity::High,
            start: 0,
            end: p.len(),
            message: String::from("DATE_FORMAT specifiers start with % (%Y-%m-%d): this pattern has none, so MySQL prints it as it is"),
        });
    }
    if fam == Family::Go && !toks.iter().any(|t| !matches!(t.kind, TokenKind::Literal(_))) && !p.is_empty() {
        out.push(Finding {
            rule: "no-reference",
            severity: Severity::High,
            start: 0,
            end: p.len(),
            message: String::from(
                "the layout has no reference element, so Go prints it as it is: layouts are written with the reference time Mon Jan 2 15:04:05 MST 2006 (2006-01-02 15:04:05)",
            ),
        });
    }
    if !localized.is_empty() {
        let first = toks.iter().find(|t| t.text == localized[0]).unwrap();
        let why = match fam {
            Family::Mysql => "lc_time_names (en_US and en_GB print the same English names)",
            Family::Postgres => "lc_time (TM prefix)",
            Family::Dotnet => "the culture (names, AM/PM, standard formats)",
            _ => "the locale (names, AM/PM, week rules, long formats)",
        };
        push(&mut out, "locale-dependent", Severity::Low, first, format!("output depends on {why}: {}", localized.join(", ")));
    }
    out
}

/// Go literal text: pattern letters from other libraries print as typed,
/// and digits next to a field merge into its number.
fn go_literal(out: &mut Vec<Finding>, t: &Token, s: &str) {
    for habit in ["YYYY", "yyyy", "MM", "DD", "dd", "HH", "hh", "mm", "ss", "SSS", "%Y", "%m", "%d", "%H", "%M", "%S"] {
        if let Some(at) = s.find(habit) {
            let start = t.start + t.text.find(habit).unwrap_or(at);
            out.push(Finding {
                rule: "not-a-reference",
                severity: Severity::High,
                start,
                end: start + habit.len(),
                message: format!(
                    "Go prints {habit} as it is: layouts spell fields with the reference time (2006 year, 01 month, 02 day, 15 hour, 04 minute, 05 second)"
                ),
            });
            return;
        }
    }
}

/// .NET unquoted letters that are not specifiers print as typed.
fn dotnet_literal(out: &mut Vec<Finding>, p: &str, t: &Token) {
    let b = p.as_bytes();
    let mut k = t.start;
    let mut quote: Option<u8> = None;
    while k < t.end {
        let c = b[k];
        match quote {
            Some(q) => {
                if c == b'\\' {
                    k += 1;
                } else if c == q {
                    quote = None;
                }
            }
            None if c == b'\'' || c == b'"' => quote = Some(c),
            None if c == b'\\' => k += 1,
            None if c == b'/' && !out.iter().any(|f| f.rule == "culture-separator") => out.push(Finding {
                rule: "culture-separator",
                severity: Severity::Low,
                start: k,
                end: k + 1,
                message: String::from(
                    "/ prints the culture's date separator, not a slash: '.' in de-DE, '-' in nl-NL; quote it ('/') or format with CultureInfo.InvariantCulture",
                ),
            }),
            None if c.is_ascii_alphabetic() => {
                let mut e = k;
                while e < t.end && b[e].is_ascii_alphabetic() {
                    e += 1;
                }
                let run = &p[k..e];
                // Letters next to a field are a word (letters-in-word).
                let (ws, we) = word_at(p, k);
                let hint = if ws < k || we > e { None } else { run.chars().next() };
                let hint = match hint {
                    Some('Y') => Some("the year is yyyy"),
                    Some('D') => Some("the day of the month is dd"),
                    Some('S') => Some("fractions of a second are fff"),
                    Some('a' | 'A') if run.len() == 1 => Some("AM/PM is tt"),
                    Some('E') => Some("the weekday name is ddd or dddd"),
                    Some('u' | 'U') => Some("the year is yyyy"),
                    _ => None,
                };
                if let Some(h) = hint {
                    out.push(Finding {
                        rule: "not-a-specifier",
                        severity: Severity::High,
                        start: k,
                        end: e,
                        message: format!("{run} is not a .NET custom specifier and prints as it is; {h}"),
                    });
                }
                k = e;
                continue;
            }
            None => {}
        }
        k += 1;
    }
}

/// PHP letters are all format characters: words written into the format
/// print fields.
fn php_words(out: &mut Vec<Finding>, p: &str, locale: Locale) {
    const WORDS: &[&str] = &[
        "at", "on", "of", "the", "and", "to", "from", "until", "by", "date", "time", "day", "days", "week", "month", "year", "hour", "hours", "minute",
        "minutes", "second", "seconds", "today", "now", "utc", "gmt", "is", "in", "um", "uhr", "le", "de", "am", "pm",
    ];
    let b = p.as_bytes();
    let mut k = 0;
    while k < b.len() {
        if b[k] == b'\\' {
            k += 2;
            continue;
        }
        if !b[k].is_ascii_alphabetic() {
            k += 1;
            continue;
        }
        let mut e = k;
        while e < b.len() && b[e].is_ascii_alphabetic() {
            e += 1;
        }
        let run = &p[k..e];
        let lower = run.to_ascii_lowercase();
        if run.len() >= 2 && WORDS.contains(&lower.as_str()) {
            out.push(Finding {
                rule: "letters-in-word",
                severity: Severity::High,
                start: k,
                end: e,
                message: format!(
                    "{run}: every letter is a format character in PHP, so it prints {:?}; escape it: {}",
                    example(Dialect::PhpDate, run, locale),
                    run.chars().map(|c| format!("\\{c}")).collect::<String>()
                ),
            });
        }
        k = e;
    }
}

/// Day.js copies the letters its tokens do not match: moment tokens it does
/// not have (`Do`, `Q`, `X`, `yyyy`) and words around its own tokens.
fn dayjs_words(out: &mut Vec<Finding>, p: &str, toks: &[Token], locale: Locale) {
    let b = p.as_bytes();
    let mut k = 0;
    while k < b.len() {
        if b[k] == b'[' {
            if let Some(close) = p[k + 1..].find(']').filter(|&n| n > 0) {
                k += close + 2;
                continue;
            }
        }
        if !b[k].is_ascii_alphabetic() {
            k += 1;
            continue;
        }
        let mut e = k;
        while e < b.len() && b[e].is_ascii_alphabetic() {
            e += 1;
        }
        let word = &p[k..e];
        let covering: Vec<&Token> = toks.iter().filter(|t| t.start < e && t.end > k).collect();
        let literal_letters: String = covering.iter().filter(|t| matches!(t.kind, TokenKind::Literal(_))).map(|t| &p[t.start.max(k)..t.end.min(e)]).collect();
        let fields: Vec<&str> = covering.iter().filter(|t| !matches!(t.kind, TokenKind::Literal(_))).map(|t| t.text.as_str()).collect();
        let moment = tokens_in(Dialect::Moment, word, locale)
            .ok()
            .filter(|v| v.len() == 1 && matches!(v[0].kind, TokenKind::Field(_) | TokenKind::Composite(_)))
            .map(|v| match &v[0].kind {
                TokenKind::Field(s) => s.describe(),
                _ => String::from("a long format"),
            });
        // A lone T between the date and the time is the ISO separator.
        if !literal_letters.is_empty() && literal_letters != "T" {
            let shown = example(Dialect::Dayjs, word, locale);
            match moment {
                Some(what) => out.push(Finding {
                    rule: "not-a-token",
                    severity: Severity::High,
                    start: k,
                    end: e,
                    message: format!(
                        "{word} is a moment token ({what}) that Day.js has only with a plugin (AdvancedFormat, LocalizedFormat, WeekOfYear); without it Day.js prints {shown:?}"
                    ),
                }),
                None if !fields.is_empty() => out.push(Finding {
                    rule: "letters-in-word",
                    severity: Severity::High,
                    start: k,
                    end: e,
                    message: format!("{word}: Day.js reads {} inside the word as a field (it prints {shown:?}); write literal text in brackets: [{word}]", fields.join(", ")),
                }),
                None => {}
            }
        }
        k = e;
    }
}

/// Go has no escape for digits: a 1 to 5 in text is a field, and a field
/// next to a plain digit makes one number of the two.
fn go_digits(out: &mut Vec<Finding>, p: &str, toks: &[Token]) {
    use NumField::*;
    let has = |f: &[NumField]| toks.iter().any(|t| num_of(t).is_some_and(|n| f.contains(&n)));
    let b = p.as_bytes();
    for t in toks {
        let Some(n) = num_of(t) else { continue };
        if !t.text.bytes().all(|c| c.is_ascii_digit() || c == b'_') {
            continue;
        }
        let digit_before = t.start > 0 && b[t.start - 1].is_ascii_digit();
        let digit_after = b.get(t.end).is_some_and(|c| c.is_ascii_digit());
        let lonely = match n {
            Second => !has(&[Minute]),
            Minute => !has(&[Hour23, Hour12]),
            _ => false,
        };
        if digit_before || digit_after {
            let (mut s, mut e) = (t.start, t.end);
            while s > 0 && b[s - 1].is_ascii_digit() {
                s -= 1;
            }
            while e < b.len() && b[e].is_ascii_digit() {
                e += 1;
            }
            push(
                out,
                "stray-digit",
                Severity::High,
                t,
                format!(
                    "{} in {} is read as the {}, and the digits next to it are copied: Go has no escape for digits",
                    t.text,
                    &p[s..e],
                    fields(t)[0].describe()
                ),
            );
        } else if lonely {
            push(
                out,
                "stray-digit",
                Severity::Medium,
                t,
                format!(
                    "{} is the {}, in a layout without the {}: if it is meant as text, Go cannot print it (every 1-5 is a reference field)",
                    t.text,
                    fields(t)[0].describe(),
                    if n == Second { "minute (04)" } else { "hour (15)" }
                ),
            );
        }
    }
}
