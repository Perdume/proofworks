//! # k8squantity: Kubernetes `resource.Quantity`, bit for bit
//!
//! Kubernetes resource amounts (`cpu: 250m`, `memory: 1.5Gi`,
//! `storage: 10e9`) are parsed, normalized and compared by
//! `k8s.io/apimachinery/pkg/api/resource`. Tools outside Go re-implement
//! that logic and get it wrong in both directions: on the round-4 probe
//! corpus the Python, JavaScript and Rust clients each accept strings the API
//! server rejects and reject strings it accepts (see `candidates/CANDIDATES-4.md`).
//!
//! This crate is a line-for-line port of apimachinery v0.37.3: the same
//! accept/reject decisions, the same `String()` output (including the cases
//! where Go echoes the input back verbatim, drops a suffix, or wraps an int32
//! exponent), the same `Value()`/`MilliValue()` rounding and overflow, and the
//! same `Cmp`. Every claim is checked against the Go library in `make verify`.
//!
//! ```
//! use k8squantity::{Format, Quantity};
//!
//! let q = Quantity::parse("1.5Gi").unwrap();
//! assert_eq!(q.to_string(), "1536Mi");
//! assert_eq!(q.format(), Format::BinarySI);
//! assert_eq!(q.value(), 1_610_612_736);
//!
//! // Decimal fractions with SI suffixes are valid (some clients reject them).
//! assert_eq!(Quantity::parse("0.05G").unwrap().to_string(), "50M");
//! assert_eq!(Quantity::parse("1.05m").unwrap().to_string(), "1050u");
//!
//! // Values are exact; ordering is numeric.
//! assert!(Quantity::parse("1Gi").unwrap() > Quantity::parse("1G").unwrap());
//!
//! // apimachinery quirks are reproduced, not "fixed":
//! assert_eq!(Quantity::parse("+1").unwrap().to_string(), "+1"); // echoed input
//! assert_eq!(Quantity::parse("1000E").unwrap().to_string(), "1"); // suffix dropped
//! ```
//!
//! `no_std` + `alloc`, no dependencies, no `unsafe`.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod dec;
mod gomath;
#[doc(hidden)]
pub mod harness;
pub mod lint;
mod nat;
mod quantity;
mod trim;

pub use dec::Fault;
pub use quantity::{Quantity, Repr};

use core::fmt;

/// Largest number of decimal digits the arithmetic API materializes.
/// Parsing, `String()`, comparison and `Value()` never need to: they work on
/// `coef · 10^k` symbolically, so `1e2147483647` costs the same as `1`.
pub const MAX_DIGITS: u64 = 1 << 24;

/// The apimachinery version whose behavior this crate reproduces.
pub const APIMACHINERY_VERSION: &str = "v0.37.3";

/// `resource.Format`: which suffix family `String()` uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// `12e6`
    DecimalExponent,
    /// `12Mi` (12 · 2^20)
    BinarySI,
    /// `12M` (12 · 10^6)
    DecimalSI,
    /// Go's zero value `""` (a `Quantity{}` literal); formats like `DecimalExponent`.
    Empty,
}

impl Format {
    /// The Go string value of the format.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::DecimalExponent => "DecimalExponent",
            Format::BinarySI => "BinarySI",
            Format::DecimalSI => "DecimalSI",
            Format::Empty => "",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A run-time panic the Go implementation hits on this input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoPanic {
    /// `runtime error: integer divide by zero` (int32 scale wrap-around in `int64Amount.Cmp`).
    IntegerDivideByZero,
    /// `runtime error: index out of range [i]` (inf's `exp10` with a wrapped negative scale).
    IndexOutOfRange(i32),
}

impl fmt::Display for GoPanic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoPanic::IntegerDivideByZero => f.write_str("runtime error: integer divide by zero"),
            GoPanic::IndexOutOfRange(i) => write!(f, "runtime error: index out of range [{i}]"),
        }
    }
}

/// Why `ParseQuantity` rejects a string. `Display` prints Go's error text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// `ErrFormatWrong`
    FormatWrong,
    /// `ErrNumeric`
    Numeric,
    /// `ErrSuffix`
    Suffix,
    /// apimachinery panics on this input instead of returning an error.
    Panic(GoPanic),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::FormatWrong => f.write_str(
                "quantities must match the regular expression '^([+-]?[0-9.]+)([eEinumkKMGTP]*[-+]?[0-9]*)$'",
            ),
            ParseError::Numeric => f.write_str("unable to parse numeric part of quantity"),
            ParseError::Suffix => f.write_str("unable to parse quantity's suffix"),
            ParseError::Panic(p) => write!(f, "panic: {p}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ParseError {}

/// Shorthand for [`Quantity::parse`].
pub fn parse(s: &str) -> Result<Quantity, ParseError> {
    Quantity::parse(s)
}
