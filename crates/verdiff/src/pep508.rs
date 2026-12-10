//! PEP 508 dependency specifiers and environment markers as Python
//! `packaging` 26.3 reads them (the version pip 26.3 vendors).
//!
//! - [`Requirement::parse`] is `packaging.requirements.Requirement(s)`: the
//!   same hand-written tokenizer (`requests [security] >= 2.8, == 2.8.* ;
//!   python_version < "3.8"`), the same name, extras, specifier, URL and
//!   marker it keeps, the same strings it rejects.
//! - [`Marker::parse`] / [`Marker::evaluate`] are `packaging.markers.Marker`
//!   and `Marker.evaluate(environment)`: version variables
//!   (`python_version`, `python_full_version`, `implementation_version`,
//!   `platform_release`) compare as PEP 440 specifiers when the right-hand
//!   side makes a valid one and as plain strings otherwise; every other
//!   variable compares as a string, where `<` and `>` are always false and
//!   `<=` / `>=` mean `==`; `in` is a substring test. [`Marker::trace`]
//!   reports which of those rules decided each comparison.
//! - [`canonicalize_name`] is `packaging.utils.canonicalize_name`.
//!
//! All of it is compared with `packaging` 26.3 in `tests/pep508.rs` over the
//! corpus research/verdiff/pep508/gen.py writes (real `requires_dist` lines
//! of the 2,000 most-downloaded PyPI projects, hand-written edge cases and
//! seeded random strings, 16 environments).
//!
//! Known differences, none of which occur in that corpus:
//! - a quoted marker value with a `\N{NAME}` escape is rejected
//!   ([`ParseError::unsupported`]): resolving Unicode character names would
//!   need the name table, which this crate does not carry;
//! - an escape that produces a lone surrogate (`"\ud800"`) is rejected,
//!   because a Rust string cannot hold one; Python keeps it;
//! - a `~=` specifier whose pre/post label uses `ı`, `İ` or `ſ`
//!   (`~=1.0poſt1`) is rejected: `packaging` accepts it and then raises
//!   `AssertionError` when the specifier is used (verdiff's
//!   `SpecifierError::NonAsciiLabel`);
//! - Python's `\b` decides word characters with `str.isalnum()`, this crate
//!   with Rust's `char::is_alphanumeric()`; the two differ for combining
//!   marks such as U+0345, which only matter right after a package name.
//!
//! ```
//! use verdiff::pep508::{Environment, Requirement};
//! let r = Requirement::parse("Requests[socks] >=2.8, <3 ; python_version < '3.10'").unwrap();
//! assert_eq!(r.name, "Requests");
//! assert_eq!(r.canonical_name(), "requests");
//! assert_eq!(r.specifier.to_string(), "<3,>=2.8");
//! assert_eq!(r.to_string(), "Requests[socks]<3,>=2.8; python_version < \"3.10\"");
//! let env = Environment::from_pairs(&[("python_version", "3.9")]);
//! assert_eq!(r.marker.as_ref().unwrap().evaluate(&env), Ok(true));
//! ```

use alloc::borrow::ToOwned;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::pep440::{SpecifierError, SpecifierSet, is_py_space};

// ===========================================================================
// Errors
// ===========================================================================

/// Why a requirement or marker string is not valid, with the span (in
/// characters, as Python counts them) that `packaging` points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    /// What was expected or what is wrong, in `packaging`'s words where it
    /// has them.
    pub message: String,
    /// Start and end of the offending text, in characters.
    pub span: (usize, usize),
    /// The string is valid to `packaging` but uses something this crate does
    /// not model (a `\N{NAME}` or lone-surrogate escape in a quoted value, a
    /// `~=` label with a non-ASCII letter that `packaging` later crashes on).
    pub unsupported: bool,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at character {})", self.message, self.span.0)
    }
}

/// Why a marker could not be evaluated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// `UndefinedComparison`: an operator that is not defined for strings
    /// (`~=`, `===`) on a variable compared as a string.
    UndefinedComparison {
        /// The comparison, as `str(marker)` would print it.
        comparison: String,
    },
    /// `UndefinedEnvironmentName`: the marker names a variable the
    /// environment does not have (`extras` and `dependency_groups` exist
    /// only in lock files; a quoted string on both sides makes the right one
    /// a variable name).
    UndefinedName {
        /// The missing variable.
        name: String,
    },
    /// `packaging` raises another exception (an `AssertionError` for a `~=`
    /// value with a non-ASCII pre/post label it accepted at parse time).
    Crash {
        /// The comparison, as `str(marker)` would print it.
        comparison: String,
    },
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvalError::UndefinedComparison { comparison } => {
                write!(f, "undefined comparison: {comparison} (that operator is not defined on strings)")
            }
            EvalError::UndefinedName { name } => write!(f, "the environment has no '{name}'"),
            EvalError::Crash { comparison } => write!(f, "packaging raises on {comparison}"),
        }
    }
}

// ===========================================================================
// Tokenizer (packaging/_tokenizer.py DEFAULT_RULES)
// ===========================================================================

/// `\w` in Python's Unicode regular expressions (see the module note).
fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

struct Tokens<'a> {
    c: &'a [char],
    pos: usize,
}

const VARIABLES: [&str; 20] = [
    "python_version",
    "python_full_version",
    "os.name",
    "os_name",
    "sys.platform",
    "sys_platform",
    "platform_release",
    "platform_system",
    "platform.version",
    "platform_version",
    "platform.machine",
    "platform_machine",
    "platform.python_implementation",
    "platform_python_implementation",
    "python_implementation",
    "implementation_name",
    "implementation_version",
    "extras",
    "extra",
    "dependency_groups",
];

