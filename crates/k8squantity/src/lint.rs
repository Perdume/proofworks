//! Findings for quantity strings that apimachinery accepts but treats in a
//! way a reader of the manifest would not expect.
//!
//! Every finding is derived from the exact Go semantics in this crate, so a
//! finding is a statement about what the API server does, not a guess.

use crate::{Format, ParseError, Quantity};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

/// One finding about a quantity string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    /// apimachinery rejects the string.
    Rejected(ParseError),
    /// Serializing and parsing again yields a different value: the API server
    /// would store something other than what was written. Example: `1000E`
    /// is 10^21 but serializes as `1` (DecimalSI has no suffix above `E`).
    RoundTripChangesValue {
        /// What `String()` returns.
        serialized: String,
    },
    /// The `e`/`E` exponent does not fit in an int32 and Go truncates it:
    /// `1e4294967296` is 1.
    ExponentTruncated {
        /// The exponent as written.
        written: i64,
        /// The exponent Go uses.
        used: i32,
    },
    /// More precision than a nanounit; the value is rounded up (away from zero).
    RoundedUpToNano,
    /// A BinarySI value above 2^63−1 in magnitude; Go caps it.
    BinarySICapped,
    /// `String()` echoes the input verbatim although it is not in canonical
    /// form (`+1`, `001`, `1.500`, `1.G`). Diffs against computed output differ.
    EchoedNonCanonical {
        /// What apimachinery would compute for the same value.
        canonical: String,
    },
    /// `String()` differs from the input (the value is re-emitted in canonical form).
    Normalized {
        /// What `String()` returns.
        serialized: String,
    },
    /// `MilliValue()` overflows int64 and returns a wrapped number.
    MilliValueOverflows,
    /// The value is negative (resource requests and limits must not be).
    Negative,
}

impl Finding {
    /// Stable short code.
    pub fn code(&self) -> &'static str {
        match self {
            Finding::Rejected(_) => "rejected",
            Finding::RoundTripChangesValue { .. } => "round-trip-changes-value",
            Finding::ExponentTruncated { .. } => "exponent-truncated",
            Finding::RoundedUpToNano => "rounded-up-to-nano",
            Finding::BinarySICapped => "binarysi-capped",
            Finding::EchoedNonCanonical { .. } => "echoed-non-canonical",
            Finding::Normalized { .. } => "normalized",
            Finding::MilliValueOverflows => "millivalue-overflows",
            Finding::Negative => "negative",
        }
    }

    /// `error` findings change or lose the value; `warning` findings are
    /// surprising output; `info` is normal normalization.
    pub fn severity(&self) -> Severity {
        match self {
            Finding::Rejected(_) | Finding::RoundTripChangesValue { .. } | Finding::ExponentTruncated { .. } => {
                Severity::Error
            }
            Finding::RoundedUpToNano
            | Finding::BinarySICapped
            | Finding::EchoedNonCanonical { .. }
            | Finding::MilliValueOverflows
            | Finding::Negative => Severity::Warning,
            Finding::Normalized { .. } => Severity::Info,
        }
    }
}

/// How serious a [`Finding`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Expected normalization.
    Info,
    /// Accepted, but output or rounding will surprise.
    Warning,
    /// Rejected, or the stored value differs from the written one.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        })
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Finding::Rejected(e) => write!(f, "rejected by apimachinery: {e}"),
            Finding::RoundTripChangesValue { serialized } => {
                write!(f, "serializes as {serialized:?}, which parses to a different value")
            }
            Finding::ExponentTruncated { written, used } => {
                write!(f, "exponent {written} does not fit in int32; apimachinery uses {used}")
            }
            Finding::RoundedUpToNano => f.write_str("finer than 1n; rounded up"),
            Finding::BinarySICapped => f.write_str("BinarySI value capped at 9223372036854775807"),
            Finding::EchoedNonCanonical { canonical } => {
                write!(f, "echoed verbatim by String(); canonical form is {canonical:?}")
            }
            Finding::Normalized { serialized } => write!(f, "normalized to {serialized:?}"),
            Finding::MilliValueOverflows => f.write_str("MilliValue() overflows int64"),
            Finding::Negative => f.write_str("negative quantity"),
        }
    }
}

/// Exact `ceil(q · 1000)` as i128 if the value is small enough to tell.
fn exact_milli(q: &Quantity) -> Option<i128> {
    let (neg, digits, exp) = q.decimal_parts();
    let e = exp + 3;
    if digits.len() as i64 + e > 38 {
        return None;
    }
    let mut v: i128 = 0;
    for b in digits.bytes() {
        v = v.checked_mul(10)?.checked_add(i128::from(b - b'0'))?;
    }
    if e >= 0 {
        for _ in 0..e {
            v = v.checked_mul(10)?;
        }
        return Some(if neg { -v } else { v });
    }
    let mut div: i128 = 1;
    for _ in 0..(-e).min(39) {
        div = div.checked_mul(10)?;
    }
    let (q0, r) = (v / div, v % div);
    // ceil for positive, away-from-zero semantics are not needed: only used
    // to decide whether the magnitude fits in an i64.
    Some(if neg { -(q0 + i128::from(r != 0)) } else { q0 + i128::from(r != 0) })
}

