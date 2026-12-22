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
//! | `-0`                       | `-0.0`          | **`0`** (int)   | `-0.0`          |
//! | `[[[…` 9,999 levels deep   | read            | **error**       | read            |
//! | `[[[…` 10,001 levels deep  | **error**       | **error**       | read            |
//!
//! (Python is CPython 3.13; how deep it reads is another matter in other
//! versions, see [`NESTING_ALL_READ`].)
//!
//! `jsonguard` parses strictly (numbers kept as their exact source token, never
//! pre-rounded to `f64`) and flags any document that would diverge across those
//! three parsers, so a defender can reject it before two services disagree.
//!
//! A document arrives as bytes, and each reader first turns the bytes into text
//! its own way (research/round17/json/bytes, `tests/data/bytes-record.tsv`):
//! Python's `json.loads` of bytes and Node's `Response.json()` drop a UTF-8
//! byte order mark that Go refuses ([`Hazard::ByteOrderMark`]), and Python
//! alone reads UTF-16 and UTF-32 ([`Hazard::Utf16OrUtf32`]).
//!
//! The parser itself does not accept `NaN`/`Infinity` (they are not JSON); the
//! *detector* recognizes them so it can warn that Python would. [`parse`]
//! builds a value and reads [`MAX_DEPTH`] levels of nesting; [`validate`]
//! gives its verdict on a document of any depth without building one.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

mod bytes;
mod parse;
pub use parse::{parse, validate, Error, ErrorKind, Number, Value, MAX_DEPTH};

