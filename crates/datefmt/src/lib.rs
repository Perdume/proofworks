//! Date format patterns as eight libraries read them.
//!
//! `datefmt` tokenizes, renders, translates and lints the pattern strings of
//! two families:
//!
//! * LDML: java.time `DateTimeFormatter` ([`Dialect::Java`], also Kotlin),
//!   `java.text.SimpleDateFormat` ([`Dialect::JavaSdf`]), ICU / Unicode TR35
//!   ([`Dialect::Icu`]: ICU4C, ICU4J, Swift `DateFormatter`, Android) and
//!   date-fns ([`Dialect::DateFns`]);
//! * strftime: C / glibc ([`Dialect::Glibc`]), Python `datetime.strftime`
//!   ([`Dialect::Python`]), Ruby `Time#strftime` ([`Dialect::Ruby`]) and PHP
//!   `strftime` ([`Dialect::Php`]).
//!
//! Every rendering rule was checked against the real libraries (Java 21,
//! ICU4J 78.3, date-fns 4.4.0, glibc 2.39, Python 3.13, Ruby 3.3, PHP 8.3):
//! the crate's corpus test replays their recorded output for 1,186 patterns
//! at 28 instants (zones, locales, week-year edges, DST gaps and folds) and
//! requires byte-identical results.
//!
//! ```
//! use datefmt::{render, Dialect, Instant, Locale, Zone};
//! let t = Instant::parse_rfc3339("2025-12-29T13:05:09Z").unwrap();
//! let utc = Zone::utc();
//! // `YYYY` is the week-based year: 2026 on 29 December 2025.
//! assert_eq!(render(Dialect::Java, "YYYY-MM-dd", t, &utc, Locale::EnUs).unwrap(), "2026-12-29");
//! assert_eq!(render(Dialect::Java, "yyyy-MM-dd", t, &utc, Locale::EnUs).unwrap(), "2025-12-29");
//! assert_eq!(render(Dialect::Glibc, "%G-W%V-%u", t, &utc, Locale::En).unwrap(), "2026-W01-1");
//! ```
//!
//! The crate is `no_std` + `alloc`; the `std` feature (default) adds loading
//! zones from the system tz database and the `datefmt` command-line tool.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod civil;
mod ldml;
mod lint;
mod names;
mod spec;
mod strftime;
mod translate;
mod tz;
mod zonenames;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use civil::{Instant, MAX_SECS, MIN_SECS, Moment, WeekRule};
pub use lint::{Finding, Severity, lint, lint_in};
pub use spec::{Case, NumField, OffsetStyle, Pad, PeriodRule, Sign, Spec, TextField, Weeks, Width, ZoneStyle};
pub use translate::{Translation, Untranslatable, check as check_translation, translate};
pub use tz::{Zone, ZoneError, ZoneState};

/// A pattern language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dialect {
    /// java.time `DateTimeFormatter.ofPattern` (Java 21; also Kotlin and
    /// ThreeTen backports).
    Java,
    /// `java.text.SimpleDateFormat` (Java 21, CLDR locale data).
    JavaSdf,
    /// ICU `SimpleDateFormat` / Unicode TR35 (ICU 78: ICU4C, ICU4J, Swift and
    /// Objective-C `DateFormatter`, `android.icu`).
    Icu,
    /// date-fns 4 `format` (default options).
    DateFns,
    /// C `strftime` as glibc 2.39 implements it, C locale.
    Glibc,
    /// Python 3.13 `datetime.strftime` on glibc.
    Python,
    /// Ruby 3.3 `Time#strftime`.
    Ruby,
    /// PHP 8.3 `strftime` (deprecated since 8.1) on glibc.
    Php,
}

/// The two pattern families.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Letter runs (`yyyy-MM-dd`), Unicode LDML / TR35 style.
    Ldml,
    /// `%`-conversions (`%Y-%m-%d`).
    Strftime,
}

impl Dialect {
    pub const ALL: [Dialect; 8] =
        [Dialect::Java, Dialect::JavaSdf, Dialect::Icu, Dialect::DateFns, Dialect::Glibc, Dialect::Python, Dialect::Ruby, Dialect::Php];

    /// Canonical name, as accepted by [`Dialect::parse`].
    pub fn name(self) -> &'static str {
        match self {
            Dialect::Java => "java",
            Dialect::JavaSdf => "java-sdf",
            Dialect::Icu => "icu",
            Dialect::DateFns => "date-fns",
            Dialect::Glibc => "c",
            Dialect::Python => "python",
            Dialect::Ruby => "ruby",
            Dialect::Php => "php",
        }
    }

    /// Library and version the dialect's behaviour was recorded from.
    pub fn reference(self) -> &'static str {
        match self {
            Dialect::Java => "java.time.format.DateTimeFormatter (Java 21)",
            Dialect::JavaSdf => "java.text.SimpleDateFormat (Java 21)",
            Dialect::Icu => "ICU 78 SimpleDateFormat (ICU4J 78.3)",
            Dialect::DateFns => "date-fns 4.4.0 format()",
            Dialect::Glibc => "glibc 2.39 strftime, C locale",
            Dialect::Python => "Python 3.13 datetime.strftime (glibc)",
            Dialect::Ruby => "Ruby 3.3 Time#strftime",
            Dialect::Php => "PHP 8.3 strftime (glibc)",
        }
    }

    /// Parse a dialect name or alias (case-insensitive): `java`,
    /// `datetimeformatter`, `kotlin`; `java-sdf`, `sdf`, `simpledateformat`;
    /// `icu`, `tr35`, `ldml`, `swift`, `objc`, `android`; `date-fns`,
    /// `datefns`; `c`, `glibc`, `strftime`, `posix`; `python`, `py`;
    /// `ruby`, `rb`; `php`.
    pub fn parse(s: &str) -> Option<Dialect> {
        let l = s.trim().to_ascii_lowercase();
        Some(match l.as_str() {
            "java" | "datetimeformatter" | "java.time" | "kotlin" => Dialect::Java,
            "java-sdf" | "sdf" | "simpledateformat" | "java.text" => Dialect::JavaSdf,
            "icu" | "tr35" | "ldml" | "swift" | "objc" | "android" | "icu4j" | "icu4c" => Dialect::Icu,
            "date-fns" | "datefns" => Dialect::DateFns,
            "c" | "glibc" | "strftime" | "posix" | "libc" => Dialect::Glibc,
            "python" | "py" => Dialect::Python,
            "ruby" | "rb" => Dialect::Ruby,
            "php" => Dialect::Php,
            _ => return None,
        })
    }

    pub fn family(self) -> Family {
        match self {
            Dialect::Java | Dialect::JavaSdf | Dialect::Icu | Dialect::DateFns => Family::Ldml,
            _ => Family::Strftime,
        }
    }
}