impl<'a> Tokens<'a> {
    fn new(c: &'a [char]) -> Self {
        Tokens { c, pos: 0 }
    }

    fn at(&self, i: usize) -> Option<char> {
        self.c.get(i).copied()
    }

    /// `\b` at position `i`.
    fn boundary(&self, i: usize) -> bool {
        let before = i > 0 && self.at(i - 1).is_some_and(is_word);
        let after = self.at(i).is_some_and(is_word);
        before != after
    }

    fn lit(&self, i: usize, s: &str) -> Option<usize> {
        let mut j = i;
        for ch in s.chars() {
            if self.at(j)? != ch {
                return None;
            }
            j += 1;
        }
        Some(j)
    }

    fn text(&self, from: usize, to: usize) -> String {
        self.c[from..to].iter().collect()
    }

    fn error<T>(&self, message: impl Into<String>, start: usize, end: usize) -> Result<T, ParseError> {
        Err(ParseError { message: message.into(), span: (start, end), unsupported: false })
    }

    fn expected<T>(&self, what: &str) -> Result<T, ParseError> {
        self.error(format!("Expected {what}"), self.pos, self.pos)
    }

    // --- rules -------------------------------------------------------------

    /// `[ \t]+`
    fn m_ws(&self, i: usize) -> Option<usize> {
        let mut j = i;
        while matches!(self.at(j), Some(' ' | '\t')) {
            j += 1;
        }
        (j > i).then_some(j)
    }

    fn consume_ws(&mut self) {
        if let Some(j) = self.m_ws(self.pos) {
            self.pos = j;
        }
    }

    fn m_char(&self, i: usize, ch: char) -> Option<usize> {
        (self.at(i) == Some(ch)).then_some(i + 1)
    }

