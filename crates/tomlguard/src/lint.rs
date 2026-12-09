//! Portability lint: valid TOML that popular parsers read differently.
//!
//! Every rule is backed by recorded runs of 13 parsers (Python, Go, Rust and
//! JavaScript; `tests/data/oracle_record.tsv`): on the rule's example
//! documents in `tests/data/lint/`, the parsers named by
//! [`Rule::read_differently_by`] reject the document or return a different
//! value, and `tests/lint.rs` checks that list against the record. Rules for
//! which no recorded parser diverged were dropped.

use alloc::vec::Vec;

use crate::Version;
use crate::error::{Error, line_col};
use crate::parse::{MarkKind, Parser};

/// A lint rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// Uses a TOML 1.1 construct.
    RequiresV1_1,
    /// An integer above 2^53 - 1 in magnitude.
    BigInteger,
    /// A float literal that rounds to infinity.
    FloatOverflow,
    /// Fractional seconds with more digits than a millisecond.
    SubMillisecond,
    /// Seconds = 60.
    LeapSecond,
    /// Lowercase `t` or `z` in a date-time.
    LowercaseDatetime,
    /// An array mixing element types.
    MixedArray,
    /// An empty quoted key.
    EmptyKey,
    /// A dotted key that adds to a table a header created implicitly.
    DottedIntoImplicitTable,
    /// A byte order mark.
    ByteOrderMark,
    /// Year 0000.
    YearZero,
    /// `-0.0`.
    NegativeZeroFloat,
}

impl Rule {
    pub const ALL: [Rule; 12] = [
        Rule::RequiresV1_1,
        Rule::BigInteger,
        Rule::FloatOverflow,
        Rule::SubMillisecond,
        Rule::LeapSecond,
        Rule::LowercaseDatetime,
        Rule::MixedArray,
        Rule::EmptyKey,
        Rule::DottedIntoImplicitTable,
        Rule::ByteOrderMark,
        Rule::YearZero,
        Rule::NegativeZeroFloat,
    ];

    /// The identifier the command-line tool prints and accepts.
    pub fn code(self) -> &'static str {
        match self {
            Rule::RequiresV1_1 => "requires-1.1",
            Rule::BigInteger => "big-integer",
            Rule::FloatOverflow => "float-overflow",
            Rule::SubMillisecond => "sub-millisecond",
            Rule::LeapSecond => "leap-second",
            Rule::LowercaseDatetime => "lowercase-datetime",
            Rule::MixedArray => "mixed-array",
            Rule::EmptyKey => "empty-key",
            Rule::DottedIntoImplicitTable => "dotted-into-implicit-table",
            Rule::ByteOrderMark => "byte-order-mark",
            Rule::YearZero => "year-zero",
            Rule::NegativeZeroFloat => "negative-zero-float",
        }
    }

    pub fn from_code(code: &str) -> Option<Rule> {
        Rule::ALL.iter().copied().find(|r| r.code() == code)
    }

    /// What goes wrong, in one sentence.
    pub fn message(self) -> &'static str {
        match self {
            Rule::RequiresV1_1 => "TOML 1.1 syntax: parsers that implement TOML 1.0 reject the whole document",
            Rule::BigInteger => "integer beyond 2^53: JavaScript parsers that return numbers reject it by default",
            Rule::FloatOverflow => "float literal is larger than any double: Go and Rust parsers reject it, others read infinity",
            Rule::SubMillisecond => "fractional seconds past milliseconds: JavaScript parsers keep ms, Python parsers keep us",
            Rule::LeapSecond => "second 60: valid RFC 3339, but most parsers reject it or change it to 59",
            Rule::LowercaseDatetime => "lowercase t/z in a date-time: valid, but some parsers reject it or drop the offset",
            Rule::MixedArray => "array mixes types: valid since TOML 1.0, rejected by parsers that kept the 0.5 rule",
            Rule::EmptyKey => "empty key: valid but discouraged, and some parsers build a different structure",
            Rule::DottedIntoImplicitTable => "dotted key adds to a table a [header] created implicitly: the spec text is ambiguous and parsers disagree",
            Rule::ByteOrderMark => "byte order mark: the spec does not allow it, about half the parsers reject it",
            Rule::YearZero => "year 0000: valid RFC 3339, rejected by Python's datetime and mangled by some JavaScript parsers",
            Rule::NegativeZeroFloat => "-0.0: some parsers drop the sign or reject the literal",
        }
    }

    /// The recorded parsers that reject this rule's example documents or read
    /// a different value (ids as in `tests/data/oracle_record.tsv`).
    pub fn read_differently_by(self) -> &'static [&'static str] {
        match self {
            Rule::RequiresV1_1 => &["iarna", "jtoml", "pytoml", "toml08", "tomllib"],
            Rule::BigInteger => &["npmtoml", "smol"],
            Rule::FloatOverflow => &["burntsushi", "gotoml", "toml08", "toml12"],
            Rule::SubMillisecond => &["iarna", "jstoml", "npmtoml", "pytoml", "smol", "tomli", "tomlkit", "tomllib"],
            Rule::LeapSecond => &["burntsushi", "gotoml", "iarna", "jstoml", "jtoml", "npmtoml", "pytoml", "smol", "tomli", "tomlkit", "tomllib"],
            Rule::LowercaseDatetime => &["iarna", "pytoml"],
            Rule::MixedArray => &["iarna", "pytoml"],
            Rule::EmptyKey => &["burntsushi", "pytoml"],
            Rule::DottedIntoImplicitTable => &["gotoml", "jtoml", "smol", "toml08"],
            Rule::ByteOrderMark => &["gotoml", "iarna", "jstoml", "jtoml", "pytoml", "tomli", "tomlkit", "tomllib"],
            Rule::YearZero => &["iarna", "pytoml", "tomli", "tomlkit", "tomllib"],
            Rule::NegativeZeroFloat => &["pytoml"],
        }
    }
}

/// One lint finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    /// Byte span in the input.
    pub start: usize,
    pub end: usize,
    pub line: u32,
    pub column: u32,
}

/// Lints a document (parsed as TOML 1.1, so 1.1 syntax is reported rather
/// than rejected). Returns the parse error if the document is not TOML 1.1.
/// Findings are in document order.
pub fn lint(src: &str) -> Result<Vec<Finding>, Error> {
    let mut p = Parser::new(src, Version::LATEST, true);
    p.document()?;
    let mut out = Vec::new();
    for m in &p.marks {
        let rule = match m.kind {
            MarkKind::Feature(_) => Rule::RequiresV1_1,
            MarkKind::BigInteger(_) => Rule::BigInteger,
            MarkKind::FloatOverflow => Rule::FloatOverflow,
            MarkKind::NegativeZeroFloat => Rule::NegativeZeroFloat,
            MarkKind::Fraction(n) if n > 3 => Rule::SubMillisecond,
            MarkKind::Fraction(_) => continue,
            MarkKind::LeapSecond => Rule::LeapSecond,
            MarkKind::LowercaseDelim => Rule::LowercaseDatetime,
            MarkKind::MixedArray => Rule::MixedArray,
            MarkKind::EmptyKey => Rule::EmptyKey,
            MarkKind::ImplicitByDotted => Rule::DottedIntoImplicitTable,
            MarkKind::Bom => Rule::ByteOrderMark,
            MarkKind::YearZero => Rule::YearZero,
        };
        let (line, column) = line_col(src.as_bytes(), m.start);
        out.push(Finding { rule, start: m.start, end: m.end, line, column });
    }
    out.sort_by_key(|f| (f.start, f.end, f.rule));
    out.dedup();
    Ok(out)
}
