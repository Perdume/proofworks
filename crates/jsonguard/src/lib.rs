//! `jsonguard` — a zero-dependency **strict** JSON parser (RFC 8259) with a
//! **lossless number model** and a detector for JSON that Go, Python and Node
//! parse into *different* values. Those disagreements are a real
//! interoperability-vulnerability class: a large id read exactly by one service
//! and rounded by another, a `NaN` one service accepts and another rejects, a
//! lone surrogate one service sanitizes and another preserves.
//!
//! Findings (research/round17), from differential testing of Go
//! `encoding/json`, Python `json.loads` and Node `JSON.parse`:
//!
//! | input                      | Go              | Python          | Node            |
//! |----------------------------|-----------------|-----------------|-----------------|
//! | `9007199254740993` (2^53+1)| `…992` (f64)    | **exact**       | `…992` (f64)    |
//! | `100000000000000000001`    | `1e20` (f64)    | **exact**       | `…000` (f64)    |
//! | `1e999`                    | **error**       | `Infinity`      | `Infinity`      |
//! | `NaN` / `Infinity`         | **reject**      | **accept**      | **reject**      |
//! | `"\ud800"` (lone surrogate)| `U+FFFD`        | preserved       | preserved       |
//! | `-0`                       | `-0.0`          | `0`             | `0`             |
//!
//! `jsonguard` parses strictly (numbers kept as their exact source token, never
//! pre-rounded to `f64`) and flags any document that would diverge across those
//! three parsers, so a defender can reject it before two services disagree.
//!
//! The parser itself does not accept `NaN`/`Infinity` (they are not JSON); the
//! *detector* recognizes them so it can warn that Python would.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

mod parse;
pub use parse::{parse, Error, ErrorKind, Number, Value};

/// How a numeric literal behaves across Go/Python/Node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumberKind {
    /// Integer with |n| ≤ 2^53: exact in every parser.
    SafeInteger,
    /// Integer with |n| > 2^53: exact only in arbitrary-precision parsers
    /// (Python); Go and Node round it in `f64`.
    UnsafeInteger,
    /// A finite non-integer (or exponent-form) value. Ordinary floats agree
    /// across parsers; only overflow (below) and negative zero are hazards.
    Float,
    /// Magnitude overflows IEEE-754 `f64`: Go errors, Python/Node yield `±Infinity`.
    Overflow,
    /// Negative zero (`-0`, `-0.0`, `-0e5`): Go preserves `-0.0`, Python/Node give `0`.
    NegativeZero,
}

/// `2^53` as a 16-digit decimal string (`Number.MAX_SAFE_INTEGER + 1` boundary).
const TWO_POW_53: &[u8] = b"9007199254740992";

/// Classify a **syntactically valid** JSON number token (as produced by the
/// lexer). Pure and exact for the integer boundary; overflow uses `f64` parsing.
pub fn classify_number(tok: &[u8]) -> NumberKind {
    let (neg, body) = match tok.first() {
        Some(b'-') => (true, &tok[1..]),
        _ => (false, tok),
    };
    let has_frac = body.contains(&b'.');
    let has_exp = body.iter().any(|&b| b == b'e' || b == b'E');

    // Negative zero: sign '-' and the numeric value is exactly zero.
    if neg && is_zero_valued(body) {
        return NumberKind::NegativeZero;
    }

    if !has_frac && !has_exp {
        // Pure integer: compare |n| against 2^53 by decimal digits.
        let digits = strip_leading_zeros(body);
        return if digits_gt(digits, TWO_POW_53) {
            NumberKind::UnsafeInteger
        } else {
            NumberKind::SafeInteger
        };
    }

    // Has a fraction or exponent: a float. Detect f64 overflow exactly.
    if let Ok(s) = core::str::from_utf8(tok) {
        if let Ok(f) = s.parse::<f64>() {
            if f.is_infinite() {
                return NumberKind::Overflow;
            }
        } else {
            // Parsing failed only for gross magnitude; treat as overflow.
            return NumberKind::Overflow;
        }
    }
    NumberKind::Float
}