    /// `\b[a-zA-Z0-9][a-zA-Z0-9._-]*\b`
    fn m_identifier(&self, i: usize) -> Option<usize> {
        if !self.at(i).is_some_and(|c| c.is_ascii_alphanumeric()) || !self.boundary(i) {
            return None;
        }
        let mut end = i + 1;
        while self.at(end).is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
            end += 1;
        }
        // Greedy, then give back until a word boundary follows.
        (i + 1..=end).rev().find(|&e| self.boundary(e))
    }

    /// `\b(...)\b`, the marker variable names.
    fn m_variable(&self, i: usize) -> Option<(usize, &'static str)> {
        if !self.boundary(i) {
            return None;
        }
        VARIABLES.iter().find_map(|v| {
            let e = self.lit(i, v)?;
            self.boundary(e).then_some((e, *v))
        })
    }

    /// `\b(word)\b` for `or`, `and`, `in`, `not`.
    fn m_word(&self, i: usize, words: &[&'static str]) -> Option<(usize, &'static str)> {
        if !self.boundary(i) {
            return None;
        }
        words.iter().find_map(|w| {
            let e = self.lit(i, w)?;
            self.boundary(e).then_some((e, *w))
        })
    }

    /// `(===|==|~=|!=|<=|>=|<|>)`
    fn m_op(&self, i: usize) -> Option<(usize, &'static str)> {
        ["===", "==", "~=", "!=", "<=", ">=", "<", ">"].iter().find_map(|o| self.lit(i, o).map(|e| (e, *o)))
    }

    /// `('[^']*')|("[^"]*")`
    fn m_quoted(&self, i: usize) -> Option<usize> {
        let q = self.at(i)?;
        if q != '\'' && q != '"' {
            return None;
        }
        let mut j = i + 1;
        loop {
            let ch = self.at(j)?;
            j += 1;
            if ch == q {
                return Some(j);
            }
        }
    }

    /// `[^ \t]+`
    fn m_url(&self, i: usize) -> Option<usize> {
        let mut j = i;
        while self.at(j).is_some_and(|c| c != ' ' && c != '\t') {
            j += 1;
        }
        (j > i).then_some(j)
    }

    /// `\.\*`
    fn m_prefix_trail(&self, i: usize) -> bool {
        self.lit(i, ".*").is_some()
    }

    /// `\+[a-z0-9]+(?:[-_\.][a-z0-9]+)*` (case-sensitive here).
    fn m_local_trail(&self, i: usize) -> bool {
        self.at(i) == Some('+') && self.at(i + 1).is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    }

    // --- the SPECIFIER rule: Specifier._specifier_regex_str, IGNORECASE --------

    fn digits(&self, i: usize) -> usize {
        let mut j = i;
        while self.at(j).is_some_and(|c| c.is_ascii_digit()) {
            j += 1;
        }
        j
    }

    /// A label under IGNORECASE; `unicode` adds the non-ASCII characters
    /// Python's Unicode case folding matches (`İ`, `ı` for i, `ſ` for s).
    fn label(&self, i: usize, word: &str, unicode: bool) -> Option<usize> {
        let mut j = i;
        for w in word.chars() {
            let c = self.at(j)?;
            let ok = c.to_ascii_lowercase() == w
                || (unicode && ((w == 'i' && matches!(c, '\u{130}' | '\u{131}')) || (w == 's' && c == '\u{17f}')));
            if !ok {
                return None;
            }
            j += 1;
        }
        Some(j)
    }

    fn is_sep(&self, i: usize) -> bool {
        matches!(self.at(i), Some('-' | '_' | '.'))
    }

    /// `[-_\.]? (label|...) [-_\.]? [0-9]*`, first alternative that matches.
    fn labelled(&self, i: usize, labels: &[&str], unicode: bool) -> Option<usize> {
        let starts: Vec<usize> = if self.is_sep(i) { vec![i + 1, i] } else { vec![i] };
        for s in starts {
            for l in labels {
                if let Some(mut j) = self.label(s, l, unicode) {
                    if self.is_sep(j) {
                        j += 1;
                    }
                    return Some(self.digits(j));
                }
            }
        }
        None
    }

    fn pre(&self, i: usize, unicode: bool) -> Option<usize> {
        self.labelled(i, &["alpha", "beta", "preview", "pre", "a", "b", "c", "rc"], unicode)
    }

    fn post(&self, i: usize, unicode: bool) -> Option<usize> {
        if self.at(i) == Some('-') && self.at(i + 1).is_some_and(|c| c.is_ascii_digit()) {
            return Some(self.digits(i + 1));
        }
        self.labelled(i, &["post", "rev", "r"], unicode)
    }

    fn dev(&self, i: usize, unicode: bool) -> Option<usize> {
        self.labelled(i, &["dev"], unicode)
    }

    /// `\+[a-z0-9]+(?:[-_\.][a-z0-9]+)*` under ASCII IGNORECASE.
    fn local(&self, i: usize) -> Option<usize> {
        let alnum = |j: usize| self.at(j).is_some_and(|c| c.is_ascii_alphanumeric());
        if self.at(i) != Some('+') || !alnum(i + 1) {
            return None;
        }
        let mut j = i + 1;
        while alnum(j) {
            j += 1;
        }
        while self.is_sep(j) && alnum(j + 1) {
            j += 1;
            while alnum(j) {
                j += 1;
            }
        }
        Some(j)
    }

    /// `\s* v? (?:[0-9]+!)? [0-9]+ (?:\.[0-9]+)*` (`+` for `~=`): the end
    /// of the release, or `None` when the branch cannot match.
    fn release(&self, i: usize, at_least_two: bool) -> Option<usize> {
        let mut j = i;
        while self.at(j).is_some_and(is_py_space) {
            j += 1;
        }
        let after_v = if matches!(self.at(j), Some('v' | 'V')) { j + 1 } else { j };
        let numbers = |start: usize| -> Option<usize> {
            let mut k = self.digits(start);
            if k == start {
                return None;
            }
            let mut groups = 0;
            while self.at(k) == Some('.') && self.at(k + 1).is_some_and(|c| c.is_ascii_digit()) {
                k = self.digits(k + 1);
                groups += 1;
            }
            (!at_least_two || groups > 0).then_some(k)
        };
        // Epoch first (greedy), then without it.
        let e = self.digits(after_v);
        if e > after_v && self.at(e) == Some('!') {
            if let Some(k) = numbers(e + 1) {
                return Some(k);
            }
        }
        numbers(after_v)
    }

    fn m_specifier(&self, i: usize) -> Option<usize> {
        if let Some(mut j) = self.lit(i, "===") {
            while self.at(j).is_some_and(is_py_space) {
                j += 1;
            }
            while self.at(j).is_some_and(|c| !is_py_space(c) && c != ';' && c != ')') {
                j += 1;
            }
            return Some(j);
        }
        if let Some(j) = self.lit(i, "==").or_else(|| self.lit(i, "!=")) {
            if let Some(mut k) = self.release(j, false) {
                if self.m_prefix_trail(k) {
                    return Some(k + 2);
                }
                k = self.pre(k, false).unwrap_or(k);
                k = self.post(k, false).unwrap_or(k);
                k = self.dev(k, false).unwrap_or(k);
                k = self.local(k).unwrap_or(k);
                return Some(k);
            }
            return None;
        }
        if let Some(j) = self.lit(i, "~=") {
            let mut k = self.release(j, true)?;
            k = self.pre(k, true).unwrap_or(k);
            k = self.post(k, true).unwrap_or(k);
            k = self.dev(k, true).unwrap_or(k);
            return Some(k);
        }
        for op in ["<=", ">=", "<", ">"] {
            if let Some(j) = self.lit(i, op) {
                if let Some(mut k) = self.release(j, false) {
                    k = self.pre(k, false).unwrap_or(k);
                    k = self.post(k, false).unwrap_or(k);
                    k = self.dev(k, false).unwrap_or(k);
                    return Some(k);
                }
            }
        }
        None
    }
}

// ===========================================================================
// Quoted strings: ast.literal_eval of a one-token Python string literal
// ===========================================================================

fn hex_value(c: &[char], n: usize) -> Option<u32> {
    if c.len() < n {
        return None;
    }
    let mut v: u32 = 0;
    for &ch in &c[..n] {
        v = v * 16 + ch.to_digit(16)?;
    }
    Some(v)
}

