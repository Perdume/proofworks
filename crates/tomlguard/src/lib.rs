//! # tomlguard
//!
//! A TOML parser whose accept/reject boundary is the spec's, pinned to the
//! version you name, with no dependencies.
//!
//! - [`parse`] reads TOML 1.0.0 or 1.1.0 exactly: the toml-test suite's
//!   1.0.0 and 1.1.0 file lists pass in full, integers are exactly the signed
//!   64-bit range (out-of-range is an error, never a wrapped or rounded
//!   value), dates are checked against the calendar.
//! - [`parse_detect`] tells you the lowest TOML version that accepts a
//!   document and where every 1.1-only construct is, so a `pyproject.toml` or
//!   `Cargo.toml` that will break older tools is caught in CI.
//! - [`downgrade`] rewrites a TOML 1.1 document into TOML 1.0 that means the
//!   same thing, and proves it by parsing the result as 1.0 and comparing.
//! - [`lint`] reports valid constructs that popular parsers read differently
//!   (integers past 2^53 in JavaScript, fractional seconds past what a
//!   platform keeps, leap seconds, mixed arrays in old parsers, ...), each
//!   backed by recorded runs of those parsers.
//!
//! ```
//! use tomlguard::{parse, parse_detect, downgrade, Version, Value};
//!
//! let doc = "max = 9223372036854775807\nwhen = 07:32\nt = { a = 1, }\n";
//! assert!(parse(doc, Version::V1_0).is_err());              // 1.1-only syntax
//! let t = parse(doc, Version::V1_1).unwrap();
//! assert_eq!(t.get("max"), Some(&Value::Integer(i64::MAX)));
//! assert!(parse("x = 9223372036854775808", Version::V1_1).is_err());  // never wraps
//!
//! let d = parse_detect(doc).unwrap();
//! assert_eq!(d.min_version, Version::V1_1);
//! assert_eq!(d.features.len(), 2);                           // 07:32 and the trailing comma
//!
//! let down = downgrade(doc).unwrap();
//! assert_eq!(down.text, "max = 9223372036854775807\nwhen = 07:32:00\nt = { a = 1 }\n");
//! assert!(parse(&down.text, Version::V1_0).unwrap().same(&t));
//! ```
//!
//! `no_std` + `alloc`, `#![forbid(unsafe_code)]`; the `std` feature adds the
//! `tomlguard` command-line tool.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod downgrade;
mod error;
pub mod json;
pub mod lint;
mod parse;
mod value;

use alloc::vec::Vec;
use core::fmt;

pub use downgrade::{Downgraded, downgrade};
pub use error::{Error, ErrorKind, line_col};
pub use lint::{Finding, Rule, lint};
pub use parse::MAX_NESTING;
pub use value::{Array, Date, Datetime, DatetimeKind, Offset, Table, Time, Value};

/// A TOML specification version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    /// TOML v1.0.0 (2021-01-11).
    V1_0,
    /// TOML v1.1.0 (2025-12).
    V1_1,
}

impl Version {
    pub const LATEST: Version = Version::V1_1;
    pub const ALL: [Version; 2] = [Version::V1_0, Version::V1_1];
    /// Accepts `1.0`, `1.0.0`, `1.1`, `1.1.0`.
    pub fn from_name(s: &str) -> Option<Version> {
        match s {
            "1.0" | "1.0.0" => Some(Version::V1_0),
            "1.1" | "1.1.0" => Some(Version::V1_1),
            _ => None,
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Version::V1_0 => "1.0.0",
            Version::V1_1 => "1.1.0",
        })
    }
}

/// A construct that a later TOML version added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    /// `\e` escape (U+001B).
    EscapeE,
    /// `\xHH` escape.
    EscapeX,
    /// A time or date-time without seconds (`07:32`, `1979-05-27T07:32Z`).
    TimeWithoutSeconds,
    /// A newline between the braces of an inline table, outside a value.
    InlineTableNewline,
    /// A comment inside an inline table.
    InlineTableComment,
    /// A comma after the last key/value pair of an inline table.
    InlineTableTrailingComma,
}

impl Feature {
    pub const ALL: [Feature; 6] = [
        Feature::EscapeE,
        Feature::EscapeX,
        Feature::TimeWithoutSeconds,
        Feature::InlineTableNewline,
        Feature::InlineTableComment,
        Feature::InlineTableTrailingComma,
    ];
    /// The first version that has it.
    pub fn since(self) -> Version {
        Version::V1_1
    }
    /// A stable identifier, as the command-line tool prints it.
    pub fn code(self) -> &'static str {
        match self {
            Feature::EscapeE => "escape-e",
            Feature::EscapeX => "escape-x",
            Feature::TimeWithoutSeconds => "time-without-seconds",
            Feature::InlineTableNewline => "inline-table-newline",
            Feature::InlineTableComment => "inline-table-comment",
            Feature::InlineTableTrailingComma => "inline-table-trailing-comma",
        }
    }
    pub fn describe(self) -> &'static str {
        match self {
            Feature::EscapeE => "the \\e escape",
            Feature::EscapeX => "a \\xHH escape",
            Feature::TimeWithoutSeconds => "a time without seconds",
            Feature::InlineTableNewline => "a newline inside an inline table",
            Feature::InlineTableComment => "a comment inside an inline table",
            Feature::InlineTableTrailingComma => "a trailing comma in an inline table",
        }
    }
}

/// Where a version-specific construct was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureUse {
    pub feature: Feature,
    /// Byte span in the input (empty for an insertion point, such as the
    /// place `:00` is missing).
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub column: u32,
}

/// The result of [`parse_detect`].
#[derive(Clone, Debug)]
pub struct Detected {
    pub table: Table,
    /// The lowest version that accepts the document. Parsing it pinned to
    /// any version at or above this one gives the same table.
    pub min_version: Version,
    /// Every use of a construct newer than TOML 1.0, in document order.
    pub features: Vec<FeatureUse>,
}

/// Parses a document as the given TOML version.
pub fn parse(src: &str, version: Version) -> Result<Table, Error> {
    parse::Parser::new(src, version, false).document()
}

/// Like [`parse`], for raw bytes: rejects input that is not UTF-8 (the spec
/// prefers rejection to replacement). A leading byte order mark is skipped.
pub fn parse_bytes(src: &[u8], version: Version) -> Result<Table, Error> {
    parse(utf8(src)?, version)
}

pub(crate) fn utf8(src: &[u8]) -> Result<&str, Error> {
    core::str::from_utf8(src).map_err(|e| Error::at(ErrorKind::InvalidUtf8, src, e.valid_up_to()))
}

/// Parses with the latest version and reports the lowest version that would
/// accept the document, with every newer construct it uses.
pub fn parse_detect(src: &str) -> Result<Detected, Error> {
    let mut p = parse::Parser::new(src, Version::LATEST, false);
    let table = p.document()?;
    let features = feature_uses(src.as_bytes(), &p.marks);
    let min_version = features.iter().map(|f| f.feature.since()).max().unwrap_or(Version::V1_0);
    Ok(Detected { table, min_version, features })
}

pub(crate) fn feature_uses(src: &[u8], marks: &[parse::Mark]) -> Vec<FeatureUse> {
    let mut out: Vec<FeatureUse> = marks
        .iter()
        .filter_map(|m| match m.kind {
            parse::MarkKind::Feature(feature) => {
                let (line, column) = line_col(src, m.start);
                Some(FeatureUse { feature, start: m.start, end: m.end, line, column })
            }
            _ => None,
        })
        .collect();
    out.sort_by_key(|f| (f.start, f.end));
    out
}