impl fmt::Display for Dialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The locales whose data the crate carries. `En` is the bare language tag
/// (`Locale.ENGLISH`, ICU `en`, date-fns default `enUS`): US week rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Locale {
    En,
    EnUs,
    EnGb,
}

impl Locale {
    pub const ALL: [Locale; 3] = [Locale::En, Locale::EnUs, Locale::EnGb];

    /// `en`, `en-US` / `en_US`, `en-GB` / `en_GB` (case-insensitive).
    pub fn parse(s: &str) -> Option<Locale> {
        let l = s.trim().to_ascii_lowercase().replace('_', "-");
        match l.as_str() {
            "en" => Some(Locale::En),
            "en-us" => Some(Locale::EnUs),
            "en-gb" | "en-uk" => Some(Locale::EnGb),
            _ => None,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::EnUs => "en-US",
            Locale::EnGb => "en-GB",
        }
    }

    /// Week numbering: Sunday + 1 day for `en`/`en-US`, ISO for `en-GB`.
    pub fn week_rule(self) -> WeekRule {
        match self {
            Locale::EnGb => WeekRule::ISO,
            _ => WeekRule::US,
        }
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

/// One token of a pattern. `start..end` is its byte range in the pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    /// The pattern text of the token.
    pub text: String,
    pub kind: TokenKind,
}

/// What a token does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// Prints this text.
    Literal(String),
    /// Prints one field.
    Field(Spec),
    /// Expands to several fields (`%c`, `%F`, `%T`, date-fns `PPpp`).
    Composite(Vec<Spec>),
    /// A conversion whose output is not a plain field: it prints `text` (or
    /// varies in a way the note explains), e.g. ICU `OO` printing `null`,
    /// glibc copying an unknown `%q` through.
    Quirk { text: String, note: &'static str },
    /// java.time `p` pad modifier: pads the next field with spaces to this
    /// width (and fails when the field is wider).
    PadNext(usize),
    /// java.time optional section `[` / `]` (always printed when formatting a
    /// full date-time).
    Optional,
}

/// The pattern is rejected by the dialect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternError {
    pub dialect: Dialect,
    /// Byte offset of the offending token.
    pub at: usize,
    pub message: String,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} rejects the pattern at byte {}: {}", self.dialect, self.at, self.message)
    }
}

/// Rendering failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    Pattern(PatternError),
    /// The instant is outside 1583-01-01T00:00:00Z..=9999-12-31T23:59:59Z,
    /// or its local date in the zone is outside 1583-01-01..=9999-12-31.
    OutOfRange,
    /// The library throws while formatting (java.time pad overflow).
    Format(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::Pattern(e) => e.fmt(f),
            RenderError::OutOfRange => f.write_str("outside the supported range: local dates 1583-01-01 to 9999-12-31"),
            RenderError::Format(m) => write!(f, "formatting fails: {m}"),
        }
    }
}

impl From<PatternError> for RenderError {
    fn from(e: PatternError) -> RenderError {
        RenderError::Pattern(e)
    }
}

/// Split `pattern` into tokens as `dialect` reads it (in locale `en`; see
/// [`tokens_in`]).
pub fn tokens(dialect: Dialect, pattern: &str) -> Result<Vec<Token>, PatternError> {
    tokens_in(dialect, pattern, Locale::En)
}

/// Split `pattern` into tokens as `dialect` reads it in `locale`. Only
/// date-fns depends on the locale here: its `P`/`p` long formats expand to
/// locale-specific patterns.
pub fn tokens_in(dialect: Dialect, pattern: &str, locale: Locale) -> Result<Vec<Token>, PatternError> {
    match dialect.family() {
        Family::Ldml => ldml::tokens(dialect, pattern, locale),
        Family::Strftime => strftime::tokens(dialect, pattern),
    }
}

/// Format `at` in `zone` with `pattern` exactly as `dialect` does.
pub fn render(dialect: Dialect, pattern: &str, at: Instant, zone: &Zone, locale: Locale) -> Result<String, RenderError> {
    if at.secs < MIN_SECS || at.secs > MAX_SECS {
        return Err(RenderError::OutOfRange);
    }
    let m = Moment::new(at, zone);
    // Local dates past 9999 (east of UTC on 9999-12-31) were not recorded,
    // and Python cannot represent them.
    if !(1583..=9999).contains(&m.year) {
        return Err(RenderError::OutOfRange);
    }
    match dialect.family() {
        Family::Ldml => ldml::render(dialect, pattern, &m, locale),
        Family::Strftime => strftime::render(dialect, pattern, &m, locale),
    }
}