/// Is this digits/frac/exp body numerically zero (all significant digits 0)?
fn is_zero_valued(body: &[u8]) -> bool {
    // Up to the exponent marker, every digit must be 0.
    for &b in body {
        match b {
            b'e' | b'E' => break,
            b'0' | b'.' | b'+' | b'-' => {}
            _ => return false,
        }
    }
    true
}

fn strip_leading_zeros(d: &[u8]) -> &[u8] {
    let mut i = 0;
    while i + 1 < d.len() && d[i] == b'0' {
        i += 1;
    }
    &d[i..]
}

/// Compare two unsigned decimal digit strings: is `a` > `b`?
fn digits_gt(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return a.len() > b.len();
    }
    a > b
}

/// A class of cross-parser divergence found in a JSON document.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// An integer beyond `f64`'s exact range: Python keeps it exact, Go/Node round it.
    UnsafeInteger,
    /// A number whose magnitude overflows `f64`: Go errors, Python/Node → Infinity.
    Overflow,
    /// A `NaN` or `Infinity` literal: Python accepts, Go and Node reject.
    NanInfinityLiteral,
    /// A lone (unpaired) UTF-16 surrogate in a string: Go → U+FFFD, Python/Node preserve.
    LoneSurrogate,
    /// Negative zero: Go preserves `-0.0`, Python/Node give `0`.
    NegativeZero,
}

/// Scan a document for cross-parser divergence hazards. Deduplicated and sorted.
///
/// Lenient enough to recognize `NaN`/`Infinity` (which strict [`parse`] rejects),
/// so it can warn that Python would accept them. Scanning stops at the first
/// structural error, returning the hazards found up to that point.
pub fn hazards(doc: &[u8]) -> Vec<Hazard> {
    let mut found: Vec<Hazard> = Vec::new();
    let mut s = Scanner { d: doc, i: 0 };
    s.skip_ws();
    s.scan_value(&mut found);
    found.sort();
    found.dedup();
    found
}

/// True if any Go/Python/Node parser would read `doc` differently from another.
pub fn is_divergent(doc: &[u8]) -> bool {
    !hazards(doc).is_empty()
}

/// Lossy UTF-8 display of a decoded string value.
pub fn to_string_lossy(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|r| r.unwrap_or('\u{fffd}'))
        .collect()
}

// --- lenient hazard scanner -------------------------------------------------

