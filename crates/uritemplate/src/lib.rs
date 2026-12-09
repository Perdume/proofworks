//! `uritemplate` — a zero-dependency [RFC 6570](https://www.rfc-editor.org/rfc/rfc6570)
//! URI Template expander (all four levels).
//!
//! A URI Template is a string with `{...}` expressions that expand against a set
//! of variables, e.g. `http://example.com/~{user}/{+path}{?query,lang}`. They
//! are the hypermedia mechanism in countless REST APIs, OpenAPI/JSON-Hyper-Schema,
//! and link headers; getting expansion exactly right (reserved-vs-unreserved
//! percent-encoding, the `+ # . / ; ? &` operators, prefix `:N` and explode `*`
//! modifiers, list/associative-array handling) is subtle and easy to get wrong.
//!
//! This crate is verified against the **official**
//! [`uritemplate-test`](https://github.com/uri-templates/uritemplate-test) suite
//! — the conformance suite maintained by the spec authors that every URI
//! Template library self-certifies against — across all of its positive cases
//! (including the "acceptable answers" sets where variable order is
//! unspecified) and all of its negative cases (templates that must be rejected).
//! See `tests/reference.rs`.
//!
//! ```
//! use uritemplate::{expand, Value};
//! let vars = [
//!     ("path", Value::string("/foo/bar")),
//!     ("who", Value::string("fred")),
//! ];
//! assert_eq!(expand("{+path}/{who}", &vars).unwrap(), "/foo/bar/fred");
//! ```
//!
//! # Zero dependencies
//!
//! `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, no external crates, builds
//! for `wasm32-unknown-unknown`. The `std` feature only gates the CLI.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A template variable value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A simple string value (numbers should be rendered to their string form).
    String(String),
    /// An ordered list value.
    List(Vec<String>),
    /// An ordered associative array (key/value pairs).
    Assoc(Vec<(String, String)>),
}

impl Value {
    /// Convenience constructor for a string value.
    pub fn string(s: impl Into<String>) -> Value {
        Value::String(s.into())
    }
}

/// The template is not a valid RFC 6570 URI Template (or applies a prefix
/// modifier to a composite value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid URI template")
    }
}

#[derive(Clone, Copy)]
enum Modifier {
    None,
    Explode,
    Prefix(u16),
}

struct OpSpec {
    first: &'static str,
    sep: char,
    named: bool,
    ifemp: &'static str,
    reserved: bool,
}

fn op_spec(op: Option<u8>) -> OpSpec {
    match op {
        None => OpSpec { first: "", sep: ',', named: false, ifemp: "", reserved: false },
        Some(b'+') => OpSpec { first: "", sep: ',', named: false, ifemp: "", reserved: true },
        Some(b'.') => OpSpec { first: ".", sep: '.', named: false, ifemp: "", reserved: false },
        Some(b'/') => OpSpec { first: "/", sep: '/', named: false, ifemp: "", reserved: false },
        Some(b';') => OpSpec { first: ";", sep: ';', named: true, ifemp: "", reserved: false },
        Some(b'?') => OpSpec { first: "?", sep: '&', named: true, ifemp: "=", reserved: false },
        Some(b'&') => OpSpec { first: "&", sep: '&', named: true, ifemp: "=", reserved: false },
        Some(b'#') => OpSpec { first: "#", sep: ',', named: false, ifemp: "", reserved: true },
        _ => unreachable_opspec(),
    }
}

// Avoids the `unreachable!` panic macro while keeping the function total; only
// ever called with a validated operator byte.
fn unreachable_opspec() -> OpSpec {
    OpSpec { first: "", sep: ',', named: false, ifemp: "", reserved: false }
}

#[inline]
fn is_unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b'~')
}

#[inline]
fn is_reserved(c: u8) -> bool {
    matches!(
        c,
        b':' | b'/' | b'?' | b'#' | b'[' | b']' | b'@' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')'
            | b'*' | b'+' | b',' | b';' | b'='
    )
}