/// The value of a string literal `text` (quotes included), as
/// `ast.literal_eval` returns it, or why it is rejected.
fn literal_eval(text: &[char]) -> Result<String, (String, bool)> {
    let body = &text[1..text.len() - 1];
    if body.contains(&'\0') || text.contains(&'\0') {
        return Err(("source code string cannot contain null bytes".into(), false));
    }
    let mut out = String::new();
    let mut i = 0;
    while i < body.len() {
        let ch = body[i];
        if ch == '\n' || ch == '\r' {
            return Err(("unterminated string literal".into(), false));
        }
        if ch != '\\' {
            out.push(ch);
            i += 1;
            continue;
        }
        // A backslash: the closing quote is escaped when nothing follows.
        let Some(&e) = body.get(i + 1) else {
            return Err(("unterminated string literal".into(), false));
        };
        i += 2;
        match e {
            '\n' => {}
            '\r' => {
                if body.get(i) == Some(&'\n') {
                    i += 1;
                }
            }
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'a' => out.push('\u{7}'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\u{b}'),
            '0'..='7' => {
                let mut v = e.to_digit(8).unwrap();
                let mut n = 1;
                while n < 3 && body.get(i).is_some_and(|c| ('0'..='7').contains(c)) {
                    v = v * 8 + body[i].to_digit(8).unwrap();
                    i += 1;
                    n += 1;
                }
                out.push(char::from_u32(v).unwrap());
            }
            'x' | 'u' | 'U' => {
                let n = match e {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let Some(v) = hex_value(&body[i..], n) else {
                    return Err((format!("truncated \\{e} escape"), false));
                };
                i += n;
                match char::from_u32(v) {
                    Some(c) => out.push(c),
                    None if (0xD800..=0xDFFF).contains(&v) => {
                        return Err(("a lone surrogate escape (Python keeps it, a Rust string cannot)".into(), true));
                    }
                    None => return Err(("illegal Unicode character".into(), false)),
                }
            }
            'N' => {
                let named = body.get(i) == Some(&'{') && body[i..].contains(&'}');
                if named {
                    return Err(("a \\N{...} escape (Unicode character names are not modelled)".into(), true));
                }
                return Err(("malformed \\N character escape".into(), false));
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Ok(out)
}

// ===========================================================================
// Markers
// ===========================================================================

/// One side of a marker comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operand {
    /// An environment variable, by its canonical name (`os.name` is
    /// `os_name`, `python_implementation` is `platform_python_implementation`).
    Variable(String),
    /// A quoted string, after Python's escape processing.
    Value(String),
}

impl Operand {
    fn serialize(&self) -> Option<String> {
        match self {
            Operand::Variable(v) => Some(v.clone()),
            Operand::Value(v) => {
                if !v.contains('"') {
                    Some(format!("\"{v}\""))
                } else if !v.contains('\'') {
                    Some(format!("'{v}'"))
                } else {
                    None
                }
            }
        }
    }
}

/// An element of a marker expression list, as `packaging` keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// `lhs op rhs`.
    Compare(Operand, String, Operand),
    /// A parenthesized sub-expression.
    Group(Vec<Node>),
    /// `and`.
    And,
    /// `or`.
    Or,
}

/// A PEP 508 environment marker (`python_version < "3.8" and sys_platform
/// == "win32"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    nodes: Vec<Node>,
}

/// The values a marker is evaluated against (`default_environment()` plus
/// `extra`). Keys are variable names; values are strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pairs: Vec<(String, String)>,
}

impl Environment {
    /// An empty environment.
    pub fn new() -> Self {
        Self::default()
    }

    /// An environment from `(name, value)` pairs.
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        let mut env = Environment::new();
        for (k, v) in pairs {
            env.set(k, v);
        }
        env
    }

    /// Set a variable (replacing an earlier value).
    pub fn set(&mut self, key: &str, value: &str) {
        match self.pairs.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value.to_string(),
            None => self.pairs.push((key.to_string(), value.to_string())),
        }
    }

    /// A variable's value.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// Every `(name, value)` pair, in insertion order.
    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    /// What `Marker.evaluate` actually looks up: `extra` canonicalized (empty
    /// when absent), `python_full_version` ending in `+` given a `local`
    /// suffix so it parses as a version.
    fn repaired(&self) -> Environment {
        let mut env = self.clone();
        let extra = env.get("extra").map(canonicalize_name).unwrap_or_default();
        env.set("extra", &extra);
        if let Some(full) = env.get("python_full_version") {
            if full.ends_with('+') {
                let fixed = format!("{full}local");
                env.set("python_full_version", &fixed);
            }
        }
        env
    }
}

/// The variables compared as PEP 440 versions when the other side makes a
/// valid specifier (`MARKERS_REQUIRING_VERSION`).
pub const VERSION_VARIABLES: [&str; 4] =
    ["implementation_version", "platform_release", "python_full_version", "python_version"];

/// How one comparison of a marker was decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// As a PEP 440 specifier `op value` applied to the variable's value
    /// (pre-releases admitted).
    Version,
    /// As strings with `==` / `!=` (also `<=` / `>=`, which mean `==` for
    /// strings).
    StringEquality,
    /// `<` or `>` on strings: always false.
    StringOrderFalse,
    /// `in` / `not in`: substring of the right-hand string.
    Substring,
    /// The operator is not defined on strings (`~=`, `===`).
    Undefined,
    /// The variable is missing from the environment.
    Missing,
    /// `packaging` raises another exception.
    Crash,
}

/// One comparison of a marker and its verdict ([`Marker::trace`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// The comparison as `str(marker)` prints it.
    pub text: String,
    /// The environment variable it reads.
    pub variable: String,
    /// The left-hand value as compared (the variable's value or the literal).
    pub lhs: String,
    /// The operator.
    pub op: String,
    /// The right-hand value as compared.
    pub rhs: String,
    /// The rule that decided.
    pub how: How,
    /// The verdict, `None` when the comparison raised.
    pub result: Option<bool>,
}

