//! `spdx` — a zero-dependency SPDX **license-expression** parser and validator.
//!
//! An SPDX license expression is the value of the `license` field in every
//! `package.json`, every Cargo/Composer/Gem manifest, and the license field of
//! every SBOM (CycloneDX, SPDX). Examples:
//!
//! ```text
//! MIT
//! GPL-2.0-or-later
//! (MIT OR Apache-2.0) AND BSD-3-Clause
//! GPL-2.0 WITH Classpath-exception-2.0
//! LicenseRef-my-license
//! ```
//!
//! If a compliance gate accepts an expression that the next tool rejects — or
//! two tools parse the same expression into different trees — license policy
//! silently diverges. This crate is a faithful port of
//! [`spdx-expression-parse`](https://www.npmjs.com/package/spdx-expression-parse)
//! v5.0.0, the validator **npm itself** uses for `package.json`, with
//! `spdx-license-ids` 3.0.24 and `spdx-exceptions` 2.5.0. It reproduces that
//! parser's tokenizer and operator-precedence grammar exactly on 11,471
//! differential cases (see `tests/reference.rs`), including the fiddly parts:
//! case-insensitive `AND`/`OR`/`WITH` but case-sensitive license ids, the
//! "no space before `+`" rule, `WITH` binding only exception ids, `AND` binding
//! tighter than `OR` with right-associativity, parentheses as purely structural
//! grouping, and `LicenseRef-`/`DocumentRef-...:LicenseRef-` references.
//!
//! # Zero dependencies
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no external crates, builds
//! for `wasm32-unknown-unknown`. The `std` feature only gates the CLI. The
//! license/exception id sets are embedded (`src/data.rs`, generated from the
//! npm packages) and matched by binary search.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

mod data;

/// Maximum grammar nesting depth. Real SPDX expressions are a handful deep;
/// this only guards against a stack overflow on adversarial input (the npm
/// oracle fails such input too), and is far above anything in the corpus.
const MAX_DEPTH: usize = 2048;

/// A parsed SPDX license expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    /// A single license or license-ref, optionally `+` (only for a license id)
    /// and optionally `WITH <exception>`. For a reference, `id` is the whole
    /// string, e.g. `LicenseRef-x` or `DocumentRef-d:LicenseRef-x`.
    Simple {
        id: String,
        plus: bool,
        exception: Option<String>,
    },
    /// `left AND right` (binds tighter than `OR`, right-associative).
    And(Box<Expr>, Box<Expr>),
    /// `left OR right`.
    Or(Box<Expr>, Box<Expr>),
}

impl Expr {
    /// Canonical S-expression serialization (matches the oracle's AST exactly;
    /// parentheses in the source are structural and do not appear here).
    pub fn canonical(&self) -> String {
        let mut s = String::new();
        self.write_canonical(&mut s);
        s
    }

    fn write_canonical(&self, out: &mut String) {
        match self {
            Expr::And(l, r) => {
                out.push_str("(and ");
                l.write_canonical(out);
                out.push(' ');
                r.write_canonical(out);
                out.push(')');
            }
            Expr::Or(l, r) => {
                out.push_str("(or ");
                l.write_canonical(out);
                out.push(' ');
                r.write_canonical(out);
                out.push(')');
            }
            Expr::Simple { id, plus, exception } => {
                if let Some(e) = exception {
                    out.push('(');
                    out.push_str(id);
                    if *plus {
                        out.push('+');
                    }
                    out.push_str(" WITH ");
                    out.push_str(e);
                    out.push(')');
                } else {
                    out.push_str(id);
                    if *plus {
                        out.push('+');
                    }
                }
            }
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

/// Parsing failed (the expression is not a valid SPDX license expression).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError;

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid SPDX license expression")
    }
}

fn is_license(s: &str) -> bool {
    data::LICENSES.binary_search_by(|x| (*x).cmp(s)).is_ok()
}

fn is_exception(s: &str) -> bool {
    data::EXCEPTIONS.binary_search_by(|x| (*x).cmp(s)).is_ok()
}

#[inline]
fn is_idchar(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'.'
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    With,
    And,
    Or,
    LParen,
    RParen,
    Colon,
    Plus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Operator(Op),
    DocumentRef(String),
    LicenseRef(String),
    License(String),
    Exception(String),
}

// ---------------------------------------------------------------------------
// Scanner — a faithful port of spdx-expression-parse's scan.js.
// ---------------------------------------------------------------------------

struct Scanner<'a> {
    src: &'a [u8],
    index: usize,
}

impl<'a> Scanner<'a> {
    fn has_more(&self) -> bool {
        self.index < self.src.len()
    }