/// Literal ASCII characters copied verbatim. The official conformance suite
/// keeps the full unreserved ∪ reserved set (e.g. `'`, which the RFC 6570 §2.1
/// `literals` ABNF omits but every reference implementation preserves).
/// Everything else (space, `"`, `<`, `>`, `\`, `^`, backtick, `|`, `%` not
/// starting a triplet, non-ASCII, …) is percent-encoded.
#[inline]
fn is_literal_ascii(c: u8) -> bool {
    is_unreserved(c) || is_reserved(c)
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn pct_byte(out: &mut String, c: u8) {
    out.push('%');
    out.push(HEX[(c >> 4) as usize] as char);
    out.push(HEX[(c & 0x0f) as usize] as char);
}

/// Encode a value string. With `reserved`, unreserved+reserved pass through and
/// existing `%XX` triplets are preserved; otherwise only unreserved pass.
fn encode_value(s: &str, reserved: bool, out: &mut String) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if reserved
            && c == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
        {
            out.push('%');
            out.push(b[i + 1] as char);
            out.push(b[i + 2] as char);
            i += 3;
            continue;
        }
        let keep = if c >= 0x80 {
            false
        } else if reserved {
            is_unreserved(c) || is_reserved(c)
        } else {
            is_unreserved(c)
        };
        if keep {
            out.push(c as char);
        } else {
            pct_byte(out, c);
        }
        i += 1;
    }
}

fn encode_literal(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
        {
            out.push('%');
            out.push(b[i + 1] as char);
            out.push(b[i + 2] as char);
            i += 3;
            continue;
        }
        if c < 0x80 && is_literal_ascii(c) {
            out.push(c as char);
        } else {
            pct_byte(out, c);
        }
        i += 1;
    }
}

#[inline]
fn is_varchar(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Parse a varspec into (varname, modifier), validating the RFC 6570 grammar.
fn parse_varspec(vs: &str) -> Result<(&str, Modifier), Error> {
    let b = vs.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut expect_char = true; // at the start of a component we require a varchar
    loop {
        if i < n && is_varchar(b[i]) {
            i += 1;
            expect_char = false;
        } else if i < n && b[i] == b'%' {
            if i + 2 < n && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
                i += 3;
                expect_char = false;
            } else {
                return Err(Error);
            }
        } else if i < n && b[i] == b'.' {
            if expect_char {
                return Err(Error); // leading or doubled '.'
            }
            i += 1;
            expect_char = true;
        } else {
            break;
        }
    }
    if expect_char {
        return Err(Error); // empty varname or trailing '.'
    }
    let name = &vs[..i];
    let rest = &vs[i..];
    let modifier = if rest.is_empty() {
        Modifier::None
    } else if rest == "*" {
        Modifier::Explode
    } else if let Some(digits) = rest.strip_prefix(':') {
        let db = digits.as_bytes();
        if db.is_empty() || db.len() > 4 || db[0] < b'1' || db[0] > b'9' {
            return Err(Error);
        }
        let mut val: u16 = 0;
        for &d in db {
            if !d.is_ascii_digit() {
                return Err(Error);
            }
            val = val * 10 + (d - b'0') as u16;
        }
        Modifier::Prefix(val)
    } else {
        return Err(Error);
    };
    Ok((name, modifier))
}

fn lookup<'a>(vars: &'a [(&str, Value)], name: &str) -> Option<&'a Value> {
    vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v)
}

