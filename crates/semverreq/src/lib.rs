#![no_std]
#![forbid(unsafe_code)]
//! Zero-dependency npm-compatible semver **range** matcher.
//!
//! Answers `satisfies(version, range)` exactly as [node-semver] does — the npm
//! reference — including the full range grammar (`^`, `~`, `x`/`*` x-ranges,
//! hyphen ranges, `||` unions, comparator sets) and node's prerelease rule
//! (a prerelease version only satisfies a range when a comparator pins the same
//! `major.minor.patch`).
//!
//! This is distinct from Cargo's `semver` crate: that implements Cargo's own
//! `VersionReq` semantics and cannot even parse npm grammar such as `||`,
//! hyphen ranges, or `1.x` x-ranges, so a Rust tool that consumes npm ranges
//! (an SBOM reader, a registry mirror, a policy linter) needs npm semantics,
//! not Cargo's. No `no_std`, zero-dependency crate provided them.
//!
//! * [`satisfies`] — does a version satisfy a range?
//! * [`Range::parse`] / [`Range::test`] — parse once, test many versions.
//! * [`Version::parse`] — a strict SemVer 2.0.0 version (node's default parser).
//!
//! `#![no_std]` (uses `alloc`), no external dependencies, `#![forbid(unsafe_code)]`.
//!
//! [node-semver]: https://github.com/npm/node-semver

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

// ---------------------------------------------------------------------------
// Version (strict SemVer 2.0.0, node's default `new SemVer(..)` grammar).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Ident {
    Num(u64),
    Str(String),
}

/// A parsed SemVer version. Build metadata is parsed but ignored in ordering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<Ident>,
}

fn is_numeric_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// A numeric identifier: `0` or a non-zero digit followed by digits (no leading zero).
fn parse_numeric_id(s: &str) -> Option<u64> {
    if !is_numeric_id(s) {
        return None;
    }
    if s.len() > 1 && s.as_bytes()[0] == b'0' {
        return None;
    }
    s.parse::<u64>().ok()
}

// A prerelease identifier: numeric (no leading zero) or `\d*[a-zA-Z-][a-zA-Z0-9-]*`.
fn parse_pre_ident(s: &str) -> Option<Ident> {
    if s.is_empty() {
        return None;
    }
    if is_numeric_id(s) {
        if s.len() > 1 && s.as_bytes()[0] == b'0' {
            return None;
        }
        return s.parse::<u64>().ok().map(Ident::Num);
    }
    // non-numeric: must contain only [a-zA-Z0-9-] and at least one non-digit
    if s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        Some(Ident::Str(s.to_string()))
    } else {
        None
    }
}

fn parse_pre(s: &str) -> Option<Vec<Ident>> {
    let mut out = Vec::new();
    for part in s.split('.') {
        out.push(parse_pre_ident(part)?);
    }
    Some(out)
}