fn parse_marker_nodes(t: &mut Tokens<'_>) -> Result<Vec<Node>, ParseError> {
    let mut nodes = vec![parse_marker_atom(t)?];
    while let Some((e, w)) = t.m_word(t.pos, &["or", "and"]) {
        t.pos = e;
        nodes.push(if w == "or" { Node::Or } else { Node::And });
        nodes.push(parse_marker_atom(t)?);
    }
    Ok(nodes)
}

fn parse_marker_atom(t: &mut Tokens<'_>) -> Result<Node, ParseError> {
    t.consume_ws();
    let node = if t.m_char(t.pos, '(').is_some() {
        let open = t.pos;
        t.pos += 1;
        t.consume_ws();
        let inner = parse_marker_nodes(t)?;
        t.consume_ws();
        if t.m_char(t.pos, ')').is_none() {
            return t.error("Expected matching RIGHT_PARENTHESIS for LEFT_PARENTHESIS, after marker expression", open, t.pos);
        }
        t.pos += 1;
        Node::Group(inner)
    } else {
        parse_marker_item(t)?
    };
    t.consume_ws();
    Ok(node)
}

fn parse_marker_item(t: &mut Tokens<'_>) -> Result<Node, ParseError> {
    t.consume_ws();
    let lhs = parse_marker_var(t)?;
    t.consume_ws();
    let op = parse_marker_op(t)?;
    t.consume_ws();
    let rhs = parse_marker_var(t)?;
    t.consume_ws();
    Ok(Node::Compare(lhs, op, rhs))
}

fn parse_marker_var(t: &mut Tokens<'_>) -> Result<Operand, ParseError> {
    if let Some((e, v)) = t.m_variable(t.pos) {
        t.pos = e;
        let name = v.replace('.', "_");
        let name = if name == "python_implementation" { "platform_python_implementation".to_string() } else { name };
        return Ok(Operand::Variable(name));
    }
    if let Some(e) = t.m_quoted(t.pos) {
        let start = t.pos;
        t.pos = e;
        return match literal_eval(&t.c[start..e]) {
            Ok(v) => Ok(Operand::Value(v)),
            Err((why, unsupported)) => Err(ParseError {
                message: format!("Invalid quoted string: {why}"),
                span: (start, e),
                unsupported,
            }),
        };
    }
    t.expected("a marker variable or quoted string")
}

fn parse_marker_op(t: &mut Tokens<'_>) -> Result<String, ParseError> {
    if let Some((e, _)) = t.m_word(t.pos, &["in"]) {
        t.pos = e;
        return Ok("in".into());
    }
    if let Some((e, _)) = t.m_word(t.pos, &["not"]) {
        t.pos = e;
        match t.m_ws(t.pos) {
            Some(e) => t.pos = e,
            None => return t.expected("whitespace after 'not'"),
        }
        match t.m_word(t.pos, &["in"]) {
            Some((e, _)) => t.pos = e,
            None => return t.expected("'in' after 'not'"),
        }
        return Ok("not in".into());
    }
    if let Some((e, o)) = t.m_op(t.pos) {
        t.pos = e;
        return Ok(o.into());
    }
    t.expected("marker operator, one of <=, <, !=, ==, >=, >, ~=, ===, in, not in")
}

/// `_normalize_extras`: the literal compared with `extra` (or tested for
/// membership in `extras` / `dependency_groups`) is canonicalized.
fn normalize_extras(nodes: &mut [Node]) {
    for n in nodes {
        match n {
            Node::Group(inner) => normalize_extras(inner),
            Node::Compare(lhs, _, rhs) => match (&*lhs, &*rhs) {
                (Operand::Variable(v), Operand::Value(x)) if v == "extra" => *rhs = Operand::Value(canonicalize_name(x)),
                (Operand::Value(x), Operand::Variable(v)) if v == "extra" => *lhs = Operand::Value(canonicalize_name(x)),
                (Operand::Value(x), Operand::Variable(v)) if v == "extras" || v == "dependency_groups" => {
                    *lhs = Operand::Value(canonicalize_name(x))
                }
                _ => {}
            },
            Node::And | Node::Or => {}
        }
    }
}

fn format_nodes(nodes: &[Node], first: bool) -> Option<String> {
    // A redundant [[...]] wrapper is unwrapped, keeping `first`.
    if nodes.len() == 1 {
        return match &nodes[0] {
            Node::Group(inner) => format_nodes(inner, first),
            Node::Compare(l, o, r) => format_compare(l, o, r),
            Node::And => Some("and".into()),
            Node::Or => Some("or".into()),
        };
    }
    let mut parts = Vec::new();
    for n in nodes {
        parts.push(match n {
            Node::Group(inner) => format_nodes(inner, false)?,
            Node::Compare(l, o, r) => format_compare(l, o, r)?,
            Node::And => "and".into(),
            Node::Or => "or".into(),
        });
    }
    let joined = parts.join(" ");
    Some(if first { joined } else { format!("({joined})") })
}

fn format_compare(l: &Operand, o: &str, r: &Operand) -> Option<String> {
    Some(format!("{} {} {}", l.serialize()?, o, r.serialize()?))
}

fn display_compare(l: &Operand, o: &str, r: &Operand) -> String {
    let side = |x: &Operand| match x {
        Operand::Variable(v) => v.clone(),
        Operand::Value(v) => format!("{v:?}"),
    };
    format_compare(l, o, r).unwrap_or_else(|| format!("{} {} {}", side(l), o, side(r)))
}

