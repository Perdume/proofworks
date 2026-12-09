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
mod ranges;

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

    /// Canonical infix form: a valid SPDX expression with `AND`/`OR`/`WITH`
    /// upper-cased, single spaces, and only the parentheses the tree needs.
    /// Every spelling that parses to the same tree gets the same string, and
    /// `parse(&e.infix()) == Ok(e)` (operands are never reordered).
    ///
    /// ```
    /// let e = spdx::parse("((MIT) or (Apache-2.0 and BSD-3-Clause))").unwrap();
    /// assert_eq!(e.infix(), "MIT OR Apache-2.0 AND BSD-3-Clause");
    /// let e = spdx::parse("(MIT OR ISC) and GPL-2.0+ with Classpath-exception-2.0").unwrap();
    /// assert_eq!(e.infix(), "(MIT OR ISC) AND GPL-2.0+ WITH Classpath-exception-2.0");
    /// ```
    pub fn infix(&self) -> String {
        let mut s = String::new();
        self.write_infix(&mut s);
        s
    }

    fn write_infix(&self, out: &mut String) {
        // AND binds tighter than OR, and both are right-associative, so a
        // left operand needs parentheses when it is the same or a looser
        // operator, and a right operand only when it is looser.
        fn child(e: &Expr, parens: bool, out: &mut String) {
            if parens {
                out.push('(');
                e.write_infix(out);
                out.push(')');
            } else {
                e.write_infix(out);
            }
        }
        match self {
            Expr::And(l, r) => {
                child(l, !matches!(**l, Expr::Simple { .. }), out);
                out.push_str(" AND ");
                child(r, matches!(**r, Expr::Or(..)), out);
            }
            Expr::Or(l, r) => {
                child(l, matches!(**l, Expr::Or(..)), out);
                out.push_str(" OR ");
                child(r, false, out);
            }
            Expr::Simple { id, plus, exception } => {
                out.push_str(id);
                if *plus {
                    out.push('+');
                }
                if let Some(e) = exception {
                    out.push_str(" WITH ");
                    out.push_str(e);
                }
            }
        }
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
    /// spdx-expression-parse 3.0.1 rules (what spdx-satisfies 6.0.1 uses):
    /// `AND`/`OR`/`WITH` are matched case-sensitively.
    legacy: bool,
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

    /// Read a case-insensitive keyword prefix at the cursor (case-sensitive
    /// under the 3.0.1 rules).
    fn read_ci(&mut self, word: &[u8]) -> bool {
        let end = self.index + word.len();
        let hit = end <= self.src.len()
            && if self.legacy { &self.src[self.index..end] == word } else { self.src[self.index..end].eq_ignore_ascii_case(word) };
        if hit {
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
    /// spdx-expression-parse 3.0.1 rules: no `WITH` after a LicenseRef.
    legacy: bool,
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
                let exception = if self.legacy { None } else { self.parse_with()? };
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
    parse_with_rules(source, false)
}

/// `legacy`: the spdx-expression-parse 3.0.1 grammar that spdx-satisfies
/// 6.0.1 parses with (upper-case operators only, no `LicenseRef-x WITH e`).
fn parse_with_rules(source: &str, legacy: bool) -> Result<Expr, ParseError> {
    let tokens = Scanner {
        src: source.as_bytes(),
        index: 0,
        legacy,
    }
    .scan()?;
    Parser { tokens, index: 0, legacy }.parse()
}

/// `true` if `source` is a valid SPDX license expression.
pub fn is_valid(source: &str) -> bool {
    parse(source).is_ok()
}

/// Parse then re-emit the canonical S-expression, or `None` if invalid.
pub fn canonical(source: &str) -> Option<String> {
    parse(source).ok().map(|e| e.canonical())
}

/// Parse then re-emit the canonical infix form ([`Expr::infix`]), or `None`
/// if invalid.
///
/// ```
/// assert_eq!(spdx::infix("( MIT  or  Apache-2.0 )").as_deref(), Some("MIT OR Apache-2.0"));
/// assert_eq!(spdx::infix("MIT OR"), None);
/// ```
pub fn infix(source: &str) -> Option<String> {
    parse(source).ok().map(|e| e.infix())
}

/// Whether `id` is a known SPDX license identifier (current or deprecated).
pub fn is_known_license(id: &str) -> bool {
    is_license(id)
}

/// Whether `id` is a known SPDX license exception identifier.
pub fn is_known_exception(id: &str) -> bool {
    is_exception(id)
}

/// Whether `id` is a deprecated SPDX license identifier. npm still accepts
/// these, but the SPDX list replaces them: `GPL-3.0` with `GPL-3.0-only` or
/// `GPL-3.0-or-later`, `GPL-2.0-with-classpath-exception` with
/// `GPL-2.0-only WITH Classpath-exception-2.0`.
///
/// ```
/// assert!(spdx::is_known_license("GPL-3.0") && spdx::is_deprecated_license("GPL-3.0"));
/// assert!(!spdx::is_deprecated_license("GPL-3.0-only"));
/// ```
pub fn is_deprecated_license(id: &str) -> bool {
    data::DEPRECATED.binary_search_by(|x| (*x).cmp(id)).is_ok()
}

/// Every license identifier the parser accepts (current and deprecated),
/// sorted by byte order. Useful to suggest the right spelling of an unknown id.
pub fn license_ids() -> &'static [&'static str] {
    data::LICENSES
}

/// Every license exception identifier the parser accepts, sorted by byte order.
pub fn exception_ids() -> &'static [&'static str] {
    data::EXCEPTIONS
}