    /// Read an exact byte prefix at the cursor (case-sensitive).
    fn read_str(&mut self, value: &[u8]) -> bool {
        if self.src[self.index..].starts_with(value) {
            self.index += value.len();
            true
        } else {
            false
        }
    }

    /// Read a case-insensitive keyword prefix at the cursor.
    fn read_ci(&mut self, word: &[u8]) -> bool {
        let end = self.index + word.len();
        if end <= self.src.len() && self.src[self.index..end].eq_ignore_ascii_case(word) {
            self.index = end;
            true
        } else {
            false
        }
    }

    fn skip_whitespace(&mut self) {
        while self.index < self.src.len() && self.src[self.index] == b' ' {
            self.index += 1;
        }
    }

    /// Port of scan.js `idstring`: `read(/[A-Za-z0-9-.]+/)` is NOT anchored, so
    /// it finds the first id-char run anywhere in the remaining source and
    /// advances the cursor by that run's *length* (not its end offset).
    fn idstring(&mut self) -> Option<&'a [u8]> {
        let src = self.src;
        let n = src.len();
        let start = self.index;
        let mut p = start;
        while p < n && !is_idchar(src[p]) {
            p += 1;
        }
        if p >= n {
            return None;
        }
        let mut q = p;
        while q < n && is_idchar(src[q]) {
            q += 1;
        }
        self.index = start + (q - p);
        Some(&src[p..q])
    }

    fn operator(&mut self) -> Result<Option<Op>, ParseError> {
        // Ordering matters: WITH, AND, OR (case-insensitive prefixes), then the
        // single-char operators.
        if self.read_ci(b"WITH") {
            return Ok(Some(Op::With));
        }
        if self.read_ci(b"AND") {
            return Ok(Some(Op::And));
        }
        if self.read_ci(b"OR") {
            return Ok(Some(Op::Or));
        }
        let singles = [
            (b'(', Op::LParen),
            (b')', Op::RParen),
            (b':', Op::Colon),
            (b'+', Op::Plus),
        ];
        for (ch, op) in singles {
            if self.index < self.src.len() && self.src[self.index] == ch {
                self.index += 1;
                if ch == b'+' && self.index > 1 && self.src[self.index - 2] == b' ' {
                    return Err(ParseError); // space before `+`
                }
                return Ok(Some(op));
            }
        }
        Ok(None)
    }

    fn document_ref(&mut self) -> Result<Option<Tok>, ParseError> {
        if self.read_str(b"DocumentRef-") {
            match self.idstring() {
                Some(b) => Ok(Some(Tok::DocumentRef(bytes_to_string(b)))),
                None => Err(ParseError), // expected idstring
            }
        } else {
            Ok(None)
        }
    }

    fn license_ref(&mut self) -> Result<Option<Tok>, ParseError> {
        if self.read_str(b"LicenseRef-") {
            match self.idstring() {
                Some(b) => Ok(Some(Tok::LicenseRef(bytes_to_string(b)))),
                None => Err(ParseError),
            }
        } else {
            Ok(None)
        }
    }

    fn identifier(&mut self) -> Option<Tok> {
        let begin = self.index;
        if let Some(b) = self.idstring() {
            let s = bytes_to_string(b);
            if is_license(&s) {
                return Some(Tok::License(s));
            }
            if is_exception(&s) {
                return Some(Tok::Exception(s));
            }
        }
        self.index = begin;
        None
    }

    fn parse_token(&mut self) -> Result<Option<Tok>, ParseError> {
        if let Some(op) = self.operator()? {
            return Ok(Some(Tok::Operator(op)));
        }
        if let Some(t) = self.document_ref()? {
            return Ok(Some(t));
        }
        if let Some(t) = self.license_ref()? {
            return Ok(Some(t));
        }
        Ok(self.identifier())
    }

    fn scan(mut self) -> Result<Vec<Tok>, ParseError> {
        let mut tokens = Vec::new();
        while self.has_more() {
            self.skip_whitespace();
            if !self.has_more() {
                break;
            }
            match self.parse_token()? {
                Some(t) => tokens.push(t),
                None => return Err(ParseError), // unexpected character
            }
        }
        Ok(tokens)
    }
}

/// id-char runs are ASCII, so this never loses data; any stray non-UTF8 byte
/// cannot be an id-char and so is never part of `b`.
fn bytes_to_string(b: &[u8]) -> String {
    core::str::from_utf8(b).unwrap_or("").to_string()
}

// ---------------------------------------------------------------------------
// Parser — a faithful port of spdx-expression-parse's parse.js.
// ---------------------------------------------------------------------------

struct Parser {
    tokens: Vec<Tok>,
    index: usize,
}

impl Parser {
    fn token(&self) -> Option<&Tok> {
        self.tokens.get(self.index)
    }