/// `_eval_op` for one comparison; also says which rule decided.
fn eval_op(lhs: &str, op: &str, rhs: &str, key: &str) -> (How, Result<bool, ()>) {
    if VERSION_VARIABLES.contains(&key) {
        match crate::pep440::Specifier::parse(&format!("{op}{rhs}")) {
            Ok(spec) => return (How::Version, Ok(spec.contains(lhs, Some(true)))),
            Err(SpecifierError::NonAsciiLabel) => return (How::Crash, Err(())),
            Err(_) => {}
        }
    }
    match op {
        "in" => (How::Substring, Ok(rhs.contains(lhs))),
        "not in" => (How::Substring, Ok(!rhs.contains(lhs))),
        "<" | ">" => (How::StringOrderFalse, Ok(false)),
        "<=" | "==" | ">=" => (How::StringEquality, Ok(lhs == rhs)),
        "!=" => (How::StringEquality, Ok(lhs != rhs)),
        _ => (How::Undefined, Err(())),
    }
}

impl Marker {
    /// Parse a marker, as `packaging.markers.Marker(s)` does.
    ///
    /// ```
    /// use verdiff::pep508::Marker;
    /// let m = Marker::parse("os.name=='nt' and (python_version<'3.8' or extra == 'Test_X')").unwrap();
    /// assert_eq!(m.to_string(), "os_name == \"nt\" and (python_version < \"3.8\" or extra == \"test-x\")");
    /// assert!(Marker::parse("python_version < 3.8").is_err());   // the value must be quoted
    /// assert!(Marker::parse("python_version is '3.8'").is_err());
    /// ```
    pub fn parse(s: &str) -> Result<Marker, ParseError> {
        let chars: Vec<char> = s.chars().collect();
        let mut t = Tokens::new(&chars);
        let mut nodes = parse_marker_nodes(&mut t)?;
        if t.pos != chars.len() {
            return t.expected("end of marker expression");
        }
        normalize_extras(&mut nodes);
        Ok(Marker { nodes })
    }

    /// The expression list (`packaging`'s `_markers`).
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// `str(marker)`, or `None` where `packaging` raises (a value holding
    /// both quote characters cannot be written back).
    pub fn to_text(&self) -> Option<String> {
        format_nodes(&self.nodes, true)
    }

