//! `qsguard` — a zero-dependency parser for `application/x-www-form-urlencoded`
//! bodies and URL query strings, with **explicit** separator and blank-value
//! policy, plus a detector for HTTP-parameter-pollution (HPP) hazards: inputs
//! that Go, Python and Node standard libraries parse into *different* parameter
//! sets.
//!
//! Background (research/round16): Go `net/url.ParseQuery`, Python
//! `urllib.parse.parse_qs` and Node `querystring`/`URLSearchParams` disagree on
//! three axes:
//!
//! * **semicolon** `;` — Go treats it as an error (and partial-parses, dropping
//!   the offending segment); Python and Node treat it as a literal character.
//! * **blank values** — Python (`keep_blank_values=False`, the default) silently
//!   drops a key whose value is empty (`a&b=2` loses `a`); Go and Node keep it.
//! * (empty *keys* with a non-empty value, e.g. `=v`, are kept by all three.)
//!
//! Each reference parser is the odd-one-out on a different axis, so no two
//! layers of a stack agree — ideal ground for parameter smuggling, web-cache
//! poisoning and WAF bypass. `qsguard` lets you (a) parse with a chosen policy,
//! (b) reproduce any of the three reference behaviours, and (c) flag inputs that
//! would diverge across them.
//!
//! The parser is byte-oriented: keys and values are returned as `Vec<u8>`
//! because form data need not be UTF-8. Use [`to_string_lossy`] for display.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// How the `;` character is treated between pairs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Semicolon {
    /// `;` is an ordinary character inside a key or value (Python, Node).
    Literal,
    /// A segment containing `;` is rejected and skipped (Go `ParseQuery`).
    Reject,
}

/// How a pair with an empty value is treated.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blank {
    /// Keep the pair with an empty value (Go, Node).
    Keep,
    /// Drop the pair when its value is empty (Python default `keep_blank_values=False`).
    Drop,
}

/// A parsing policy. Build one explicitly, or use a reference preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub semicolon: Semicolon,
    pub blank: Blank,
    /// Decode `+` as a space (true for `application/x-www-form-urlencoded`).
    pub plus_as_space: bool,
}

impl Policy {
    /// Reproduce Go `net/url.ParseQuery`: `;` rejected, blanks kept.
    pub const fn go() -> Self {
        Policy { semicolon: Semicolon::Reject, blank: Blank::Keep, plus_as_space: true }
    }
    /// Reproduce Python `urllib.parse.parse_qs` defaults: `;` literal, blanks dropped.
    pub const fn python() -> Self {
        Policy { semicolon: Semicolon::Literal, blank: Blank::Drop, plus_as_space: true }
    }
    /// Reproduce Node `querystring.parse` / `URLSearchParams`: `;` literal, blanks kept.
    pub const fn node() -> Self {
        Policy { semicolon: Semicolon::Literal, blank: Blank::Keep, plus_as_space: true }
    }
    /// The safe default: WHATWG `URLSearchParams`-aligned (`;` literal, blanks kept).
    pub const fn strict() -> Self {
        Self::node()
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self::strict()
    }
}

/// One decoded `key=value` pair (raw bytes; need not be UTF-8).
pub type Pair = (Vec<u8>, Vec<u8>);

/// The result of parsing a query string.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Parsed {
    /// Pairs in document order, duplicates preserved.
    pub pairs: Vec<Pair>,
    /// Set when a segment was skipped because it contained `;` under [`Semicolon::Reject`].
    pub rejected_semicolon: bool,
}

impl Parsed {
    /// All values for `key`, in document order.
    pub fn get_all<'a>(&'a self, key: &[u8]) -> Vec<&'a [u8]> {
        self.pairs.iter().filter(|(k, _)| k.as_slice() == key).map(|(_, v)| v.as_slice()).collect()
    }
    /// The first value for `key`, if any (the value `.Get`/`.get` return).
    pub fn first<'a>(&'a self, key: &[u8]) -> Option<&'a [u8]> {
        self.pairs.iter().find(|(k, _)| k.as_slice() == key).map(|(_, v)| v.as_slice())
    }
    /// Distinct keys, in first-seen order.
    pub fn keys(&self) -> Vec<&[u8]> {
        let mut out: Vec<&[u8]> = Vec::new();
        for (k, _) in &self.pairs {
            if !out.iter().any(|e| *e == k.as_slice()) {
                out.push(k.as_slice());
            }
        }
        out
    }
}

