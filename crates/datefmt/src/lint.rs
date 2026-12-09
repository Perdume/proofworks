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
    render(d, p, Instant::new(1767013509, 123456789), &Zone::utc(), locale).unwrap_or_default()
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
        _ => Vec::new(),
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