fn valid_build(s: &str) -> bool {
    // one or more dot-separated [a-zA-Z0-9-]+ identifiers
    s.split('.')
        .all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

impl Version {
    /// Parse a strict SemVer version (optionally `v`-prefixed, as node allows).
    pub fn parse(input: &str) -> Option<Version> {
        let mut s = input;
        if let Some(rest) = s.strip_prefix('v') {
            s = rest;
        }
        // split off build metadata
        let (s, build) = match s.split_once('+') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        if let Some(b) = build {
            if !valid_build(b) {
                return None;
            }
        }
        // split off prerelease
        let (core, pre) = match s.split_once('-') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        let mut it = core.split('.');
        let major = parse_numeric_id(it.next()?)?;
        let minor = parse_numeric_id(it.next()?)?;
        let patch = parse_numeric_id(it.next()?)?;
        if it.next().is_some() {
            return None;
        }
        let pre = match pre {
            Some(p) => parse_pre(p)?,
            None => Vec::new(),
        };
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }

    fn has_pre(&self) -> bool {
        !self.pre.is_empty()
    }

    fn core_eq(&self, o: &Version) -> bool {
        self.major == o.major && self.minor == o.minor && self.patch == o.patch
    }
}

fn cmp_pre_ident(a: &Ident, b: &Ident) -> Ordering {
    match (a, b) {
        (Ident::Num(x), Ident::Num(y)) => x.cmp(y),
        (Ident::Num(_), Ident::Str(_)) => Ordering::Less,
        (Ident::Str(_), Ident::Num(_)) => Ordering::Greater,
        (Ident::Str(x), Ident::Str(y)) => x.cmp(y),
    }
}

fn compare(a: &Version, b: &Version) -> Ordering {
    a.major
        .cmp(&b.major)
        .then(a.minor.cmp(&b.minor))
        .then(a.patch.cmp(&b.patch))
        .then_with(|| match (a.pre.is_empty(), b.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // no prerelease > prerelease
            (false, true) => Ordering::Less,
            (false, false) => {
                let mut i = 0;
                loop {
                    match (a.pre.get(i), b.pre.get(i)) {
                        (None, None) => break Ordering::Equal,
                        (None, Some(_)) => break Ordering::Less,
                        (Some(_), None) => break Ordering::Greater,
                        (Some(x), Some(y)) => {
                            let c = cmp_pre_ident(x, y);
                            if c != Ordering::Equal {
                                break c;
                            }
                            i += 1;
                        }
                    }
                }
            }
        })
}

// ---------------------------------------------------------------------------
// Comparators and ranges.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Lt,
    Lte,
    Gt,
    Gte,
    Eq,
}

#[derive(Clone, Debug)]
struct Comparator {
    op: Op,
    // None = ANY (matches every version, subject to the prerelease rule).
    ver: Option<Version>,
}

impl Comparator {
    fn any() -> Comparator {
        Comparator {
            op: Op::Eq,
            ver: None,
        }
    }

    fn test(&self, v: &Version) -> bool {
        let ver = match &self.ver {
            None => return true,
            Some(x) => x,
        };
        let c = compare(v, ver);
        match self.op {
            Op::Eq => c == Ordering::Equal,
            Op::Lt => c == Ordering::Less,
            Op::Lte => c != Ordering::Greater,
            Op::Gt => c == Ordering::Greater,
            Op::Gte => c != Ordering::Less,
        }
    }
}

/// A parsed npm semver range: a disjunction of comparator sets.
pub struct Range {
    sets: Vec<Vec<Comparator>>,
}

impl Range {
    /// Parse an npm range string. Returns `None` if the range is invalid (the
    /// same strings node-semver rejects).
    pub fn parse(input: &str) -> Option<Range> {
        let normalized = normalize_ws(input);
        let mut sets = Vec::new();
        for seg in normalized.split("||") {
            let set = parse_comparator_set(seg.trim())?;
            // node filters out empty comparator lists; a set is never empty here
            // (an empty segment yields a single ANY comparator), so keep as-is.
            sets.push(set);
        }
        if sets.is_empty() {
            return None;
        }
        // Range-level reduction (node's Range constructor):
        if sets.len() > 1 {
            let first = sets[0].clone();
            sets.retain(|s| !s.first().map(is_null_set).unwrap_or(false));
            if sets.is_empty() {
                sets.push(first);
            } else if sets.len() > 1 {
                // if any set is a lone ANY, the whole range is just that set
                if let Some(anyset) = sets.iter().find(|s| is_any_set(s)).cloned() {
                    sets = alloc::vec![anyset];
                }
            }
        }
        Some(Range { sets })
    }

    /// Does `version` satisfy this range?
    pub fn test(&self, version: &Version) -> bool {
        self.sets.iter().any(|set| test_set(set, version))
    }
}

// node's testSet: all comparators pass, then the prerelease rule.
fn test_set(set: &[Comparator], v: &Version) -> bool {
    for c in set {
        if !c.test(v) {
            return false;
        }
    }
    if v.has_pre() {
        for c in set {
            if let Some(ver) = &c.ver {
                if ver.has_pre() && ver.core_eq(v) {
                    return true;
                }
            }
        }
        return false;
    }
    true
}