    /// The variables the marker reads, in order of first use.
    pub fn variables(&self) -> Vec<String> {
        // `seen` answers "used before?" without a walk over `out`, which cost
        // the square of the number of comparisons (a value compared with a
        // value names a new "variable" each time).
        fn walk<'a>(nodes: &'a [Node], out: &mut Vec<String>, seen: &mut BTreeSet<&'a str>) {
            for n in nodes {
                match n {
                    Node::Group(inner) => walk(inner, out, seen),
                    Node::Compare(l, _, r) => {
                        let key = match (l, r) {
                            (Operand::Variable(v), _) => v,
                            (Operand::Value(_), Operand::Variable(v)) => v,
                            (Operand::Value(_), Operand::Value(v)) => v,
                        };
                        if seen.insert(key.as_str()) {
                            out.push(key.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.nodes, &mut out, &mut BTreeSet::new());
        out
    }

    /// `Marker.evaluate(environment)`: every comparison is evaluated (an
    /// error anywhere is the result, as in `packaging`), `and` binds
    /// tighter than `or`.
    ///
    /// ```
    /// use verdiff::pep508::{Environment, Marker};
    /// let env = Environment::from_pairs(&[("python_version", "3.10"), ("sys_platform", "linux")]);
    /// // python_version compares as a version: 3.10 > 3.8
    /// assert_eq!(Marker::parse("python_version > '3.8'").unwrap().evaluate(&env), Ok(true));
    /// // `in` is a substring test: "3.1" is in "3.10"
    /// assert_eq!(Marker::parse("python_version in '3.10 3.11'").unwrap().evaluate(&env), Ok(true));
    /// assert_eq!(Marker::parse("'3.1' in python_version").unwrap().evaluate(&env), Ok(true));
    /// // a string variable: `>` is never true
    /// assert_eq!(Marker::parse("sys_platform > 'a'").unwrap().evaluate(&env), Ok(false));
    /// ```
    pub fn evaluate(&self, env: &Environment) -> Result<bool, EvalError> {
        self.trace(env).0
    }

    /// [`evaluate`](Self::evaluate) plus every comparison and how it was
    /// decided, in order.
    pub fn trace(&self, env: &Environment) -> (Result<bool, EvalError>, Vec<Comparison>) {
        let env = env.repaired();
        let mut trace = Vec::new();
        let result = eval_nodes(&self.nodes, &env, &mut trace);
        (result, trace)
    }
}

fn eval_nodes(nodes: &[Node], env: &Environment, trace: &mut Vec<Comparison>) -> Result<bool, EvalError> {
    let mut groups: Vec<Vec<bool>> = vec![Vec::new()];
    let mut first_error: Option<EvalError> = None;
    for n in nodes {
        match n {
            Node::Group(inner) => match eval_nodes(inner, env, trace) {
                Ok(b) => groups.last_mut().unwrap().push(b),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            },
            Node::Compare(l, op, r) => {
                let text = display_compare(l, op, r);
                let (key, lhs, rhs) = match (l, r) {
                    (Operand::Variable(k), Operand::Value(v)) | (Operand::Variable(k), Operand::Variable(v)) => {
                        (k.clone(), env.get(k).map(str::to_owned), Some(v.clone()))
                    }
                    (Operand::Value(v), Operand::Variable(k)) | (Operand::Value(v), Operand::Value(k)) => {
                        (k.clone(), Some(v.clone()), env.get(k).map(str::to_owned))
                    }
                };
                let (Some(mut lhs), Some(mut rhs)) = (lhs, rhs) else {
                    trace.push(Comparison {
                        text,
                        variable: key.clone(),
                        lhs: String::new(),
                        op: op.clone(),
                        rhs: String::new(),
                        how: How::Missing,
                        result: None,
                    });
                    first_error.get_or_insert(EvalError::UndefinedName { name: key });
                    // packaging stops at the first error; keep tracing the rest.
                    continue;
                };
                if key == "extras" || key == "dependency_groups" {
                    lhs = canonicalize_name(&lhs);
                    rhs = canonicalize_name(&rhs);
                }
                let (how, verdict) = eval_op(&lhs, op, &rhs, &key);
                trace.push(Comparison {
                    text: text.clone(),
                    variable: key,
                    lhs,
                    op: op.clone(),
                    rhs,
                    how,
                    result: verdict.ok(),
                });
                match verdict {
                    Ok(b) => groups.last_mut().unwrap().push(b),
                    Err(()) => {
                        first_error.get_or_insert(if how == How::Crash {
                            EvalError::Crash { comparison: text }
                        } else {
                            EvalError::UndefinedComparison { comparison: text }
                        });
                    }
                }
            }
            Node::Or => groups.push(Vec::new()),
            Node::And => {}
        }
    }
    if let Some(e) = first_error {
        return Err(e);
    }
    Ok(groups.iter().any(|g| g.iter().all(|&b| b)))
}

impl fmt::Display for Marker {
    /// `str(marker)`; a value holding both quote characters (where
    /// `packaging` raises) is written with Rust's string escaping.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.to_text() {
            Some(t) => f.write_str(&t),
            None => {
                fn plain(nodes: &[Node], first: bool) -> String {
                    let parts: Vec<String> = nodes
                        .iter()
                        .map(|n| match n {
                            Node::Group(i) => plain(i, false),
                            Node::Compare(l, o, r) => display_compare(l, o, r),
                            Node::And => "and".into(),
                            Node::Or => "or".into(),
                        })
                        .collect();
                    if first || nodes.len() == 1 { parts.join(" ") } else { format!("({})", parts.join(" ")) }
                }
                f.write_str(&plain(&self.nodes, true))
            }
        }
    }
}

// ===========================================================================
// Requirements
// ===========================================================================

/// A PEP 508 dependency specifier (`name[extras] specifiers ; marker` or
/// `name[extras] @ url ; marker`).
#[derive(Clone, Debug)]
pub struct Requirement {
    /// The distribution name as written.
    pub name: String,
    /// The extras as written, in order (duplicates kept).
    pub extras: Vec<String>,
    /// The version specifiers (empty when there are none or a URL is given).
    pub specifier: SpecifierSet,
    /// The specifier text as `packaging`'s tokenizer collected it.
    pub specifier_text: String,
    /// The URL after `@`, if any.
    pub url: Option<String>,
    /// The environment marker after `;`, if any.
    pub marker: Option<Marker>,
}

impl Requirement {
    /// Parse a requirement, as `packaging.requirements.Requirement(s)` does.
    ///
    /// ```
    /// use verdiff::pep508::Requirement;
    /// assert!(Requirement::parse("requests>=1,").is_ok());       // a trailing comma is allowed
    /// assert!(Requirement::parse("requests >=1 <2").is_err());   // specifiers need commas
    /// assert!(Requirement::parse("requests>=1.0+local").is_err());
    /// let r = Requirement::parse("pkg @ https://x/pkg.whl ; os_name == 'nt'").unwrap();
    /// assert_eq!(r.url.as_deref(), Some("https://x/pkg.whl"));
    /// // without a space before ';' the marker becomes part of the URL
    /// let r = Requirement::parse("pkg @ https://x/pkg.whl;os_name=='nt'").unwrap();
    /// assert!(r.marker.is_none());
    /// ```
    pub fn parse(s: &str) -> Result<Requirement, ParseError> {
        let chars: Vec<char> = s.chars().collect();
        let mut t = Tokens::new(&chars);
        t.consume_ws();
        let Some(e) = t.m_identifier(t.pos) else {
            return t.expected("package name at the start of dependency specifier");
        };
        let name = t.text(t.pos, e);
        t.pos = e;
        t.consume_ws();
        let extras = parse_extras(&mut t)?;
        t.consume_ws();

        let mut url = None;
        let mut specifier_text = String::new();
        let mut marker = None;
        if t.m_char(t.pos, '@').is_some() {
            t.pos += 1;
            t.consume_ws();
            let url_start = t.pos;
            let Some(e) = t.m_url(t.pos) else {
                return t.expected("URL after @");
            };
            url = Some(t.text(t.pos, e));
            t.pos = e;
            if t.pos < chars.len() {
                match t.m_ws(t.pos) {
                    Some(e) => t.pos = e,
                    None => return t.expected("whitespace after URL"),
                }
                if t.pos < chars.len() {
                    marker = Some(parse_requirement_marker(&mut t, url_start, "semicolon (after URL and whitespace)")?);
                }
            }
        } else {
            let start = t.pos;
            specifier_text = parse_specifier(&mut t)?;
            t.consume_ws();
            if t.pos < chars.len() {
                let expected = if specifier_text.is_empty() {
                    "semicolon (after name with no version specifier)"
                } else {
                    "comma (within version specifier), semicolon (after version specifier)"
                };
                marker = Some(parse_requirement_marker(&mut t, start, expected)?);
            }
        }
        if t.pos != chars.len() {
            return t.expected("end of dependency specifier");
        }
        let specifier = SpecifierSet::parse(&specifier_text).map_err(|e| ParseError {
            message: format!("Invalid specifier: {e}"),
            span: (0, chars.len()),
            unsupported: e == SpecifierError::NonAsciiLabel,
        })?;
        Ok(Requirement { name, extras, specifier, specifier_text, url, marker })
    }

    /// `canonicalize_name(name)`: what pip and PyPI compare.
    pub fn canonical_name(&self) -> String {
        canonicalize_name(&self.name)
    }

    /// The extras, de-duplicated and sorted (what `str(requirement)` prints).
    pub fn sorted_extras(&self) -> Vec<String> {
        let mut v = self.extras.clone();
        v.sort();
        v.dedup();
        v
    }

    /// `str(requirement)`, or `None` where `packaging` raises (see
    /// [`Marker::to_text`]).
    pub fn to_text(&self) -> Option<String> {
        let mut s = self.name.clone();
        let extras = self.sorted_extras();
        if !extras.is_empty() {
            s.push('[');
            s.push_str(&extras.join(","));
            s.push(']');
        }
        s.push_str(&self.specifier.to_string());
        if let Some(u) = &self.url {
            s.push_str(" @ ");
            s.push_str(u);
            if self.marker.is_some() {
                s.push(' ');
            }
        }
        if let Some(m) = &self.marker {
            s.push_str("; ");
            s.push_str(&m.to_text()?);
        }
        Some(s)
    }
}

impl fmt::Display for Requirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.to_text() {
            Some(t) => f.write_str(&t),
            None => {
                let mut copy = self.clone();
                let m = copy.marker.take();
                write!(f, "{}; {}", copy.to_text().unwrap_or_default(), m.map(|m| m.to_string()).unwrap_or_default())
            }
        }
    }
}