/// Lossy UTF-8 rendering, for display only.
pub fn to_string_lossy(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if b.is_ascii() {
            s.push(b as char);
        } else {
            s.push('\u{fffd}');
        }
    }
    s
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent/plus-decode one component. Invalid `%` escapes are kept literally
/// (the lenient behaviour shared by Go segments, Python and Node).
fn decode(seg: &[u8], plus_as_space: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(seg.len());
    let mut i = 0;
    while i < seg.len() {
        match seg[i] {
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 < seg.len() {
                    if let (Some(h), Some(l)) = (hex(seg[i + 1]), hex(seg[i + 2])) {
                        out.push((h << 4) | l);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Parse a query string under `policy`.
pub fn parse(query: &[u8], policy: Policy) -> Parsed {
    let mut pairs = Vec::new();
    let mut rejected = false;
    for seg in query.split(|&b| b == b'&') {
        if seg.is_empty() {
            continue; // empty segment (leading/trailing/`&&`): all references skip it
        }
        if policy.semicolon == Semicolon::Reject && seg.contains(&b';') {
            rejected = true;
            continue;
        }
        let (k_raw, v_raw) = match seg.iter().position(|&b| b == b'=') {
            Some(i) => (&seg[..i], &seg[i + 1..]),
            None => (seg, &seg[seg.len()..]), // no '=': empty value
        };
        if policy.blank == Blank::Drop && v_raw.is_empty() {
            continue; // Python default drops empty-valued pairs
        }
        let k = decode(k_raw, policy.plus_as_space);
        let v = decode(v_raw, policy.plus_as_space);
        pairs.push((k, v));
    }
    Parsed { pairs, rejected_semicolon: rejected }
}

/// A class of HTTP-parameter-pollution hazard in a raw query string.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Hazard {
    /// Contains a literal `;`: Go rejects/partial-parses while Python and Node
    /// keep it as a value character — the front end and back end see different
    /// parameter sets (web-cache poisoning / WAF bypass class).
    SemicolonSeparator,
    /// Contains a key with an empty value (`a` or `a=`): Python's default drops
    /// it while Go and Node keep it — a presence check disagrees across layers.
    BlankDrop,
}

/// Scan a raw query for HPP hazards (fast, allocation-light heuristic).
///
/// Mirrors [`diverges`]: a query is flagged here iff the Go/Python/Node presets
/// produce different parameter sets for it (proven by the corpus test).
pub fn hazards(query: &[u8]) -> Vec<Hazard> {
    let mut out = Vec::new();
    let mut semi = false;
    let mut blank = false;
    for seg in query.split(|&b| b == b'&') {
        if seg.is_empty() {
            continue;
        }
        if seg.contains(&b';') {
            semi = true;
        }
        let empty_value = match seg.iter().position(|&b| b == b'=') {
            Some(i) => i + 1 == seg.len(), // `k=`
            None => true,                  // `k`
        };
        if empty_value {
            blank = true;
        }
    }
    if semi {
        out.push(Hazard::SemicolonSeparator);
    }
    if blank {
        out.push(Hazard::BlankDrop);
    }
    out
}

/// Ground truth: do the Go, Python and Node presets parse `query` into
/// different parameter sets? Runs all three parsers and compares their pairs.
pub fn diverges(query: &[u8]) -> bool {
    let g = parse(query, Policy::go()).pairs;
    let p = parse(query, Policy::python()).pairs;
    let n = parse(query, Policy::node()).pairs;
    !(g == p && p == n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_basics() {
        assert_eq!(decode(b"a+b", true), b"a b");
        assert_eq!(decode(b"a+b", false), b"a+b");
        assert_eq!(decode(b"%41%42", true), b"AB");
        assert_eq!(decode(b"%2z", true), b"%2z"); // invalid hex kept literal
        assert_eq!(decode(b"a%", true), b"a%"); // dangling percent kept literal
        assert_eq!(decode(b"1%26b=2", true), b"1&b=2");
    }

    #[test]
    fn empty_key_kept_by_all() {
        for pol in [Policy::go(), Policy::python(), Policy::node()] {
            let p = parse(b"=v&a=1", pol);
            assert_eq!(p.first(b""), Some(&b"v"[..]));
            assert_eq!(p.first(b"a"), Some(&b"1"[..]));
        }
    }

    #[test]
    fn hazards_match_divergence_is_tested_in_corpus() {
        // sanity: a plain query is neither hazardous nor divergent
        assert!(hazards(b"a=1&b=2").is_empty());
        assert!(!diverges(b"a=1&b=2"));
    }
}