// ---------------------------------------------------------------------------
// Satisfaction — "does this expression satisfy a policy of approved licenses?"
// A faithful port of npm `spdx-satisfies` v6.0.1 (spdx-compare 1.0.0 +
// spdx-ranges 2.1.1), the standard license-policy check.
// ---------------------------------------------------------------------------

/// JS spdx-satisfies `endsWith`: the *first* occurrence of `suffix` is at the end.
fn ends_with_once(s: &str, suffix: &str) -> bool {
    match s.find(suffix) {
        Some(i) => i == s.len() - suffix.len(),
        None => false,
    }
}

/// Rewrite `X-or-later` to `X` + `plus`, and `X-only` to `X` (no `plus`), in
/// place, mirroring `replaceGPLOnlyOrLaterWithRanges`.
fn replace_gpl(e: &mut Expr) {
    match e {
        Expr::Simple { id, plus, .. } => {
            if ends_with_once(id, "-or-later") {
                id.truncate(id.len() - "-or-later".len());
                *plus = true;
            } else if ends_with_once(id, "-only") {
                id.truncate(id.len() - "-only".len());
                *plus = false;
            }
        }
        Expr::And(l, r) | Expr::Or(l, r) => {
            replace_gpl(l);
            replace_gpl(r);
        }
    }
}

/// Expand to disjunctive normal form: a list of AND-groups (OR'd together),
/// each a list of simple licenses, in spdx-satisfies' order: groups as the
/// expansion produces them (left operand outer), and within a group the
/// licenses de-duplicated and sorted by their key (`license[+][WITH exc]`).
/// The order decides which comparison runs first, and so whether npm throws.
fn expand(e: &Expr) -> Vec<Vec<Expr>> {
    let mut groups = expand_inner(e);
    for g in &mut groups {
        g.sort_by_key(license_key);
        g.dedup_by_key(|x| license_key(x));
    }
    groups
}

fn expand_inner(e: &Expr) -> Vec<Vec<Expr>> {
    match e {
        Expr::Or(l, r) => {
            let mut v = expand_inner(l);
            v.append(&mut expand_inner(r));
            v
        }
        Expr::And(l, r) => {
            let left = expand_inner(l);
            let right = expand_inner(r);
            let mut out = Vec::new();
            for lg in &left {
                for rg in &right {
                    let mut g = lg.clone();
                    g.extend(rg.iter().cloned());
                    out.push(g);
                }
            }
            out
        }
        Expr::Simple { .. } => alloc::vec![alloc::vec![e.clone()]],
    }
}

/// spdx-satisfies' `licenseString` (note: no space before `WITH`).
fn license_key(e: &Expr) -> String {
    let mut s = String::new();
    if let Expr::Simple { id, plus, exception } = e {
        s.push_str(id);
        if *plus {
            s.push('+');
        }
        if let Some(x) = exception {
            s.push_str("WITH ");
            s.push_str(x);
        }
    }
    s
}

fn element_index(range: &[&[&str]], lic: &str) -> Option<usize> {
    range.iter().position(|el| el.contains(&lic))
}

/// `a` ranks strictly higher than `b` in some GPL-family range.
fn range_gt(a: &str, b: &str) -> bool {
    ranges::RANGES.iter().any(|r| match (element_index(r, a), element_index(r, b)) {
        (Some(ia), Some(ib)) => ia > ib,
        _ => false,
    })
}

/// `a` and `b` rank equally (same element) in some range.
fn range_eq(a: &str, b: &str) -> bool {
    ranges::RANGES.iter().any(|r| match (element_index(r, a), element_index(r, b)) {
        (Some(ia), Some(ib)) => ia == ib,
        _ => false,
    })
}

