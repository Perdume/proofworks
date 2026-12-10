//! `verdiff` — a zero-dependency detector for version strings that **SemVer
//! 2.0.0, PEP 440 and Go module semver interpret differently**.
//!
//! The same string in a manifest, lockfile or tag can be valid in one ecosystem
//! and invalid in another, or — worse — valid in all three but *ordered*
//! differently. A tool that resolves, compares, pins or audits dependencies
//! across ecosystems silently disagrees about which version it is looking at.
//!
//! Measured against the three reference implementations (research/round25):
//!
//! | string        | SemVer (node-semver) | PEP 440 (packaging) | Go (x/mod/semver) |
//! |---------------|----------------------|---------------------|-------------------|
//! | `1.0`         | invalid              | `1.0`               | `v1.0.0`          |
//! | `01.2.3`      | invalid              | `1.2.3`             | invalid           |
//! | `1.2.3-1`     | pre-release (`<1.2.3`) | **post** (`>1.2.3`) | pre-release     |
//! | `1.2.3-r1`    | pre-release (`<1.2.3`) | **post** (`>1.2.3`) | pre-release     |
//! | `1.2.3+b`     | build (ignored)      | **local** (`>1.2.3`)| build (ignored)   |
//! | `1.0.0-alpha.beta` | valid           | **invalid**         | valid             |
//!
//! [`parse`] / [`compare`] implement strict SemVer 2.0.0 (matching node-semver);
//! [`pep440::parse`] splits a PEP 440 version into pre/post/dev/local segments
//! and prints `packaging`'s normal form; [`accepts`] answers each ecosystem's
//! validity; [`hazards`] / [`is_divergent`] flag a string whose meaning is not
//! portable.
//!
//! ```
//! use verdiff::{is_divergent, accepts, Ecosystem};
//! assert!(accepts(Ecosystem::Pep440, "1.0"));
//! assert!(!accepts(Ecosystem::Semver, "1.0"));
//! assert!(is_divergent("1.0"));          // valid in PEP 440 / Go, not SemVer
//! assert!(!is_divergent("1.2.3"));       // portable everywhere
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// node-semver enforces that each numeric core component is a safe integer.
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991; // 2^53 - 1

/// The three version ecosystems `verdiff` knows about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ecosystem {
    /// Strict SemVer 2.0.0, as accepted by node-semver (`v` prefix and
    /// surrounding whitespace tolerated).
    Semver,
    /// PEP 440, as accepted by Python's `packaging.version.Version`.
    Pep440,
    /// Go module semver (`golang.org/x/mod/semver`), i.e. `vMAJOR[.MINOR[.PATCH]]…`.
    /// [`accepts`] takes the string either as a tag (`v1.2.3`) or bare
    /// (`1.2.3`, read as `v1.2.3`); only a lowercase `v` is Go's prefix.
    Go,
}

// ---------------------------------------------------------------------------
// SemVer 2.0.0 (node-semver semantics).
// ---------------------------------------------------------------------------

/// A parsed SemVer 2.0.0 version.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Semver {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Dot-separated pre-release identifiers (empty if none).
    pub pre: Vec<String>,
    /// Dot-separated build identifiers (ignored for precedence).
    pub build: Vec<String>,
}

fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}
fn ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

/// A numeric core component: digits, no leading zero unless exactly "0",
/// value within node-semver's safe-integer bound.
fn parse_core_num(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.is_empty() || !b.iter().all(|&c| is_digit(c)) {
        return None;
    }
    if b.len() > 1 && b[0] == b'0' {
        return None;
    }
    let n: u64 = s.parse().ok()?;
    if n > MAX_SAFE_INTEGER {
        return None;
    }
    Some(n)
}

/// Dot-separated pre-release identifiers: each non-empty `[0-9A-Za-z-]+`, and a
/// purely numeric identifier must not have a leading zero.
fn valid_pre(s: &str) -> Option<Vec<String>> {
    if s.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for id in s.split('.') {
        let b = id.as_bytes();
        if b.is_empty() || !b.iter().all(|&c| ident_char(c)) {
            return None;
        }
        if b.iter().all(|&c| is_digit(c)) && b.len() > 1 && b[0] == b'0' {
            return None;
        }
        out.push(id.into());
    }
    Some(out)
}

/// Dot-separated build identifiers: each non-empty `[0-9A-Za-z-]+`.
fn valid_build(s: &str) -> Option<Vec<String>> {
    if s.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for id in s.split('.') {
        let b = id.as_bytes();
        if b.is_empty() || !b.iter().all(|&c| ident_char(c)) {
            return None;
        }
        out.push(id.into());
    }
    Some(out)
}

/// Parse a SemVer 2.0.0 version with node-semver's leniency (trim surrounding
/// whitespace, accept a single leading lowercase `v`; node-semver rejects `V`).
pub fn parse(input: &str) -> Option<Semver> {
    let s = input.trim_matches(|c: char| c.is_ascii_whitespace());
    let s = s.strip_prefix('v').unwrap_or(s);

    // split off build (first '+'), then pre-release (first '-' after core).
    let (core_pre, build) = match s.split_once('+') {
        Some((cp, b)) => (cp, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match core_pre.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core_pre, None),
    };

    let mut it = core.split('.');
    let major = parse_core_num(it.next()?)?;
    let minor = parse_core_num(it.next()?)?;
    let patch = parse_core_num(it.next()?)?;
    if it.next().is_some() {
        return None; // more than three core components
    }

    let pre = match pre {
        Some(p) => valid_pre(p)?,
        None => Vec::new(),
    };
    let build = match build {
        Some(b) => valid_build(b)?,
        None => Vec::new(),
    };
    Some(Semver { major, minor, patch, pre, build })
}