struct Scanner<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> Scanner<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.d.len() && matches!(self.d[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.d.get(self.i).copied()
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        if self.d[self.i..].starts_with(lit) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    fn scan_value(&mut self, out: &mut Vec<Hazard>) {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.scan_object(out),
            Some(b'[') => self.scan_array(out),
            Some(b'"') => self.scan_string(out),
            Some(b't') => {
                self.eat(b"true");
            }
            Some(b'f') => {
                self.eat(b"false");
            }
            Some(b'n') => {
                self.eat(b"null");
            }
            Some(b'N') => {
                if self.eat(b"NaN") {
                    out.push(Hazard::NanInfinityLiteral);
                }
            }
            Some(b'I') => {
                if self.eat(b"Infinity") {
                    out.push(Hazard::NanInfinityLiteral);
                }
            }
            Some(b'-') if self.d[self.i..].starts_with(b"-Infinity") => {
                self.eat(b"-Infinity");
                out.push(Hazard::NanInfinityLiteral);
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.scan_number(out),
            _ => {}
        }
    }

    fn scan_object(&mut self, out: &mut Vec<Hazard>) {
        self.i += 1; // {
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'}') => {
                    self.i += 1;
                    return;
                }
                Some(b'"') => {}
                _ => return, // malformed: stop
            }
            self.scan_string(out); // key
            self.skip_ws();
            if self.peek() != Some(b':') {
                return;
            }
            self.i += 1;
            self.scan_value(out);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return;
                }
                _ => return,
            }
        }
    }

    fn scan_array(&mut self, out: &mut Vec<Hazard>) {
        self.i += 1; // [
        loop {
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return;
            }
            self.scan_value(out);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return;
                }
                _ => return,
            }
        }
    }

    fn scan_string(&mut self, out: &mut Vec<Hazard>) {
        if self.peek() != Some(b'"') {
            return;
        }
        self.i += 1;
        let mut pending_high = false;
        while self.i < self.d.len() {
            match self.d[self.i] {
                b'"' => {
                    self.i += 1;
                    break;
                }
                b'\\' => {
                    if self.d.get(self.i + 1) == Some(&b'u') {
                        if let Some(cu) = read_hex4(&self.d[self.i + 2..]) {
                            self.i += 6;
                            if (0xD800..=0xDBFF).contains(&cu) {
                                if pending_high {
                                    out.push(Hazard::LoneSurrogate);
                                }
                                pending_high = true;
                                continue;
                            } else if (0xDC00..=0xDFFF).contains(&cu) {
                                if !pending_high {
                                    out.push(Hazard::LoneSurrogate);
                                }
                                pending_high = false;
                                continue;
                            } else {
                                if pending_high {
                                    out.push(Hazard::LoneSurrogate);
                                }
                                pending_high = false;
                                continue;
                            }
                        }
                    }
                    if pending_high {
                        out.push(Hazard::LoneSurrogate);
                        pending_high = false;
                    }
                    self.i += 2; // skip escape
                }
                _ => {
                    if pending_high {
                        out.push(Hazard::LoneSurrogate);
                        pending_high = false;
                    }
                    self.i += 1;
                }
            }
        }
        if pending_high {
            out.push(Hazard::LoneSurrogate);
        }
    }

    fn scan_number(&mut self, out: &mut Vec<Hazard>) {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while self.i < self.d.len()
            && matches!(self.d[self.i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        {
            self.i += 1;
        }
        let tok = &self.d[start..self.i];
        if tok.is_empty() || tok == b"-" {
            return;
        }
        match classify_number(tok) {
            NumberKind::UnsafeInteger => out.push(Hazard::UnsafeInteger),
            NumberKind::Overflow => out.push(Hazard::Overflow),
            NumberKind::NegativeZero => out.push(Hazard::NegativeZero),
            NumberKind::SafeInteger | NumberKind::Float => {}
        }
    }
}

fn read_hex4(d: &[u8]) -> Option<u16> {
    if d.len() < 4 {
        return None;
    }
    let mut v: u16 = 0;
    for &b in &d[..4] {
        let n = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        v = (v << 4) | n as u16;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_integers() {
        assert_eq!(classify_number(b"0"), NumberKind::SafeInteger);
        assert_eq!(classify_number(b"9007199254740992"), NumberKind::SafeInteger); // 2^53
        assert_eq!(classify_number(b"9007199254740993"), NumberKind::UnsafeInteger); // 2^53+1
        assert_eq!(classify_number(b"-9007199254740993"), NumberKind::UnsafeInteger);
        assert_eq!(classify_number(b"100000000000000000001"), NumberKind::UnsafeInteger);
        assert_eq!(classify_number(b"999999999999999"), NumberKind::SafeInteger); // 15 digits
    }

    #[test]
    fn classify_floats_and_special() {
        assert_eq!(classify_number(b"0.1"), NumberKind::Float);
        assert_eq!(classify_number(b"1.0000000000000002"), NumberKind::Float);
        assert_eq!(classify_number(b"1e3"), NumberKind::Float);
        assert_eq!(classify_number(b"1e999"), NumberKind::Overflow);
        assert_eq!(classify_number(b"-1e999"), NumberKind::Overflow);
        assert_eq!(classify_number(b"-0"), NumberKind::NegativeZero);
        assert_eq!(classify_number(b"-0.0"), NumberKind::NegativeZero);
        assert_eq!(classify_number(b"0"), NumberKind::SafeInteger); // +0 is safe int
    }
}