/// Does `version` satisfy `range`? Invalid versions or ranges yield `false`.
pub fn satisfies(version: &str, range: &str) -> bool {
    let v = match Version::parse(version) {
        Some(v) => v,
        None => return false,
    };
    match Range::parse(range) {
        Some(r) => r.test(&v),
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Range string parsing (faithful port of node-semver's replacement pipeline).
// ---------------------------------------------------------------------------

fn normalize_ws(s: &str) -> String {
    // trim and collapse all whitespace runs to a single space
    let mut out = String::new();
    let mut prev_space = false;
    for ch in s.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn strip_build(s: &str) -> String {
    // remove `+<build>` occurrences (build cannot bleed into a comparator)
    let mut out = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            // skip build identifier chars
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'.')
            {
                i += 1;
            }
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

// Parse one comparator set (between `||`) into comparators, or None if invalid.
fn parse_comparator_set(seg: &str) -> Option<Vec<Comparator>> {
    let seg = strip_build(seg);

    // hyphen range: the whole set is `<partial> - <partial>`
    if let Some(replaced) = hyphen_replace(&seg) {
        return tokens_to_comparators(&replaced);
    }

    // trim whitespace between an operator and its operand (`> 1.2.3` -> `>1.2.3`,
    // `~ 1.2.3` -> `~1.2.3`, `^ 1.2.3` -> `^1.2.3`)
    let seg = operator_trim(&seg);

    tokens_to_comparators(&seg)
}

fn tokens_to_comparators(seg: &str) -> Option<Vec<Comparator>> {
    // split on spaces, expand each token (caret/tilde/xrange/star) to a string,
    // re-join, re-split, drop >=0.0.0, then parse each as a primitive comparator.
    let mut expanded: Vec<String> = Vec::new();
    for tok in seg.split(' ') {
        if tok.is_empty() {
            continue;
        }
        expanded.push(expand_token(tok));
    }
    let joined = expanded.join(" ");
    let mut comps = Vec::new();
    let mut saw = Vec::new();
    for tok in joined.split_whitespace() {
        let tok = replace_gte0(tok);
        let c = parse_primitive(tok)?;
        // if any comparator is the null set, the whole set is just the null set
        if is_null_set(&c) {
            return Some(alloc::vec![c]);
        }
        let key = (c.op, c.ver.clone());
        if !saw.contains(&key) {
            saw.push(key.clone());
            comps.push(c);
        }
    }
    if comps.is_empty() {
        comps.push(Comparator::any());
    }
    // if more than one comparator and one is ANY, node drops ANY
    if comps.len() > 1 {
        comps.retain(|c| c.ver.is_some());
        if comps.is_empty() {
            comps.push(Comparator::any());
        }
    }
    Some(comps)
}

fn replace_gte0(tok: &str) -> &str {
    if tok == ">=0.0.0" {
        ""
    } else {
        tok
    }
}

// An x-range identifier value.
#[derive(Clone, Copy, PartialEq)]
enum XId {
    Wild,
    Num(u64),
}

fn parse_xid(s: &str) -> Option<XId> {
    if s == "x" || s == "X" || s == "*" {
        Some(XId::Wild)
    } else {
        parse_numeric_id(s).map(XId::Num)
    }
}

// Parse an XRANGEPLAIN: `[v=]*(xr)(.(xr)(.(xr)(-pre)?)?)?` -> (M, m, p, pre).
// Returns None if it doesn't match. `pre` is the raw prerelease string.
struct Partial {
    m: Option<XId>,
    mn: Option<XId>,
    p: Option<XId>,
    pre: Option<String>,
}

fn parse_partial(input: &str) -> Option<Partial> {
    let mut s = input;
    // leading [v=]* (and whitespace already trimmed)
    s = s.trim_start_matches(|c| c == 'v' || c == '=');
    if s.is_empty() {
        return None;
    }
    // split off prerelease (first '-') — only meaningful with 3 components, but
    // node's XRANGEPLAIN attaches it after the optional 3rd; we parse then validate.
    let (core, pre) = match s.split_once('-') {
        Some((a, b)) => (a, Some(b.to_string())),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let m = parse_xid(parts.next()?)?;
    let mn = match parts.next() {
        Some(x) => Some(parse_xid(x)?),
        None => None,
    };
    let p = match parts.next() {
        Some(x) => Some(parse_xid(x)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    // prerelease only valid when all three components are present and numeric;
    // node's XRANGEPLAIN only captures PRERELEASE after the 3rd component.
    if pre.is_some() && p.is_none() {
        return None;
    }
    if let Some(pr) = &pre {
        if parse_pre(pr).is_none() {
            return None;
        }
    }
    Some(Partial {
        m: Some(m),
        mn,
        p,
        pre,
    })
}

fn is_wild(x: Option<XId>) -> bool {
    matches!(x, None | Some(XId::Wild))
}

fn xnum(x: Option<XId>) -> u64 {
    match x {
        Some(XId::Num(n)) => n,
        _ => 0,
    }
}

// Split a leading gtlt operator `((?:<|>)?=?)` from a token: one optional
// `<`/`>` then one optional `=`. Returns (op_str, rest).
fn split_gtlt(tok: &str) -> (&str, &str) {
    let b = tok.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'<' || b[i] == b'>') {
        i += 1;
    }
    if i < b.len() && b[i] == b'=' {
        i += 1;
    }
    (&tok[..i], &tok[i..])
}

fn expand_token(tok: &str) -> String {
    // caret
    if let Some(rest) = tok.strip_prefix('^') {
        if let Some(p) = parse_partial(rest) {
            return replace_caret(&p);
        }
        return tok.to_string();
    }
    // tilde (~ or ~>)
    if let Some(rest) = tok.strip_prefix("~>").or_else(|| tok.strip_prefix('~')) {
        if let Some(p) = parse_partial(rest) {
            return replace_tilde(&p);
        }
        return tok.to_string();
    }
    // star: a bare `*`/`x`/`X` (possibly with gtlt) -> handled by xrange/star
    // gtlt + xrange / primitive
    let (gt, rest) = split_gtlt(tok);
    if let Some(p) = parse_partial(rest) {
        return replace_stars(&replace_xrange(gt, &p, tok));
    }
    replace_stars(tok)
}

// node's replaceStars: remove a `(<|>)?=?\s*\*` occurrence (a bare star means
// "any version", which is the empty comparator).
fn replace_stars(s: &str) -> String {
    let bytes = s.as_bytes();
    // find the star-with-optional-prefix pattern
    let mut i = 0;
    while i < bytes.len() {
        let mut j = i;
        if j < bytes.len() && (bytes[j] == b'<' || bytes[j] == b'>') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'=' {
            j += 1;
        }
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'*' {
            // remove bytes[i..=j]
            let mut out = String::with_capacity(s.len());
            out.push_str(&s[..i]);
            out.push_str(&s[j + 1..]);
            return out;
        }
        i += 1;
    }
    s.to_string()
}

fn fmt_pre(pre: &Option<String>) -> String {
    match pre {
        Some(p) => {
            let mut s = String::from("-");
            s.push_str(p);
            s
        }
        None => String::new(),
    }
}

// ~ ranges. Default options (z = "").
fn replace_tilde(p: &Partial) -> String {
    let m = p.m;
    if is_wild(m) {
        return String::new();
    }
    let mv = xnum(m);
    if is_wild(p.mn) {
        return alloc::format!(">={mv}.0.0 <{}.0.0-0", mv + 1);
    }
    let mnv = xnum(p.mn);
    if is_wild(p.p) {
        // ~1.2 == >=1.2.0 <1.3.0-0
        return alloc::format!(">={mv}.{mnv}.0 <{mv}.{}.0-0", mnv + 1);
    }
    let pv = xnum(p.p);
    if let Some(_) = &p.pre {
        alloc::format!(
            ">={mv}.{mnv}.{pv}{} <{mv}.{}.0-0",
            fmt_pre(&p.pre),
            mnv + 1
        )
    } else {
        alloc::format!(">={mv}.{mnv}.{pv} <{mv}.{}.0-0", mnv + 1)
    }
}

// ^ ranges. Default options (z = "").
fn replace_caret(p: &Partial) -> String {
    let m = p.m;
    if is_wild(m) {
        return String::new();
    }
    let mv = xnum(m);
    if is_wild(p.mn) {
        return alloc::format!(">={mv}.0.0 <{}.0.0-0", mv + 1);
    }
    let mnv = xnum(p.mn);
    if is_wild(p.p) {
        if mv == 0 {
            return alloc::format!(">={mv}.{mnv}.0 <{mv}.{}.0-0", mnv + 1);
        }
        return alloc::format!(">={mv}.{mnv}.0 <{}.0.0-0", mv + 1);
    }
    let pv = xnum(p.p);
    let pre = fmt_pre(&p.pre);
    if p.pre.is_some() {
        if mv == 0 {
            if mnv == 0 {
                alloc::format!(">={mv}.{mnv}.{pv}{pre} <{mv}.{mnv}.{}-0", pv + 1)
            } else {
                alloc::format!(">={mv}.{mnv}.{pv}{pre} <{mv}.{}.0-0", mnv + 1)
            }
        } else {
            alloc::format!(">={mv}.{mnv}.{pv}{pre} <{}.0.0-0", mv + 1)
        }
    } else if mv == 0 {
        if mnv == 0 {
            alloc::format!(">={mv}.{mnv}.{pv} <{mv}.{mnv}.{}-0", pv + 1)
        } else {
            alloc::format!(">={mv}.{mnv}.{pv} <{mv}.{}.0-0", mnv + 1)
        }
    } else {
        alloc::format!(">={mv}.{mnv}.{pv} <{}.0.0-0", mv + 1)
    }
}

fn invalid_xrange_order(p: &Partial) -> bool {
    (is_wild(p.m) && !is_wild(p.mn)) || (is_wild(p.mn) && p.p.is_some() && !is_wild(p.p))
}

// x-ranges and plain primitives. `orig` is the unexpanded token (returned when
// the x-range order is invalid, as node does).
fn replace_xrange(gtlt: &str, p: &Partial, orig: &str) -> String {
    if invalid_xrange_order(p) {
        return orig.to_string();
    }
    let mut gtlt = gtlt;
    let x_m = is_wild(p.m);
    let x_mn = x_m || is_wild(p.mn);
    let x_p = x_mn || is_wild(p.p);
    let any_x = x_p;

    if gtlt == "=" && any_x {
        gtlt = "";
    }

    // default options: pr becomes "-0" only on the `<` branch below
    if x_m {
        if gtlt == ">" || gtlt == "<" {
            return String::from("<0.0.0-0");
        }
        return String::from("*");
    }

    let mut mv = xnum(p.m);
    let mut mnv = xnum(p.mn);
    let mut pv = xnum(p.p);
    let mut op = gtlt.to_string();
    let mut pr = String::new();

    if !gtlt.is_empty() && any_x {
        if x_mn {
            mnv = 0;
        }
        pv = 0;
        if gtlt == ">" {
            op = String::from(">=");
            if x_mn {
                mv += 1;
                mnv = 0;
                pv = 0;
            } else {
                mnv += 1;
                pv = 0;
            }
        } else if gtlt == "<=" {
            op = String::from("<");
            if x_mn {
                mv += 1;
            } else {
                mnv += 1;
            }
        }
        if op == "<" {
            pr = String::from("-0");
        }
        return alloc::format!("{op}{mv}.{mnv}.{pv}{pr}");
    } else if x_mn {
        return alloc::format!(">={mv}.0.0 <{}.0.0-0", mv + 1);
    } else if x_p {
        return alloc::format!(">={mv}.{mnv}.0 <{mv}.{}.0-0", mnv + 1);
    }

    // no wildcard: a plain primitive `gtlt + M.m.p[-pre]`
    let pre = fmt_pre(&p.pre);
    alloc::format!("{op}{mv}.{mnv}.{pv}{pre}")
}

// Parse a primitive comparator token `(<|>)?=? FULLVERSION` or empty -> ANY.
fn parse_primitive(tok: &str) -> Option<Comparator> {
    if tok.is_empty() {
        return Some(Comparator::any());
    }
    let (gt, rest) = split_gtlt(tok);
    let op = match gt {
        "" | "=" => Op::Eq,
        "<" => Op::Lt,
        "<=" => Op::Lte,
        ">" => Op::Gt,
        ">=" => Op::Gte,
        _ => return None,
    };
    if rest.is_empty() {
        return None;
    }
    let ver = Version::parse(rest)?;
    Some(Comparator {
        op,
        ver: Some(ver),
    })
}

// Trim whitespace between an operator (`<`,`>`,`<=`,`>=`,`=`,`~`,`~>`,`^`) and
// its operand, mirroring node's COMPARATORTRIM / TILDETRIM / CARETTRIM.
fn operator_trim(seg: &str) -> String {
    let toks: Vec<&str> = seg.split(' ').filter(|t| !t.is_empty()).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        if (t == "<" || t == ">" || t == "<=" || t == ">=" || t == "=" || t == "~" || t == "~>"
            || t == "^")
            && i + 1 < toks.len()
        {
            let mut joined = String::from(t);
            joined.push_str(toks[i + 1]);
            out.push(joined);
            i += 2;
        } else {
            out.push(t.to_string());
            i += 1;
        }
    }
    out.join(" ")
}

// Hyphen range: `<partial> - <partial>` as the whole set. Returns the expanded
// `>=.. <=..` string, or None if the set is not a hyphen range.
fn hyphen_replace(seg: &str) -> Option<String> {
    // must contain ` - ` and split into exactly two partials
    let idx = seg.find(" - ")?;
    let from_s = seg[..idx].trim();
    let to_s = seg[idx + 3..].trim();
    if from_s.is_empty() || to_s.is_empty() {
        return None;
    }
    // both sides must be a single partial token (no spaces)
    if from_s.contains(' ') || to_s.contains(' ') {
        return None;
    }
    let f = parse_partial(from_s)?;
    let t = parse_partial(to_s)?;

    let from = if is_wild(f.m) {
        String::new()
    } else if is_wild(f.mn) {
        alloc::format!(">={}.0.0", xnum(f.m))
    } else if is_wild(f.p) {
        alloc::format!(">={}.{}.0", xnum(f.m), xnum(f.mn))
    } else if f.pre.is_some() {
        alloc::format!(">={}.{}.{}{}", xnum(f.m), xnum(f.mn), xnum(f.p), fmt_pre(&f.pre))
    } else {
        alloc::format!(">={}.{}.{}", xnum(f.m), xnum(f.mn), xnum(f.p))
    };

    let to = if is_wild(t.m) {
        String::new()
    } else if is_wild(t.mn) {
        alloc::format!("<{}.0.0-0", xnum(t.m) + 1)
    } else if is_wild(t.p) {
        alloc::format!("<{}.{}.0-0", xnum(t.m), xnum(t.mn) + 1)
    } else if t.pre.is_some() {
        alloc::format!("<={}.{}.{}{}", xnum(t.m), xnum(t.mn), xnum(t.p), fmt_pre(&t.pre))
    } else {
        alloc::format!("<={}.{}.{}", xnum(t.m), xnum(t.mn), xnum(t.p))
    };

    Some(alloc::format!("{from} {to}").trim().to_string())
}

// A comparator is the null set `<0.0.0-0` (matches nothing).
fn is_null_set(c: &Comparator) -> bool {
    c.op == Op::Lt
        && matches!(
            &c.ver,
            Some(v) if v.major == 0 && v.minor == 0 && v.patch == 0
                && v.pre == alloc::vec![Ident::Num(0)]
        )
}

// A set that is a single ANY comparator (matches every non-prerelease version).
fn is_any_set(set: &[Comparator]) -> bool {
    set.len() == 1 && set[0].ver.is_none()
}

/// True iff `range` is a valid npm range (the strings node-semver accepts).
pub fn valid_range(range: &str) -> bool {
    Range::parse(range).is_some()
}
