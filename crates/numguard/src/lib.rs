//! `numguard` — a zero-dependency **strict** integer-string parser plus a
//! detector for integer strings that Go, Python, Node and C parse into
//! *different* values (or that one accepts and another rejects). Parsing a
//! user-supplied field like `limit=10` as an integer is one of the most common
//! operations in any backend, and the standard parsers disagree in ways an
//! attacker can exploit: a validator that reads one integer, a service that
//! reads another.
//!
//! From 4-way differential testing (research/round19) of
//! `strconv.Atoi`/`ParseInt`, Python `int()`, Node `parseInt`/`Number`, and C
//! `strtol`:
//!
//! | input                     | Go Atoi | Python int() | Node parseInt | C strtol |
//! |---------------------------|---------|--------------|---------------|----------|
//! | `010`                     | 10      | 10           | 10            | **8** (octal, base 0) |
//! | `10abc`                   | error   | error        | **10**        | **10** (truncate) |
//! | ` 10 `                    | error   | 10           | 10            | 10 |
//! | `١٢٣` (Arabic-Indic)      | error   | **123**      | NaN           | error |
//! | `9999999999999999999999`  | error   | **exact**    | `1e22` (float)| `LONG_MAX` (saturates) |
//! | `` (empty)                | error   | error        | NaN / `Number`=**0** | error |
//!
//! Use [`parse_strict`] to get the one unambiguous answer (it rejects anything
//! the parsers would read differently), and [`hazards`] to explain *why* a
//! string is risky before another layer sees it.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// Why a strict parse was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumError {
    /// Empty or whitespace-only input.
    Empty,
    /// A byte that is not an ASCII digit or a single leading sign.
    InvalidDigit,
    /// A leading zero before more digits (ambiguous: decimal vs octal).
    LeadingZero,
    /// Magnitude does not fit in `i64`.
    Overflow,
}

/// Parse a canonical base-10 `i64`: optional single `+`/`-`, ASCII digits only,
/// no surrounding whitespace, no leading zeros (except `0` itself), no radix
/// prefix, no separators, overflow-checked. Rejects anything ambiguous across
/// parsers — the safe choice for untrusted input.
pub fn parse_strict(s: &[u8]) -> Result<i64, NumError> {
    if s.is_empty() {
        return Err(NumError::Empty);
    }
    let (neg, m) = match s[0] {
        b'+' => (false, &s[1..]),
        b'-' => (true, &s[1..]),
        _ => (false, s),
    };
    if m.is_empty() {
        return Err(NumError::Empty);
    }
    if m[0] == b'0' && m.len() > 1 {
        return Err(NumError::LeadingZero);
    }
    let mut mag: u64 = 0;
    for &b in m {
        if !b.is_ascii_digit() {
            return Err(NumError::InvalidDigit);
        }
        mag = mag
            .checked_mul(10)
            .and_then(|v| v.checked_add((b - b'0') as u64))
            .ok_or(NumError::Overflow)?;
    }
    if neg {
        // allow down to i64::MIN == -(2^63)
        if mag > (i64::MAX as u64) + 1 {
            return Err(NumError::Overflow);
        }
        if mag == (i64::MAX as u64) + 1 {
            return Ok(i64::MIN);
        }
        Ok(-(mag as i64))
    } else {
        if mag > i64::MAX as u64 {
            return Err(NumError::Overflow);
        }
        Ok(mag as i64)
    }
}

/// A class of cross-parser divergence in an integer string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// Empty / whitespace-only: `Number("")` is `0`, others reject.
    Empty,
    /// Surrounding whitespace: Python/Node/C strip and accept; Go `Atoi` rejects.
    Whitespace,
    /// Leading zero then a nonzero digit (`010`): C and base-0 parsers read octal.
    LeadingZeroOctal,
    /// `0x`/`0o`/`0b` prefix: value depends on which parser/base is used.
    RadixPrefix,
    /// A numeric prefix followed by junk (`10abc`): C `strtol` and JS `parseInt` truncate.
    TrailingGarbage,
    /// A non-ASCII byte: Python `int()` accepts Unicode decimal digits; others reject.
    NonAsciiDigit,
    /// Magnitude beyond `i64`: Python exact, Go error, Node float, C saturates.
    Overflow,
    /// A `_` digit separator: Python & Go base-0 accept, JS `parseInt`/C truncate.
    Underscore,
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0x0B)
}