fn cmp_pre_ident(a: &str, b: &str) -> Ordering {
    let an = a.bytes().all(|c| is_digit(c));
    let bn = b.bytes().all(|c| is_digit(c));
    match (an, bn) {
        (true, true) => {
            // both numeric: compare by length then lexically (no leading zeros)
            a.len().cmp(&b.len()).then_with(|| a.cmp(b))
        }
        (true, false) => Ordering::Less,    // numeric < alphanumeric
        (false, true) => Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

/// SemVer 2.0.0 precedence (§11). Build metadata is ignored.
pub fn compare(a: &Semver, b: &Semver) -> Ordering {
    a.major
        .cmp(&b.major)
        .then_with(|| a.minor.cmp(&b.minor))
        .then_with(|| a.patch.cmp(&b.patch))
        .then_with(|| match (a.pre.is_empty(), b.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // release > pre-release
            (false, true) => Ordering::Less,
            (false, false) => {
                for (x, y) in a.pre.iter().zip(b.pre.iter()) {
                    let o = cmp_pre_ident(x, y);
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                a.pre.len().cmp(&b.pre.len())
            }
        })
}

// ---------------------------------------------------------------------------
// Go module semver: vMAJOR[.MINOR[.PATCH]][-prerelease][+build].
// ---------------------------------------------------------------------------

fn go_num(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.iter().all(|&c| is_digit(c)) && !(b.len() > 1 && b[0] == b'0')
}

fn go_accepts(s: &str) -> bool {
    let (core_pre, build) = match s.split_once('+') {
        Some((cp, b)) => (cp, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match core_pre.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (core_pre, None),
    };
    let comps: Vec<&str> = core.split('.').collect();
    if comps.is_empty() || comps.len() > 3 || !comps.iter().all(|c| go_num(c)) {
        return false;
    }
    // Go allows a pre-release or build only on a full MAJOR.MINOR.PATCH core.
    if (pre.is_some() || build.is_some()) && comps.len() != 3 {
        return false;
    }
    if let Some(p) = pre {
        if valid_pre(p).is_none() {
            return false;
        }
    }
    if let Some(b) = build {
        if valid_build(b).is_none() {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// PEP 440 acceptance (Python `packaging` VERSION_PATTERN).
// ---------------------------------------------------------------------------

pub mod pep440;
pub mod pep508;

/// Whether `ecosystem` accepts `s` as a version.
///
/// For [`Ecosystem::Go`] the string is `semver.IsValid(s)` when it already
/// starts with `v`, and `semver.IsValid("v" + s)` otherwise, so `v1.2.3` and
/// `1.2.3` both name the Go version `v1.2.3`.
///
/// ```
/// use verdiff::{accepts, Ecosystem};
/// assert!(accepts(Ecosystem::Go, "v1.2.3"));
/// assert!(accepts(Ecosystem::Go, "1.2.3"));
/// assert!(!accepts(Ecosystem::Go, "V1.2.3")); // Go's prefix is lowercase only
/// ```
pub fn accepts(ecosystem: Ecosystem, s: &str) -> bool {
    match ecosystem {
        Ecosystem::Semver => parse(s).is_some(),
        Ecosystem::Go => go_accepts(s.strip_prefix('v').unwrap_or(s)),
        Ecosystem::Pep440 => pep440::accepts(s),
    }
}

// ---------------------------------------------------------------------------
// Divergence detection.
// ---------------------------------------------------------------------------

/// A way in which a version string's meaning is not portable across ecosystems.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hazard {
    /// The three ecosystems do not agree on whether the string is a valid
    /// version at all.
    AcceptanceDiverges,
    /// SemVer reads the suffix as a *pre-release* (sorts **before** the base
    /// version) while PEP 440 reads it as a *post-release* (sorts **after**).
    /// The orderings are opposite. E.g. `1.2.3-1`, `1.2.3-post.1`,
    /// `1.2.3-rev1`, `1.2.3-r1`, `1.2.3-1.dev`.
    Pep440PostNotPre,
    /// SemVer carries build metadata (ignored for precedence) that PEP 440
    /// treats as a *local version*, which sorts **after** the base version.
    /// E.g. `1.2.3+build`.
    Pep440BuildIsLocal,
}

/// Flags every way `s` is interpreted differently across SemVer, PEP 440 and Go.
pub fn hazards(s: &str) -> Vec<Hazard> {
    let sv = accepts(Ecosystem::Semver, s);
    let pp = accepts(Ecosystem::Pep440, s);
    let go = accepts(Ecosystem::Go, s);
    let mut out = Vec::new();
    if !(sv == pp && pp == go) {
        out.push(Hazard::AcceptanceDiverges);
    }
    // Semantic reinterpretations when SemVer and PEP 440 both accept.
    if sv && pp {
        if let (Some(v), Some(p)) = (parse(s), pep440::parse(s)) {
            if !v.pre.is_empty() && p.position() == Ordering::Greater {
                out.push(Hazard::Pep440PostNotPre);
            }
            if !v.build.is_empty() {
                out.push(Hazard::Pep440BuildIsLocal);
            }
        }
    }
    out
}

/// Whether `s` is interpreted differently across the three ecosystems.
pub fn is_divergent(s: &str) -> bool {
    !hazards(s).is_empty()
}