/// How a numeric literal behaves across Go/Python/Node.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NumberKind {
    /// Integer with |n| ≤ 2^53: exact in every parser.
    SafeInteger,
    /// Integer with |n| > 2^53: exact only in arbitrary-precision parsers
    /// (Python, which refuses more than 4,300 digits); Go and Node round it in
    /// `f64`, and where it is past the largest one (about 1.8e308) Go errors
    /// and Node yields `±Infinity`.
    UnsafeInteger,
    /// A finite value written with a fraction or an exponent. The parsers
    /// read the same one, negative zero (`-0.0`, `-0e5`) with its sign.
    Float,
    /// A fraction or an exponent, and a magnitude that overflows IEEE-754
    /// `f64`: Go errors, Python/Node yield `±Infinity`.
    Overflow,
    /// The integer `-0`: Go and Node read the `f64` `-0.0`, Python the integer
    /// `0`, which has no sign.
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

    if !has_frac && !has_exp {
        // Pure integer: compare |n| against 2^53 by decimal digits.
        let digits = strip_leading_zeros(body);
        return if neg && digits == b"0" {
            NumberKind::NegativeZero
        } else if digits_gt(digits, TWO_POW_53) {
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
    /// An integer beyond `f64`'s exact range: Python keeps it exact, Go/Node
    /// round it. Of one beyond `f64` altogether (about 1.8e308) Go makes an
    /// error and Node `Infinity`, and Python refuses one of more than 4,300
    /// digits (`sys.get_int_max_str_digits()`).
    UnsafeInteger,
    /// A number whose magnitude overflows `f64`: Go errors, Python/Node → Infinity.
    Overflow,
    /// A `NaN` or `Infinity` literal: Python accepts, Go and Node reject.
    NanInfinityLiteral,
    /// A lone (unpaired) UTF-16 surrogate in a string: Go → U+FFFD, Python/Node preserve.
    LoneSurrogate,
    /// The integer `-0`: Go and Node read `-0.0`, Python the integer `0`.
    /// (`-0.0` and `-0e5` are floats to Python as well, and all three keep
    /// the sign.)
    NegativeZero,
    /// Arrays and objects nested deeper than [`NESTING_ALL_READ`] levels:
    /// CPython 3.13 raises `RecursionError`, Go reads 10,000 levels and
    /// refuses the next, Node reads any depth.
    DeepNesting,
    /// A UTF-8 byte order mark (`EF BB BF`) before a document that is JSON
    /// after it. Python's `json.loads` of the bytes, a `TextDecoder`, fetch's
    /// `Response.json()` and Node's `require()` drop the mark and read the
    /// rest; Go's `encoding/json`, `JSON.parse` of `buffer.toString()` and
    /// Python's `json.loads` of a `str` refuse the document. Of two marks,
    /// `Response.json()` drops both and is the only one to read it.
    ByteOrderMark,
    /// JSON in UTF-16 or UTF-32. Python's `json.loads` of the bytes decodes
    /// them as UTF-16 or UTF-32 when they start with that encoding's byte
    /// order mark or, without one, have zero bytes where ASCII text in it
    /// would (`json.detect_encoding`), and reads the text; every other reader
    /// takes the bytes for UTF-8 and refuses them, but for Go's
    /// `json.Decoder` on a bare number: of `31 00 32 00`, which is 12 to
    /// Python, it reads the 1 and looks no further. The hazards of the text
    /// are not reported, as no other reader reads it.
    Utf16OrUtf32,
}

/// The deepest nesting Go, Python and Node all read: this many arrays and
/// objects open at once. A document that goes deeper is a
/// [`Hazard::DeepNesting`].
///
/// Measured, like the rest of the detector (research/round17/json, the
/// `nesting_*` probes): CPython 3.13's `json` reads 9,998 levels and raises
/// `RecursionError` at 9,999, Go's `encoding/json` reads 10,000 and refuses
/// 10,001 ("exceeded max depth"), Node's `JSON.parse` read every document
/// tried, the deepest of them 1,048,576 levels.
///
/// CPython's number is that of 3.13 on Linux, with `json.loads` called from
/// the top of a script. Its limit on C recursion (`Py_C_RECURSION_LIMIT`) is
/// 10,000 there and on macOS and 3,000 on Windows, so on Windows it stops near
/// 3,000; CPython 3.12.3 read 9,997 levels and CPython 3.11.18 read 995 (up to
/// 3.11 the limit is the interpreter's recursion limit, 1,000, less the depth
/// of the caller). From 3.14 on it goes by the stack that is left, and can
/// read more than that and less: CPython 3.14.6 read about 40,000 levels with
/// the usual 8 MiB of stack and about 4,800 with 1 MiB. A document meant for
/// every reader should stay far below this line: [`parse`] refuses past
/// [`MAX_DEPTH`] levels, [`validate`] says whether a deeper document is JSON,
/// and [`nesting`] tells how deep a document goes.
pub const NESTING_ALL_READ: usize = 9_998;

/// Scan a document for cross-parser divergence hazards. Deduplicated and sorted.
///
/// Lenient enough to recognize `NaN`/`Infinity` (which strict [`parse`] rejects),
/// so it can warn that Python would accept them. Scanning stops at the first
/// structural error, returning the hazards found up to that point.
///
/// A document nested to any depth is read, in time and memory in proportion to
/// its length and without using the call stack for it: [`MAX_DEPTH`] is the
/// strict parser's limit, not the detector's. Past [`NESTING_ALL_READ`] levels
/// the depth is itself a hazard.
///
/// The document is bytes, and before any of it is JSON each reader turns the
/// bytes into text its own way. A byte order mark that some readers drop
/// ([`Hazard::ByteOrderMark`]) is dropped here too, and what follows it is
/// scanned as they read it; bytes Python decodes as UTF-16 or UTF-32
/// ([`Hazard::Utf16OrUtf32`]) are decoded as it decodes them.
pub fn hazards(doc: &[u8]) -> Vec<Hazard> {
    let mut found: Vec<Hazard> = Vec::new();
    if let Some(wide) = bytes::wide(doc) {
        // Only Python reads the text. Every other reader takes the bytes for
        // UTF-8, where a zero byte or a UTF-16 byte order mark in the first
        // two is not JSON (to Go's Decoder a digit before the zero is a
        // number, and it does not look further: GAPS.md G29).
        let read_by_python = bytes::decode(doc, wide).is_some_and(|text| {
            let s = Scanner::read(&text, &mut Vec::new());
            // At any depth: how far down Python goes is up to its version.
            s.complete() && !s.python_refuses
        });
        if read_by_python {
            found.push(Hazard::Utf16OrUtf32);
        }
        return found;
    }
    let boms = bytes::leading_boms(doc);
    let rest = &doc[boms * bytes::BOM.len()..];
    let s = Scanner::read(rest, &mut found);
    // Who reads the document after its marks: Node, in one way or another,
    // unless NaN or Infinity stands in it; and after a single one Python,
    // which takes those and is particular about the bytes.
    let node = !found.contains(&Hazard::NanInfinityLiteral);
    let python = || boms == 1 && !s.python_refuses && bytes::python_decodes(rest);
    if boms > 0 && s.complete() && (node || python()) {
        found.push(Hazard::ByteOrderMark);
    }
    if s.deepest > NESTING_ALL_READ {
        found.push(Hazard::DeepNesting);
    }
    found.sort();
    found.dedup();
    found
}

/// How deep `doc` nests: the most arrays and objects open at once, `0` for a
/// document that is one scalar. Read as [`hazards`] reads it, so a document
/// that is not well-formed has the depth of what was read of it.
pub fn nesting(doc: &[u8]) -> usize {
    if let Some(wide) = bytes::wide(doc) {
        return bytes::decode(doc, wide).map_or(0, |text| Scanner::read(&text, &mut Vec::new()).deepest);
    }
    let boms = bytes::leading_boms(doc);
    Scanner::read(&doc[boms * bytes::BOM.len()..], &mut Vec::new()).deepest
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
    /// The most arrays and objects that were open at once.
    deepest: usize,
    /// Something was seen that no reader takes (where the scan goes on, it
    /// goes on as if it had not been there).
    broken: bool,
    /// Something was seen that Python's json module alone refuses: an integer
    /// of more than 4,300 digits (`sys.get_int_max_str_digits()`).
    python_refuses: bool,
}

impl<'a> Scanner<'a> {
    /// Scan the value at the start of `d` (after white space), and the white
    /// space after it.
    fn read(d: &'a [u8], out: &mut Vec<Hazard>) -> Self {
        let mut s = Scanner { d, i: 0, deepest: 0, broken: false, python_refuses: false };
        s.skip_ws();
        s.scan_value(out);
        s.skip_ws();
        s
    }

    /// The text was one value with nothing but white space after it, as far
    /// as this scanner sees: JSON, or JSON with `NaN`, `Infinity` and
    /// `-Infinity` where a value stands (which Python's json module reads).
    /// The scanner does not look at depth or at whether bytes are UTF-8.
    fn complete(&self) -> bool {
        !self.broken && self.i == self.d.len()
    }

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

    /// Scan one value with everything inside it.
    ///
    /// Arrays and objects nest as deep as the document likes, so the ones
    /// that are open are kept in a list (one byte each), not on the call
    /// stack: a document of nothing but `[` costs memory in proportion to its
    /// length and no stack. A container that goes wrong is left there and
    /// then; the one around it goes on if a `,` or its own closing bracket
    /// comes next, and is left too if not.
    fn scan_value(&mut self, out: &mut Vec<Hazard>) {
        enum Next {
            /// A value: a container to open, or a scalar.
            Value,
            /// A member of the innermost object, or its closing brace (which
            /// after a comma is a trailing comma, that no reader takes).
            Member { first: bool },
            /// An element of the innermost array, or its closing bracket.
            Element { first: bool },
            /// A value has ended: go on in the container it stands in.
            After,
        }
        let mut open: Vec<u8> = Vec::new();
        let mut next = Next::Value;
        loop {
            self.skip_ws();
            next = match next {
                Next::Value => match self.peek() {
                    Some(c @ (b'{' | b'[')) => {
                        self.i += 1;
                        open.push(if c == b'{' { b'}' } else { b']' });
                        self.deepest = self.deepest.max(open.len());
                        if c == b'{' {
                            Next::Member { first: true }
                        } else {
                            Next::Element { first: true }
                        }
                    }
                    _ => {
                        self.scan_scalar(out);
                        Next::After
                    }
                },
                Next::Member { first } => match self.peek() {
                    Some(b'}') => {
                        self.broken |= !first;
                        self.i += 1;
                        open.pop();
                        Next::After
                    }
                    Some(b'"') => {
                        self.scan_string(out); // key
                        self.skip_ws();
                        if self.peek() == Some(b':') {
                            self.i += 1;
                            Next::Value
                        } else {
                            open.pop(); // malformed: stop
                            self.broken = true;
                            Next::After
                        }
                    }
                    _ => {
                        open.pop(); // malformed: stop
                        self.broken = true;
                        Next::After
                    }
                },
                Next::Element { first } => {
                    if self.peek() == Some(b']') {
                        self.broken |= !first;
                        self.i += 1;
                        open.pop();
                        Next::After
                    } else {
                        Next::Value
                    }
                }
                Next::After => {
                    let Some(&close) = open.last() else { return };
                    match self.peek() {
                        Some(b',') => {
                            self.i += 1;
                            if close == b'}' {
                                Next::Member { first: false }
                            } else {
                                Next::Element { first: false }
                            }
                        }
                        Some(c) if c == close => {
                            self.i += 1;
                            open.pop();
                            Next::After
                        }
                        _ => {
                            open.pop(); // malformed: stop
                            self.broken = true;
                            Next::After
                        }
                    }
                }
            };
        }
    }

    /// A value that holds no other: a string, a literal or a number.
    fn scan_scalar(&mut self, out: &mut Vec<Hazard>) {
        match self.peek() {
            Some(b'"') => self.scan_string(out),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(b'N') => {
                if self.eat(b"NaN") {
                    out.push(Hazard::NanInfinityLiteral);
                } else {
                    self.broken = true;
                }
            }
            Some(b'I') => {
                if self.eat(b"Infinity") {
                    out.push(Hazard::NanInfinityLiteral);
                } else {
                    self.broken = true;
                }
            }
            Some(b'-') if self.d[self.i..].starts_with(b"-Infinity") => {
                self.eat(b"-Infinity");
                out.push(Hazard::NanInfinityLiteral);
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.scan_number(out),
            _ => self.broken = true,
        }
    }

    fn literal(&mut self, lit: &[u8]) {
        if !self.eat(lit) {
            self.broken = true;
        }
    }

    fn scan_string(&mut self, out: &mut Vec<Hazard>) {
        if self.peek() != Some(b'"') {
            return;
        }
        self.i += 1;
        let mut pending_high = false;
        let mut closed = false;
        while self.i < self.d.len() {
            match self.d[self.i] {
                b'"' => {
                    self.i += 1;
                    closed = true;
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
                    // `\u` without four hex digits is wrong too.
                    self.broken |= !matches!(self.d.get(self.i + 1), Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't'));
                    self.i += 2; // skip escape
                }
                byte => {
                    if pending_high {
                        out.push(Hazard::LoneSurrogate);
                        pending_high = false;
                    }
                    self.broken |= byte < 0x20; // a control character
                    self.i += 1;
                }
            }
        }
        self.broken |= !closed;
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
        self.broken |= !is_json_number(tok);
        let digits = tok.strip_prefix(b"-").unwrap_or(tok);
        self.python_refuses |= digits.len() > 4_300 && digits.iter().all(u8::is_ascii_digit);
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

/// `tok` is a number as JSON writes one (RFC 8259, section 6).
fn is_json_number(tok: &[u8]) -> bool {
    let digits = |i: &mut usize| {
        let start = *i;
        while tok.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    let mut i = usize::from(tok.first() == Some(&b'-'));
    match tok.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if tok.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    }
    if matches!(tok.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(tok.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == tok.len()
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
    fn json_numbers() {
        for tok in ["0", "-0", "1", "-12", "0.5", "1e5", "1E+5", "-1.25e-3", "9007199254740993"] {
            assert!(is_json_number(tok.as_bytes()), "{tok}");
        }
        for tok in ["", "-", "01", "-01", "1.", ".5", "1e", "1e+", "1.5.3", "1e5e5", "+1", "1-2", "--1", "0x1"] {
            assert!(!is_json_number(tok.as_bytes()), "{tok}");
        }
    }

    #[test]
    fn complete_is_one_value_and_nothing_else() {
        let complete = |doc: &str| Scanner::read(doc.as_bytes(), &mut Vec::new()).complete();
        for doc in ["1", " {} ", "[]", "[1,[2,{\"a\":null}],\"x\\n\\u00e9\"]", "{\"a\":NaN,\"b\":-Infinity}", "\"\\ud800\""] {
            assert!(complete(doc), "{doc}");
        }
        for doc in ["", " ", "{", "[1,]", "{\"a\":1,}", "[1 2]", "{\"a\"}", "{1:2}", "tru", "nul", "NaNx", "1.5.3", "01", "\"a", "\"\\x\"", "\"\\u12\"", "\"a\tb\"", "1 2", "[1]]", "{}x"] {
            assert!(!complete(doc), "{doc}");
        }
    }

    #[test]
    fn classify_floats_and_special() {
        assert_eq!(classify_number(b"0.1"), NumberKind::Float);
        assert_eq!(classify_number(b"1.0000000000000002"), NumberKind::Float);
        assert_eq!(classify_number(b"1e3"), NumberKind::Float);
        assert_eq!(classify_number(b"1e999"), NumberKind::Overflow);
        assert_eq!(classify_number(b"-1e999"), NumberKind::Overflow);
        assert_eq!(classify_number(b"0"), NumberKind::SafeInteger); // +0 is safe int
        // Python has no integer -0; as a float it has one, like Go and Node.
        assert_eq!(classify_number(b"-0"), NumberKind::NegativeZero);
        for float in ["-0.0", "-0.000", "-0e5", "-0E-3", "-0.0e+7", "-1e-999"] {
            assert_eq!(classify_number(float.as_bytes()), NumberKind::Float, "{float}");
        }
    }
}
