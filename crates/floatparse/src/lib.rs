//! `floatparse` — a zero-dependency **strict** float-string parser plus a
//! detector for float strings that Go, Python, Node and C parse into
//! *different* values (or that one accepts and another rejects). Parsing a
//! user-supplied decimal (a price, a coordinate, a config value) is pervasive,
//! and the standard parsers disagree in exploitable ways.
//!
//! From 4-way differential testing (research/round20) of
//! `strconv.ParseFloat`, Python `float()`, Node `Number`/`parseFloat` and C
//! `strtod`:
//!
//! | input        | Go           | Python  | Node `Number` | C `strtod` |
//! |--------------|--------------|---------|---------------|------------|
//! | `0x1p4`      | **16** (hex) | error   | NaN           | **16** (hex) |
//! | `inf`        | +Inf         | inf     | **NaN**       | inf        |
//! | `Infinity`   | +Inf         | inf     | Infinity      | inf        | (all agree)
//! | `1.5abc`     | error        | error   | NaN           | **1.5** (truncate) |
//! | `0b101`      | error        | error   | **5**         | 0 (truncate) |
//! | `1e999`      | **error**    | inf     | Infinity      | inf        |
//! | `` (empty)   | error        | error   | **0**         | error      |
//!
//! [`parse_strict`] returns the one unambiguous finite `f64` (rejecting anything
//! read differently); [`hazards`] explains why a string is risky.
//!
//! Distinct from `floatproof` (shortest-float *formatting*) and `numguard`
//! (*integer* strings): this is the float-*parsing* layer.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

/// Why a strict float parse was rejected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FloatError {
    /// Empty input.
    Empty,
    /// Not a canonical decimal float (hex, inf/nan, junk, separators, …).
    InvalidSyntax,
    /// Parses to a non-finite value (±inf) — overflow.
    Overflow,
}

/// Scan the longest valid canonical-decimal-float prefix of `s`
/// (`[+-]?(D+(.D*)?|.D+)([eE][+-]?D+)?`); returns bytes consumed (0 if none).
fn scan_float_prefix(s: &[u8]) -> usize {
    let len = s.len();
    let mut i = 0;
    if i < len && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let mut digits_before = 0usize;
    while i < len && s[i].is_ascii_digit() {
        i += 1;
        digits_before += 1;
    }
    let mut digits_after = 0usize;
    if i < len && s[i] == b'.' {
        i += 1;
        while i < len && s[i].is_ascii_digit() {
            i += 1;
            digits_after += 1;
        }
    }
    if digits_before == 0 && digits_after == 0 {
        return 0; // no mantissa digits (e.g. ".", "+", "abc")
    }
    // optional exponent, consumed only if it has at least one digit
    if i < len && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < len && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let mut exp_digits = 0usize;
        while j < len && s[j].is_ascii_digit() {
            j += 1;
            exp_digits += 1;
        }
        if exp_digits > 0 {
            i = j;
        }
    }
    i
}

/// Parse a canonical decimal `f64`: optional sign, decimal mantissa with an
/// optional single `.`, optional `e`/`E` exponent — ASCII only, no whitespace,
/// no hex, no `inf`/`nan`, no separators, no trailing junk, and the result must
/// be finite. Rejects anything the reference parsers read differently.
pub fn parse_strict(s: &[u8]) -> Result<f64, FloatError> {
    if s.is_empty() {
        return Err(FloatError::Empty);
    }
    let pl = scan_float_prefix(s);
    if pl == 0 || pl != s.len() {
        return Err(FloatError::InvalidSyntax);
    }
    // valid decimal grammar → core's parser yields the correct value
    let txt = core::str::from_utf8(s).map_err(|_| FloatError::InvalidSyntax)?;
    match txt.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        Ok(_) => Err(FloatError::Overflow),
        Err(_) => Err(FloatError::InvalidSyntax),
    }
}