    fn parse_operator(&mut self, op: Op) -> bool {
        if let Some(Tok::Operator(t)) = self.token() {
            if *t == op {
                self.index += 1;
                return true;
            }
        }
        false
    }

    fn parse_with(&mut self) -> Result<Option<String>, ParseError> {
        if self.parse_operator(Op::With) {
            if let Some(Tok::Exception(e)) = self.token() {
                let e = e.clone();
                self.index += 1;
                return Ok(Some(e));
            }
            return Err(ParseError); // expected exception after WITH
        }
        Ok(None)
    }

    fn parse_license_ref(&mut self) -> Result<Option<Expr>, ParseError> {
        let begin = self.index;
        let mut string = String::new();
        match self.token() {
            None => return Err(ParseError), // JS dereferences null here
            Some(Tok::DocumentRef(d)) => {
                let d = d.clone();
                self.index += 1;
                string.push_str("DocumentRef-");
                string.push_str(&d);
                string.push(':');
                if !self.parse_operator(Op::Colon) {
                    return Err(ParseError); // expected `:`
                }
            }
            Some(_) => {}
        }
        match self.token() {
            None => Err(ParseError), // unexpected end of input
            Some(Tok::LicenseRef(l)) => {
                let l = l.clone();
                self.index += 1;
                string.push_str("LicenseRef-");
                string.push_str(&l);
                let exception = self.parse_with()?;
                Ok(Some(Expr::Simple {
                    id: string,
                    plus: false,
                    exception,
                }))
            }
            Some(_) => {
                self.index = begin;
                Ok(None)
            }
        }
    }

    fn parse_license(&mut self) -> Result<Option<Expr>, ParseError> {
        if let Some(Tok::License(id)) = self.token() {
            let id = id.clone();
            self.index += 1;
            let plus = self.parse_operator(Op::Plus);
            let exception = self.parse_with()?;
            Ok(Some(Expr::Simple { id, plus, exception }))
        } else {
            Ok(None)
        }
    }

    fn parse_parenthesized(&mut self, depth: usize) -> Result<Option<Expr>, ParseError> {
        if !self.parse_operator(Op::LParen) {
            return Ok(None);
        }
        let expr = self.parse_expression(depth + 1)?;
        if !self.parse_operator(Op::RParen) {
            return Err(ParseError); // expected `)`
        }
        Ok(expr)
    }

    fn parse_atom(&mut self, depth: usize) -> Result<Option<Expr>, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError);
        }
        if let Some(e) = self.parse_parenthesized(depth)? {
            return Ok(Some(e));
        }
        if let Some(e) = self.parse_license_ref()? {
            return Ok(Some(e));
        }
        self.parse_license()
    }

    fn parse_and(&mut self, depth: usize) -> Result<Option<Expr>, ParseError> {
        let left = match self.parse_atom(depth)? {
            Some(e) => e,
            None => return Ok(None),
        };
        if !self.parse_operator(Op::And) {
            return Ok(Some(left));
        }
        match self.parse_and(depth + 1)? {
            Some(right) => Ok(Some(Expr::And(Box::new(left), Box::new(right)))),
            None => Err(ParseError), // expected expression
        }
    }

    fn parse_expression(&mut self, depth: usize) -> Result<Option<Expr>, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError);
        }
        let left = match self.parse_and(depth)? {
            Some(e) => e,
            None => return Ok(None),
        };
        if !self.parse_operator(Op::Or) {
            return Ok(Some(left));
        }
        match self.parse_expression(depth + 1)? {
            Some(right) => Ok(Some(Expr::Or(Box::new(left), Box::new(right)))),
            None => Err(ParseError),
        }
    }

    fn parse(mut self) -> Result<Expr, ParseError> {
        let node = self.parse_expression(0)?;
        match node {
            Some(e) if self.index >= self.tokens.len() => Ok(e),
            _ => Err(ParseError), // syntax error / leftover tokens
        }
    }
}

/// Parse an SPDX license expression into its AST.
pub fn parse(source: &str) -> Result<Expr, ParseError> {
    let tokens = Scanner {
        src: source.as_bytes(),
        index: 0,
    }
    .scan()?;
    Parser { tokens, index: 0 }.parse()
}

/// `true` if `source` is a valid SPDX license expression.
pub fn is_valid(source: &str) -> bool {
    parse(source).is_ok()
}

/// Parse then re-emit the canonical S-expression, or `None` if invalid.
pub fn canonical(source: &str) -> Option<String> {
    parse(source).ok().map(|e| e.canonical())
}

/// Whether `id` is a known SPDX license identifier (current or deprecated).
pub fn is_known_license(id: &str) -> bool {
    is_license(id)
}

/// Whether `id` is a known SPDX license exception identifier.
pub fn is_known_exception(id: &str) -> bool {
    is_exception(id)
}