/// Analyze one quantity string as the API server would see it.
pub fn check(input: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let q = match Quantity::parse(input) {
        Ok(q) => q,
        Err(e) => {
            out.push(Finding::Rejected(e));
            return out;
        }
    };

    if let Some((written, used)) = exponent_truncation(input) {
        out.push(Finding::ExponentTruncated { written, used });
    }

    let serialized = q.to_string();
    match Quantity::parse(&serialized) {
        Ok(back) if back.cmp_value(&q) == Ordering::Equal => {}
        _ => out.push(Finding::RoundTripChangesValue { serialized: serialized.clone() }),
    }

    if q.format() == Format::BinarySI || input.ends_with('i') {
        if let Ok(written) = exact_written_magnitude_exceeds_i64(input) {
            if written {
                out.push(Finding::BinarySICapped);
            }
        }
    }

    if rounded_to_nano(input, &q) {
        out.push(Finding::RoundedUpToNano);
    }

    if q.is_cached() {
        let canonical = q.canonical();
        if canonical != serialized {
            out.push(Finding::EchoedNonCanonical { canonical });
        }
    } else if serialized != input && !out.iter().any(|f| matches!(f, Finding::RoundTripChangesValue { .. })) {
        out.push(Finding::Normalized { serialized });
    }

    match exact_milli(&q) {
        Some(m) if i64::try_from(m).is_ok() => {}
        _ => out.push(Finding::MilliValueOverflows),
    }

    if q.sign() < 0 {
        out.push(Finding::Negative);
    }
    out
}

/// (written exponent, used exponent) when an `e`/`E` exponent overflows int32.
fn exponent_truncation(input: &str) -> Option<(i64, i32)> {
    let b = input.as_bytes();
    let pos = b.iter().position(|&c| c == b'e' || c == b'E')?;
    let written = crate::quantity::go_parse_int64(&b[pos + 1..])?;
    let used = written as i32;
    if i64::from(used) != written { Some((written, used)) } else { None }
}

/// Whether the written value (before Go's cap) exceeds 2^63−1 in magnitude.
fn exact_written_magnitude_exceeds_i64(input: &str) -> Result<bool, ()> {
    let suffixes: [(&str, u32); 6] = [("Ki", 10), ("Mi", 20), ("Gi", 30), ("Ti", 40), ("Pi", 50), ("Ei", 60)];
    let (num, shift) = suffixes
        .iter()
        .find(|(s, _)| input.ends_with(s))
        .map(|(s, sh)| (&input[..input.len() - s.len()], *sh))
        .ok_or(())?;
    let num = num.trim_start_matches(['+', '-']);
    let int_part = num.split('.').next().unwrap_or("");
    let int_part = int_part.trim_start_matches('0');
    if int_part.len() > 20 {
        return Ok(true);
    }
    let v: u128 = if int_part.is_empty() { 0 } else { int_part.parse().map_err(|_| ())? };
    let has_frac = num.split('.').nth(1).is_some_and(|f| f.bytes().any(|c| c != b'0'));
    let scaled = v.checked_shl(shift).ok_or(())?;
    Ok(scaled > i64::MAX as u128 || (scaled == i64::MAX as u128 && has_frac))
}

/// Whether the written value had non-zero digits below 10^-9.
fn rounded_to_nano(input: &str, q: &Quantity) -> bool {
    // Re-derive the exact written value with the same decimal machinery and
    // compare: the parsed value differs from the written one only by rounding
    // (or the BinarySI cap, or exponent truncation, reported separately).
    let (_, digits, exp) = q.decimal_parts();
    let _ = digits;
    if exp < -9 {
        return false; // cannot happen: parsed values are multiples of 1n
    }
    match written_exact(input) {
        Some((neg, wdigits, wexp)) => {
            let (qneg, qdigits, qexp) = q.decimal_parts();
            !(neg == qneg && wdigits == qdigits && wexp == qexp) && wexp < -9
        }
        None => false,
    }
}

/// Exact decimal value of a DecimalSI / DecimalExponent string as
/// (negative, digits without trailing zeros, power of ten); None for BinarySI.
fn written_exact(input: &str) -> Option<(bool, String, i64)> {
    let b = input.as_bytes();
    let mut i = 0;
    let neg = match b.first() {
        Some(b'-') => {
            i = 1;
            true
        }
        Some(b'+') => {
            i = 1;
            false
        }
        _ => false,
    };
    let mut digits = String::new();
    let mut frac = 0i64;
    let mut seen_dot = false;
    while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !seen_dot)) {
        if b[i] == b'.' {
            seen_dot = true;
        } else {
            digits.push(b[i] as char);
            if seen_dot {
                frac += 1;
            }
        }
        i += 1;
    }
    let suffix = &input[i..];
    let e: i64 = match suffix {
        "" => 0,
        "n" => -9,
        "u" => -6,
        "m" => -3,
        "k" => 3,
        "M" => 6,
        "G" => 9,
        "T" => 12,
        "P" => 15,
        "E" => 18,
        _ if suffix.len() > 1 && (suffix.starts_with('e') || suffix.starts_with('E')) => {
            i64::from(crate::quantity::go_parse_int64(&suffix.as_bytes()[1..])? as i32)
        }
        _ => return None,
    };
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        return Some((false, String::from("0"), 0));
    }
    let tz = trimmed.len() - trimmed.trim_end_matches('0').len();
    let core = String::from(trimmed.trim_end_matches('0'));
    Some((neg, core, e - frac + tz as i64))
}