/// A class of cross-parser divergence in a float string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// Empty / whitespace-only: `Number("")` is `0`, others reject.
    Empty,
    /// Surrounding whitespace: Python/Node/C accept, Go `ParseFloat` rejects.
    Whitespace,
    /// A `0x…p…` hex float: Go and C accept, Python and Node reject.
    HexFloat,
    /// A `0b`/`0o` prefix: `Number("0b101")` is `5`, others reject/truncate.
    RadixPrefix,
    /// A numeric prefix then junk (`1.5abc`, `1,5`): C `strtod`/JS `parseFloat` truncate.
    TrailingGarbage,
    /// A `_` separator: Python & Go accept, JS `parseFloat`/C truncate, `Number`→NaN.
    Underscore,
    /// An `inf`/`nan` token (except the exact `Infinity` spelling all accept):
    /// Node `Number` rejects what Go/Python/C accept.
    InfNan,
    /// Overflows `f64` to ±inf (`1e999`): Go flags a range error, others yield Infinity.
    Overflow,
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0x0B)
}

fn eq_ic(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.eq_ignore_ascii_case(y))
}

/// Detect cross-parser divergence hazards in a float string. Deduplicated and
/// sorted; empty when Go/Python/Node/C parse it identically (including all
/// rejecting it, and the exact `Infinity` spelling they all accept).
pub fn hazards(s: &[u8]) -> Vec<Hazard> {
    let mut out: Vec<Hazard> = Vec::new();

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

    let m = match t[0] {
        b'+' | b'-' => &t[1..],
        _ => t,
    };
    if m.is_empty() {
        return finish(out);
    }

    // inf/nan token — divergent unless it is exactly the JS-accepted "Infinity"
    if eq_ic(m, b"inf") || eq_ic(m, b"infinity") || eq_ic(m, b"nan") {
        if m != b"Infinity" {
            out.push(Hazard::InfNan);
        }
        return finish(out);
    }
    if m.len() >= 2 && m[0] == b'0' && (m[1] == b'x' || m[1] == b'X') {
        out.push(Hazard::HexFloat);
        return finish(out);
    }
    if m.len() >= 2 && m[0] == b'0' && matches!(m[1], b'b' | b'B' | b'o' | b'O') {
        out.push(Hazard::RadixPrefix);
        return finish(out);
    }
    if m.contains(&b'_') {
        out.push(Hazard::Underscore);
        return finish(out);
    }

    let pl = scan_float_prefix(m);
    if pl == 0 {
        return finish(out); // no numeric content: all reject (convergent)
    }
    if pl < m.len() {
        out.push(Hazard::TrailingGarbage);
        return finish(out);
    }
    // fully valid decimal float: overflow to inf is the only remaining divergence
    if let Err(FloatError::Overflow) = parse_strict(t) {
        out.push(Hazard::Overflow);
    }
    finish(out)
}

fn finish(mut out: Vec<Hazard>) -> Vec<Hazard> {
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
    fn strict_accepts_canonical() {
        assert_eq!(parse_strict(b"1.5"), Ok(1.5));
        assert_eq!(parse_strict(b"1e5"), Ok(100000.0));
        assert_eq!(parse_strict(b".5"), Ok(0.5));
        assert_eq!(parse_strict(b"1."), Ok(1.0));
        assert_eq!(parse_strict(b"00.5"), Ok(0.5));
        assert_eq!(parse_strict(b"-0.0"), Ok(-0.0));
    }

    #[test]
    fn strict_rejects() {
        assert_eq!(parse_strict(b""), Err(FloatError::Empty));
        assert_eq!(parse_strict(b" 1.5 "), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"0x1p4"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"inf"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"nan"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"1.5abc"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"1_000.5"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"1.5e"), Err(FloatError::InvalidSyntax));
        assert_eq!(parse_strict(b"1e999"), Err(FloatError::Overflow));
    }
}