fn parse_extras(t: &mut Tokens<'_>) -> Result<Vec<String>, ParseError> {
    if t.m_char(t.pos, '[').is_none() {
        return Ok(Vec::new());
    }
    let open = t.pos;
    t.pos += 1;
    t.consume_ws();
    let mut extras = Vec::new();
    if let Some(e) = t.m_identifier(t.pos) {
        extras.push(t.text(t.pos, e));
        t.pos = e;
        loop {
            t.consume_ws();
            if t.m_identifier(t.pos).is_some() {
                return t.expected("comma between extra names");
            }
            if t.m_char(t.pos, ',').is_none() {
                break;
            }
            t.pos += 1;
            t.consume_ws();
            let Some(e) = t.m_identifier(t.pos) else {
                return t.expected("extra name after comma");
            };
            extras.push(t.text(t.pos, e));
            t.pos = e;
        }
    }
    t.consume_ws();
    if t.m_char(t.pos, ']').is_none() {
        return t.error("Expected matching RIGHT_BRACKET for LEFT_BRACKET, after extras", open, t.pos);
    }
    t.pos += 1;
    Ok(extras)
}

fn parse_specifier(t: &mut Tokens<'_>) -> Result<String, ParseError> {
    let open = if t.m_char(t.pos, '(').is_some() {
        t.pos += 1;
        Some(t.pos - 1)
    } else {
        None
    };
    t.consume_ws();
    let mut text = String::new();
    while let Some(e) = t.m_specifier(t.pos) {
        let start = t.pos;
        let spec = t.text(t.pos, e);
        text.push_str(&spec);
        t.pos = e;
        if t.m_prefix_trail(t.pos) {
            let message = if spec.starts_with("!=") || (spec.starts_with("==") && !spec.starts_with("===")) {
                ".* suffix cannot be used with pre-release, post-release, dev or local versions"
            } else {
                ".* suffix can only be used with `==` or `!=` operators"
            };
            return t.error(message, start, t.pos + 1);
        }
        if t.m_local_trail(t.pos) {
            return t.error("Local version label can only be used with `==` or `!=` operators", start, t.pos);
        }
        t.consume_ws();
        if t.m_char(t.pos, ',').is_none() {
            break;
        }
        t.pos += 1;
        text.push(',');
        t.consume_ws();
    }
    t.consume_ws();
    if let Some(o) = open {
        if t.m_char(t.pos, ')').is_none() {
            return t.error("Expected matching RIGHT_PARENTHESIS for LEFT_PARENTHESIS, after version specifier", o, t.pos);
        }
        t.pos += 1;
    }
    Ok(text)
}

fn parse_requirement_marker(t: &mut Tokens<'_>, span_start: usize, expected: &str) -> Result<Marker, ParseError> {
    if t.m_char(t.pos, ';').is_none() {
        return t.error(format!("Expected {expected} or end"), span_start, t.pos);
    }
    t.pos += 1;
    let mut nodes = parse_marker_nodes(t)?;
    t.consume_ws();
    normalize_extras(&mut nodes);
    Ok(Marker { nodes })
}

// ===========================================================================
// Names
// ===========================================================================

/// `packaging.utils.canonicalize_name`: runs of `-`, `_` and `.` become one
/// `-`, then lowercase (Python's full Unicode `str.lower()`).
///
/// ```
/// use verdiff::pep508::canonicalize_name;
/// assert_eq!(canonicalize_name("Zope.Interface"), "zope-interface");
/// assert_eq!(canonicalize_name("typing__extensions"), "typing-extensions");
/// ```
pub fn canonicalize_name(name: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !in_run {
                out.push('-');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out.to_lowercase()
}