/// Append this varspec's pieces. Returns whether it contributed (a defined,
/// non-empty-collection value), or an error for a prefix on a composite value.
fn add_varspec(
    name: &str,
    value: &Value,
    modifier: Modifier,
    op: &OpSpec,
    pieces: &mut Vec<String>,
) -> Result<bool, Error> {
    let explode = matches!(modifier, Modifier::Explode);
    let prefix = if let Modifier::Prefix(n) = modifier { Some(n) } else { None };
    match value {
        Value::String(s) => {
            let truncated;
            let sv: &str = if let Some(n) = prefix {
                let end = s
                    .char_indices()
                    .nth(n as usize)
                    .map(|(idx, _)| idx)
                    .unwrap_or(s.len());
                truncated = &s[..end];
                truncated
            } else {
                s
            };
            let mut enc = String::new();
            encode_value(sv, op.reserved, &mut enc);
            if op.named {
                let mut p = String::from(name);
                if sv.is_empty() {
                    p.push_str(op.ifemp);
                } else {
                    p.push('=');
                    p.push_str(&enc);
                }
                pieces.push(p);
            } else {
                pieces.push(enc);
            }
            Ok(true)
        }
        Value::List(items) => {
            if items.is_empty() {
                return Ok(false);
            }
            if prefix.is_some() {
                return Err(Error); // prefix modifier not applicable to a composite
            }
            if explode {
                for it in items {
                    let mut enc = String::new();
                    encode_value(it, op.reserved, &mut enc);
                    if op.named {
                        let mut p = String::from(name);
                        if it.is_empty() {
                            p.push_str(op.ifemp);
                        } else {
                            p.push('=');
                            p.push_str(&enc);
                        }
                        pieces.push(p);
                    } else {
                        pieces.push(enc);
                    }
                }
            } else {
                let mut joined = String::new();
                for (k, it) in items.iter().enumerate() {
                    if k > 0 {
                        joined.push(',');
                    }
                    encode_value(it, op.reserved, &mut joined);
                }
                if op.named {
                    let mut p = String::from(name);
                    p.push('=');
                    p.push_str(&joined);
                    pieces.push(p);
                } else {
                    pieces.push(joined);
                }
            }
            Ok(true)
        }
        Value::Assoc(pairs) => {
            if pairs.is_empty() {
                return Ok(false);
            }
            if prefix.is_some() {
                return Err(Error);
            }
            if explode {
                for (k, v) in pairs {
                    let mut ek = String::new();
                    encode_value(k, op.reserved, &mut ek);
                    let mut p = ek;
                    if op.named && v.is_empty() {
                        p.push_str(op.ifemp);
                    } else {
                        p.push('=');
                        encode_value(v, op.reserved, &mut p);
                    }
                    pieces.push(p);
                }
            } else {
                let mut joined = String::new();
                for (idx, (k, v)) in pairs.iter().enumerate() {
                    if idx > 0 {
                        joined.push(',');
                    }
                    encode_value(k, op.reserved, &mut joined);
                    joined.push(',');
                    encode_value(v, op.reserved, &mut joined);
                }
                if op.named {
                    let mut p = String::from(name);
                    p.push('=');
                    p.push_str(&joined);
                    pieces.push(p);
                } else {
                    pieces.push(joined);
                }
            }
            Ok(true)
        }
    }
}

fn expand_expression(content: &str, vars: &[(&str, Value)], out: &mut String) -> Result<(), Error> {
    if content.is_empty() {
        return Err(Error);
    }
    let first = content.as_bytes()[0];
    let (op, varlist) = if matches!(first, b'+' | b'.' | b'/' | b';' | b'?' | b'&' | b'#') {
        (Some(first), &content[1..])
    } else {
        (None, content)
    };
    if varlist.is_empty() {
        return Err(Error);
    }
    let spec = op_spec(op);
    let mut pieces: Vec<String> = Vec::new();
    for vs in varlist.split(',') {
        let (name, modifier) = parse_varspec(vs)?;
        if let Some(value) = lookup(vars, name) {
            add_varspec(name, value, modifier, &spec, &mut pieces)?;
        }
    }
    if !pieces.is_empty() {
        out.push_str(spec.first);
        for (i, p) in pieces.iter().enumerate() {
            if i > 0 {
                out.push(spec.sep);
            }
            out.push_str(p);
        }
    }
    Ok(())
}

/// Expand an RFC 6570 URI Template against `vars`.
///
/// Returns `Err` if the template is syntactically invalid or applies a prefix
/// (`:N`) modifier to a list/associative value. Variables not present in `vars`
/// are treated as undefined (omitted), exactly as the spec requires.
pub fn expand(template: &str, vars: &[(&str, Value)]) -> Result<String, Error> {
    let mut out = String::new();
    let b = template.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => {
                // Scan to the matching '}', rejecting a nested '{' or EOF.
                let mut j = i + 1;
                loop {
                    if j >= b.len() {
                        return Err(Error);
                    }
                    match b[j] {
                        b'}' => break,
                        b'{' => return Err(Error),
                        _ => j += 1,
                    }
                }
                expand_expression(&template[i + 1..j], vars, &mut out)?;
                i = j + 1;
            }
            b'}' => return Err(Error), // stray closing brace
            _ => {
                let start = i;
                while i < b.len() && b[i] != b'{' && b[i] != b'}' {
                    i += 1;
                }
                encode_literal(&template[start..i], &mut out);
            }
        }
    }
    Ok(out)
}

/// `true` if `template` is a valid RFC 6570 URI Template (syntactically, and
/// without a prefix on a composite among the given `vars`).
pub fn is_valid(template: &str, vars: &[(&str, Value)]) -> bool {
    expand(template, vars).is_ok()
}

/// Validate a template's syntax with no variable bindings. Note that a prefix
/// applied to a composite value is only detectable with the actual values, so
/// this checks syntax only.
pub fn valid_syntax(template: &str) -> bool {
    expand(template, &[]).is_ok()
}