/// Detect cross-parser divergence hazards in an integer string. Deduplicated
/// and sorted. Empty when the string is parsed identically by Go/Python/Node/C
/// (including the case where all of them reject it).
pub fn hazards(s: &[u8]) -> Vec<Hazard> {
    let mut out: Vec<Hazard> = Vec::new();

    // trim ASCII whitespace
    let mut lo = 0;
    let mut hi = s.len();
    while lo < hi && is_ascii_ws(s[lo]) {
        lo += 1;
    }
    while hi > lo && is_ascii_ws(s[hi - 1]) {
        hi -= 1;
    }
    let had_ws = lo != 0 || hi != s.len();
    let t = &s[lo..hi];

    if t.is_empty() {
        out.push(Hazard::Empty);
        return out;
    }
    if had_ws {
        out.push(Hazard::Whitespace);
    }

    // non-ASCII anywhere in the core: Python may read Unicode digits
    if t.iter().any(|&b| b >= 0x80) {
        out.push(Hazard::NonAsciiDigit);
        out.sort();
        out.dedup();
        return out;
    }

    // strip one leading sign
    let m = match t[0] {
        b'+' | b'-' => &t[1..],
        _ => t,
    };
    if m.is_empty() {
        out.sort();
        out.dedup();
        return out;
    }

    // radix prefix
    if m.len() >= 2 && m[0] == b'0' && matches!(m[1], b'x' | b'X' | b'o' | b'O' | b'b' | b'B') {
        out.push(Hazard::RadixPrefix);
        out.sort();
        out.dedup();
        return out;
    }

    if m.contains(&b'_') {
        out.push(Hazard::Underscore);
        out.sort();
        out.dedup();
        return out;
    }

    let digit_prefix = m.iter().take_while(|b| b.is_ascii_digit()).count();
    if digit_prefix == 0 {
        // no numeric prefix at all (e.g. "abc"): everyone rejects — convergent
        out.sort();
        out.dedup();
        return out;
    }
    if digit_prefix < m.len() {
        out.push(Hazard::TrailingGarbage);
        out.sort();
        out.dedup();
        return out;
    }

    // all ASCII digits: leading-zero octal?
    if m.len() > 1 && m[0] == b'0' && m.iter().any(|&b| b != b'0') {
        out.push(Hazard::LeadingZeroOctal);
        out.sort();
        out.dedup();
        return out;
    }

    // pure decimal integer: does it overflow i64?
    if parse_strict(t) == Err(NumError::Overflow) {
        out.push(Hazard::Overflow);
    }
    out.sort();
    out.dedup();
    out
}

/// True if Go/Python/Node/C would not all read `s` the same way.
pub fn is_divergent(s: &[u8]) -> bool {
    !hazards(s).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_parses_canonical() {
        assert_eq!(parse_strict(b"10"), Ok(10));
        assert_eq!(parse_strict(b"+10"), Ok(10));
        assert_eq!(parse_strict(b"-10"), Ok(-10));
        assert_eq!(parse_strict(b"0"), Ok(0));
        assert_eq!(parse_strict(b"-0"), Ok(0));
        assert_eq!(parse_strict(b"9223372036854775807"), Ok(i64::MAX));
        assert_eq!(parse_strict(b"-9223372036854775808"), Ok(i64::MIN));
    }

    #[test]
    fn strict_rejects_ambiguous() {
        assert_eq!(parse_strict(b""), Err(NumError::Empty));
        assert_eq!(parse_strict(b" 10"), Err(NumError::InvalidDigit));
        assert_eq!(parse_strict(b"010"), Err(NumError::LeadingZero));
        assert_eq!(parse_strict(b"0000"), Err(NumError::LeadingZero));
        assert_eq!(parse_strict(b"10abc"), Err(NumError::InvalidDigit));
        assert_eq!(parse_strict(b"0x10"), Err(NumError::LeadingZero)); // leading 0 caught first
        assert_eq!(parse_strict(b"1_000"), Err(NumError::InvalidDigit));
        assert_eq!(parse_strict(b"9999999999999999999999"), Err(NumError::Overflow));
        assert_eq!(parse_strict(b"9223372036854775808"), Err(NumError::Overflow));
    }
}