fn ranges_are_compatible(a: &str, b: &str) -> bool {
    a == b
        || ranges::RANGES
            .iter()
            .any(|r| element_index(r, a).is_some() && element_index(r, b).is_some())
}

/// `id` is at or above `range` in version order (spdx-satisfies'
/// `identifierInRange`). When the ids differ it asks spdx-compare, which
/// parses both and throws unless each is a simple license: an id that the
/// `-only`/`-or-later` rewrite turned into a non-id
/// (`GFDL-1.2-invariants-or-later` -> `GFDL-1.2-invariants`) makes npm throw.
fn identifier_at_or_above(id: &str, range: &str) -> Result<bool, ParseError> {
    if id == range {
        return Ok(true);
    }
    for x in [id, range] {
        match parse_with_rules(x, true)? {
            Expr::Simple { .. } => {}
            _ => return Err(ParseError),
        }
    }
    Ok(range_gt(id, range) || range_eq(id, range))
}

fn simple_parts(e: &Expr) -> Option<(&str, bool, Option<&str>)> {
    if let Expr::Simple { id, plus, exception } = e {
        Some((id.as_str(), *plus, exception.as_deref()))
    } else {
        None
    }
}

fn licenses_are_compatible(first: &Expr, second: &Expr) -> Result<bool, ParseError> {
    let (fl, fp, fe) = match simple_parts(first) {
        Some(x) => x,
        None => return Ok(false),
    };
    let (sl, sp, se) = match simple_parts(second) {
        Some(x) => x,
        None => return Ok(false),
    };
    if fe != se {
        return Ok(false);
    }
    match (fp, sp) {
        (true, true) => Ok(ranges_are_compatible(fl, sl)),
        (false, true) => identifier_at_or_above(fl, sl),
        (true, false) => identifier_at_or_above(sl, fl),
        (false, false) => Ok(fl == sl),
    }
}

/// Does `expression` satisfy a policy consisting of the `approved` licenses?
///
/// Returns `Ok(true)`/`Ok(false)` as npm `spdx-satisfies` would, and
/// `Err(ParseError)` when the oracle would throw — an invalid `expression`, an
/// invalid approved license, or an approved license that is itself an `AND`/`OR`
/// expression (approved licenses must be simple).
///
/// spdx-satisfies 6.0.1 parses with spdx-expression-parse **3.0.1**, which is
/// stricter than the 5.0.0 grammar of [`parse`]: `and`/`or`/`with` must be
/// upper-case and a `LicenseRef-` cannot take `WITH`. Such input is valid for
/// [`parse`] but makes `satisfies` fail, as it does in npm.
///
/// ```
/// assert!(spdx::is_valid("MIT or ISC"));
/// assert!(spdx::satisfies("MIT or ISC", &["MIT"]).is_err());
/// assert_eq!(spdx::satisfies("MIT OR ISC", &["MIT"]), Ok(true));
/// ```
///
/// ```
/// assert_eq!(spdx::satisfies("MIT", &["ISC", "MIT"]), Ok(true));
/// assert_eq!(spdx::satisfies("GPL-3.0", &["GPL-2.0-or-later"]), Ok(true));
/// assert_eq!(spdx::satisfies("GPL-2.0", &["GPL-3.0-or-later"]), Ok(false));
/// assert!(spdx::satisfies("MIT", &["MIT OR ISC"]).is_err());
/// ```
pub fn satisfies(expression: &str, approved: &[&str]) -> Result<bool, ParseError> {
    let mut parsed = parse_with_rules(expression, true)?;
    replace_gpl(&mut parsed);
    let groups = expand(&parsed);

    let mut approved_simple: Vec<Expr> = Vec::with_capacity(approved.len());
    for l in approved {
        let mut a = parse_with_rules(l, true)?;
        replace_gpl(&mut a);
        match a {
            Expr::Simple { .. } => approved_simple.push(a),
            _ => return Err(ParseError), // approved licenses cannot be AND/OR expressions
        }
    }

    // groups.some(g => g.every(el => approved.some(ap => compatible(el, ap)))),
    // short-circuiting exactly as JS does, so a throw happens only where npm's does
    for group in &groups {
        let mut all = true;
        for element in group {
            let mut any = false;
            for ap in &approved_simple {
                if licenses_are_compatible(element, ap)? {
                    any = true;
                    break;
                }
            }
            if !any {
                all = false;
                break;
            }
        }
        if all {
            return Ok(true);
        }
    }
    Ok(false)
}
