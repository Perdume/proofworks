//! How big a version change is: exactly as node-semver says for npm (and
//! Cargo, whose versions are SemVer too), and by the same rules applied to
//! PEP 440 release segments and Go versions for the other formats.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use verdiff::pep440::{self, Pep440};

use crate::Versioning;

/// node-semver `diff(a, b)` (semver 7.5.2+ semantics).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// `major`
    Major,
    /// `premajor`: the higher version is a prerelease of a new major.
    Premajor,
    /// `minor`
    Minor,
    /// `preminor`
    Preminor,
    /// `patch`
    Patch,
    /// `prepatch`
    Prepatch,
    /// `prerelease`: both share major.minor.patch and differ in prerelease.
    Prerelease,
}

impl Level {
    /// node-semver's name for the level.
    pub fn name(self) -> &'static str {
        match self {
            Level::Major => "major",
            Level::Premajor => "premajor",
            Level::Minor => "minor",
            Level::Preminor => "preminor",
            Level::Patch => "patch",
            Level::Prepatch => "prepatch",
            Level::Prerelease => "prerelease",
        }
    }
}

/// `semver.compare(a, b)` for two strict versions; `None` if either is not one.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let x = verdiff::parse(a)?;
    let y = verdiff::parse(b)?;
    Some(verdiff::compare(&x, &y))
}

/// `semver.diff(a, b)`: `None` when either is not a strict SemVer version or
/// the two have equal precedence.
pub fn diff(a: &str, b: &str) -> Option<Level> {
    let v1 = verdiff::parse(a)?;
    let v2 = verdiff::parse(b)?;
    let cmp = verdiff::compare(&v1, &v2);
    if cmp == Ordering::Equal {
        return None;
    }
    let (high, low) = if cmp == Ordering::Greater {
        (&v1, &v2)
    } else {
        (&v2, &v1)
    };
    let high_pre = !high.pre.is_empty();
    let low_pre = !low.pre.is_empty();
    if low_pre && !high_pre {
        // prerelease -> release
        if low.patch == 0 && low.minor == 0 {
            return Some(Level::Major);
        }
        if (low.major, low.minor, low.patch) == (high.major, high.minor, high.patch) {
            if low.minor != 0 && low.patch == 0 {
                return Some(Level::Minor);
            }
            return Some(Level::Patch);
        }
    }
    let pre = high_pre;
    Some(if v1.major != v2.major {
        if pre { Level::Premajor } else { Level::Major }
    } else if v1.minor != v2.minor {
        if pre { Level::Preminor } else { Level::Minor }
    } else if v1.patch != v2.patch {
        if pre { Level::Prepatch } else { Level::Patch }
    } else {
        Level::Prerelease
    })
}

/// Whether `to` falls outside `^from` (node-semver `satisfies(to, '^' + from)`
/// is false): a caret range on the old version would not have picked it.
pub fn leaves_caret(from: &str, to: &str) -> bool {
    match (verdiff::parse(from), verdiff::parse(to)) {
        (Some(_), Some(_)) => !semverreq::satisfies(to.trim(), &format!("^{}", from.trim())),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Versioning-aware entry points
// ---------------------------------------------------------------------------

/// Whether `v` is a version of the scheme (else it sorts after every version,
/// by text, and changes to or from it are `changed`).
pub fn is_version(scheme: Versioning, v: &str) -> bool {
    match scheme {
        Versioning::Semver => verdiff::parse(v).is_some(),
        Versioning::Pep440 => pep440::parse(v).is_some(),
        Versioning::Go => go_module(v).is_some() || gover(v).is_some(),
    }
}

/// Order two versions of the scheme; `None` if either is not one.
pub fn compare_in(scheme: Versioning, a: &str, b: &str) -> Option<Ordering> {
    match scheme {
        Versioning::Semver => compare(a, b),
        Versioning::Pep440 => Some(pep440::compare(&pep440::parse(a)?, &pep440::parse(b)?)),
        Versioning::Go => match (go_module(a), go_module(b)) {
            (Some(x), Some(y)) => Some(verdiff::compare(&x, &y)),
            _ => Some(gover_cmp(&gover(a)?, &gover(b)?)),
        },
    }
}

/// The level of a change between two versions of the scheme.
///
/// * SemVer: node-semver's `semver.diff`.
/// * Go modules: the same, on the version without its `v` (Go orders module
///   versions by SemVer precedence). Go toolchain versions (`1.21` to
///   `1.22.3`): minor or patch by the changed number, `prerelease` for `rc`
///   and `beta` steps.
/// * PEP 440: `semver.diff`'s rules on the release segment (major, minor,
///   micro; an epoch change is major, a change past the third number is
///   patch), with `is_prerelease` (a pre or dev release) as SemVer's
///   prerelease; when the release segment is equal, a post-release or local
///   label change is `patch` and a pre or dev change is `prerelease`.
pub fn diff_in(scheme: Versioning, a: &str, b: &str) -> Option<Level> {
    match scheme {
        Versioning::Semver => diff(a, b),
        Versioning::Pep440 => pep440_diff(&pep440::parse(a)?, &pep440::parse(b)?),
        Versioning::Go => {
            if let (Some(x), Some(y)) = (go_canonical(a), go_canonical(b)) {
                diff(&x, &y)
            } else {
                gover_diff(&gover(a)?, &gover(b)?)
            }
        }
    }
}

/// Whether an upgrade from `from` to `to` leaves the caret range of `from`.
///
/// * SemVer and Go modules: node-semver `!satisfies(to, '^' + from)`.
/// * PEP 440: Poetry's caret, `^from` = `>=from,<next_breaking(from)`
///   (poetry-core `Version.next_breaking`: the next major, or for `0.x` the
///   next minor, or for `0.0.x` the next micro, counting only the numbers
///   written), whose exclusive upper bound also excludes pre and dev releases
///   of the bound (`<2.0` rejects `2.0a1`), as poetry-core's
///   `VersionRange.allows` does.
/// * Go toolchain versions: never (Go 1 promises compatibility).
pub fn leaves_caret_in(scheme: Versioning, from: &str, to: &str) -> bool {
    match scheme {
        Versioning::Semver => leaves_caret(from, to),
        Versioning::Pep440 => match (pep440::parse(from), pep440::parse(to)) {
            (Some(f), Some(t)) => !poetry_caret_allows(&f, &t),
            _ => false,
        },
        Versioning::Go => match (go_canonical(from), go_canonical(to)) {
            (Some(f), Some(t)) => leaves_caret(&f, &t),
            _ => false,
        },
    }
}

/// The caret group of a version: versions in one group are what `^` accepts
/// from its lowest member (`1.x`, `0.2.x`, `0.0.3`). Used to pair the old and
/// new versions of a name that has several.
pub fn caret_group(scheme: Versioning, v: &str) -> Option<(String, String, String)> {
    let num = |n: u64| format!("{n}");
    let semver_group = |s: verdiff::Semver| {
        if s.major > 0 {
            (num(s.major), String::from("*"), String::from("*"))
        } else if s.minor > 0 {
            (String::from("0"), num(s.minor), String::from("*"))
        } else {
            (String::from("0"), String::from("0"), num(s.patch))
        }
    };
    match scheme {
        Versioning::Semver => verdiff::parse(v).map(semver_group),
        Versioning::Go => go_module(v).map(semver_group),
        Versioning::Pep440 => {
            let p = pep440::parse(v)?;
            let r = |i: usize| {
                p.release
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| String::from("0"))
            };
            let e = if p.epoch == "0" {
                String::new()
            } else {
                format!("{}!", p.epoch)
            };
            Some(if r(0) != "0" {
                (format!("{e}{}", r(0)), String::from("*"), String::from("*"))
            } else if r(1) != "0" {
                (format!("{e}0"), r(1), String::from("*"))
            } else {
                (format!("{e}0"), String::from("0"), r(2))
            })
        }
    }
}

/// A Go module version as `golang.org/x/mod/semver` reads it: `v`, then
/// `MAJOR[.MINOR[.PATCH[-PRERELEASE][+BUILD]]]` (the shorthands `v1` and
/// `v1.2` mean `v1.0.0` and `v1.2.0`; numbers without leading zeros), as the
/// SemVer version Go orders it by. Pseudo-versions and `+incompatible` are
/// ordinary SemVer here. A bare `1.2.3` is not a module version.
pub fn go_canonical(v: &str) -> Option<String> {
    let rest = v.strip_prefix('v')?;
    let num = |s: &str| -> Option<usize> {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 || (n > 1 && s.starts_with('0')) {
            None
        } else {
            Some(n)
        }
    };
    let ident_ok = |id: &str, numeric_rule: bool| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !(numeric_rule
                && id.len() > 1
                && id.starts_with('0')
                && id.bytes().all(|b| b.is_ascii_digit()))
    };
    let n = num(rest)?;
    let major = &rest[..n];
    let mut x = &rest[n..];
    if x.is_empty() {
        return Some(alloc::format!("{major}.0.0"));
    }
    x = x.strip_prefix('.')?;
    let n = num(x)?;
    let minor = &x[..n];
    x = &x[n..];
    if x.is_empty() {
        return Some(alloc::format!("{major}.{minor}.0"));
    }
    x = x.strip_prefix('.')?;
    let n = num(x)?;
    let patch = &x[..n];
    x = &x[n..];
    let mut out = alloc::format!("{major}.{minor}.{patch}");
    if let Some(p) = x.strip_prefix('-') {
        let end = p.find('+').unwrap_or(p.len());
        if !p[..end].split('.').all(|id| ident_ok(id, true)) {
            return None;
        }
        out.push('-');
        out.push_str(&p[..end]);
        x = &p[end..];
    }
    if let Some(b) = x.strip_prefix('+') {
        if !b.split('.').all(|id| ident_ok(id, false)) {
            return None;
        }
        out.push('+');
        out.push_str(b);
        x = "";
    }
    if !x.is_empty() {
        return None;
    }
    Some(out)
}

fn go_module(v: &str) -> Option<verdiff::Semver> {
    verdiff::parse(&go_canonical(v)?)
}

// --- PEP 440 ----------------------------------------------------------------

/// Compare two PEP 440 numbers (decimal strings without leading zeros).
fn num_cmp(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn rel(p: &Pep440, i: usize) -> &str {
    p.release.get(i).map(String::as_str).unwrap_or("0")
}

/// The release segment with trailing zeros dropped, for equality.
fn trimmed(p: &Pep440) -> &[String] {
    let mut n = p.release.len();
    while n > 0 && p.release[n - 1] == "0" {
        n -= 1;
    }
    &p.release[..n]
}

fn pep440_diff(v1: &Pep440, v2: &Pep440) -> Option<Level> {
    let cmp = pep440::compare(v1, v2);
    if cmp == Ordering::Equal {
        return None;
    }
    let (high, low) = if cmp == Ordering::Greater {
        (v1, v2)
    } else {
        (v2, v1)
    };
    let high_pre = high.is_prerelease();
    let low_pre = low.is_prerelease();
    let same_mmp = |a: &Pep440, b: &Pep440| {
        a.epoch == b.epoch && (0..3).all(|i| num_cmp(rel(a, i), rel(b, i)) == Ordering::Equal)
    };
    if low_pre && !high_pre {
        if rel(low, 2) == "0" && rel(low, 1) == "0" {
            return Some(Level::Major);
        }
        if same_mmp(low, high) && trimmed(low) == trimmed(high) {
            if rel(low, 1) != "0" && rel(low, 2) == "0" {
                return Some(Level::Minor);
            }
            return Some(Level::Patch);
        }
    }
    let pre = high_pre;
    let pick = |plain: Level, prerelease: Level| if pre { prerelease } else { plain };
    Some(if v1.epoch != v2.epoch || rel(v1, 0) != rel(v2, 0) {
        pick(Level::Major, Level::Premajor)
    } else if rel(v1, 1) != rel(v2, 1) {
        pick(Level::Minor, Level::Preminor)
    } else if rel(v1, 2) != rel(v2, 2) || trimmed(v1) != trimmed(v2) {
        pick(Level::Patch, Level::Prepatch)
    } else if !v1.is_prerelease() && !v2.is_prerelease() {
        Level::Patch // a post-release or local label
    } else {
        Level::Prerelease
    })
}

/// poetry-core `parse_constraint('^' + from).allows(to)`.
fn poetry_caret_allows(from: &Pep440, to: &Pep440) -> bool {
    // allowed min: `from`, inclusive; a local label on `to` is ignored when
    // `from` has none
    let to_cmp = if from.local.is_none() && to.local.is_some() {
        to.public()
    } else {
        to.clone()
    };
    if pep440::compare(&to_cmp, from) == Ordering::Less {
        return false;
    }
    // next_breaking on the stable version (pre, dev and local dropped; post
    // kept only without a pre)
    let n = from.release.len();
    let major_pos = if rel(from, 0) != "0" || n < 2 {
        0
    } else if rel(from, 1) != "0" || n < 3 {
        1
    } else {
        2
    };
    let mut release: Vec<String> = (0..=major_pos)
        .map(|i| String::from(rel(from, i)))
        .collect();
    release[major_pos] = increment(&release[major_pos]);
    // the exclusive bound of a stable version is its first dev release
    let upper = Pep440 {
        epoch: from.epoch.clone(),
        release,
        pre: None,
        post: None,
        dev: Some(String::from("0")),
        local: None,
    };
    pep440::compare(&to_cmp, &upper) == Ordering::Less
}

fn increment(n: &str) -> String {
    let mut d: Vec<u8> = n.bytes().collect();
    let mut i = d.len();
    loop {
        if i == 0 {
            d.insert(0, b'1');
            break;
        }
        i -= 1;
        if d[i] == b'9' {
            d[i] = b'0';
        } else {
            d[i] += 1;
            break;
        }
    }
    String::from_utf8(d).unwrap_or_default()
}

// --- Go toolchain versions (cmd/go/internal/gover) --------------------------

/// A Go toolchain or language version: `1.21`, `1.21rc1`, `1.21.0`,
/// `1.9beta2`, with an optional `go` prefix (`go1.21.0` in a `toolchain` line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gover {
    major: String,
    minor: String,
    patch: String,
    kind: String,
    pre: String,
}

/// gover.cutInt: a decimal without an unnecessary leading zero, and the rest.
fn cut_int(x: &str) -> Option<(&str, &str)> {
    let n = x.bytes().take_while(u8::is_ascii_digit).count();
    if n == 0 || (n > 1 && x.starts_with('0')) {
        return None;
    }
    Some((&x[..n], &x[n..]))
}

/// gover.Parse (Go 1.24 `internal/gover`): `None` if the string is not a Go
/// version. `1` reads as `1.0.0` and `1.20` as `1.20.0`, but from Go 1.21 on
/// `1.21` (the language) is before `1.21rc1` and `1.21.0`. A `go` prefix (a
/// `toolchain` line's `go1.21.0`) is dropped first.
pub fn gover(v: &str) -> Option<Gover> {
    let v = v.strip_prefix("go").unwrap_or(v);
    let s = String::from;
    let (major, x) = cut_int(v)?;
    let mut g = Gover {
        major: s(major),
        minor: String::new(),
        patch: String::new(),
        kind: String::new(),
        pre: String::new(),
    };
    if x.is_empty() {
        g.minor = s("0");
        g.patch = s("0");
        return Some(g);
    }
    let (minor, x) = cut_int(x.strip_prefix('.')?)?;
    g.minor = s(minor);
    if x.is_empty() {
        if num_cmp(minor, "21") == Ordering::Less {
            g.patch = s("0");
        }
        return Some(g);
    }
    if let Some(p) = x.strip_prefix('.') {
        let (patch, rest) = cut_int(p)?;
        if !rest.is_empty() {
            return None;
        }
        g.patch = s(patch);
        return Some(g);
    }
    let i = x.bytes().take_while(|b| !b.is_ascii_digit()).count();
    if i == 0 || !x.as_bytes()[..i].iter().all(u8::is_ascii_lowercase) {
        return None;
    }
    g.kind = s(&x[..i]);
    let x = &x[i..];
    if x.is_empty() {
        return Some(g);
    }
    let (pre, rest) = cut_int(x)?;
    if !rest.is_empty() {
        return None;
    }
    g.pre = s(pre);
    Some(g)
}

/// gover.Compare: numbers numerically (missing sorts first), then the kind
/// (`""` < `alpha` < `beta` < `rc`), then its number. So `1.21` < `1.21rc1`
/// < `1.21.0` < `1.21.1`.
pub fn gover_cmp(x: &Gover, y: &Gover) -> Ordering {
    let n = |a: &str, b: &str| num_cmp(a, b);
    n(&x.major, &y.major)
        .then_with(|| n(&x.minor, &y.minor))
        .then_with(|| n(&x.patch, &y.patch))
        .then_with(|| x.kind.cmp(&y.kind))
        .then_with(|| n(&x.pre, &y.pre))
}

fn gover_diff(x: &Gover, y: &Gover) -> Option<Level> {
    if gover_cmp(x, y) == Ordering::Equal {
        return None;
    }
    Some(if x.major != y.major {
        Level::Major
    } else if x.minor != y.minor {
        Level::Minor
    } else if x.patch != y.patch && !x.patch.is_empty() && !y.patch.is_empty() {
        Level::Patch
    } else {
        Level::Prerelease
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_semver_diff_cases() {
        // From node-semver's test/functions/diff.js.
        let cases: &[(&str, &str, Option<Level>)] = &[
            ("1.2.3", "0.2.3", Some(Level::Major)),
            ("1.4.5", "0.2.3", Some(Level::Major)),
            ("1.2.3", "2.0.0-pre", Some(Level::Premajor)),
            ("1.2.3", "1.3.3", Some(Level::Minor)),
            ("1.0.1", "1.1.0-pre", Some(Level::Preminor)),
            ("1.2.3", "1.2.4", Some(Level::Patch)),
            ("1.2.3", "1.2.4-pre", Some(Level::Prepatch)),
            ("0.0.1", "0.0.1-pre", Some(Level::Patch)),
            ("0.0.1", "0.0.1-pre-2", Some(Level::Patch)),
            ("1.1.0", "1.1.0-pre", Some(Level::Minor)),
            ("1.1.0-pre-1", "1.1.0-pre-2", Some(Level::Prerelease)),
            ("1.0.0", "1.0.0", None),
            ("1.0.0-1", "1.0.0-1", None),
            ("0.0.2-1", "0.0.2", Some(Level::Patch)),
            ("0.0.2-1", "0.0.3", Some(Level::Patch)),
            ("0.0.2-1", "0.1.0", Some(Level::Minor)),
            ("0.0.2-1", "1.0.0", Some(Level::Major)),
            ("0.1.0-1", "0.1.0", Some(Level::Minor)),
            ("1.0.0-1", "1.0.0", Some(Level::Major)),
            ("1.0.0-1", "1.1.1", Some(Level::Major)),
            ("1.0.0-1", "2.1.1", Some(Level::Major)),
            ("1.0.1-1", "1.0.1", Some(Level::Patch)),
            ("0.0.0-1", "0.0.0", Some(Level::Major)),
            ("1.0.0-1", "2.0.0", Some(Level::Major)),
            ("1.0.0-1", "2.0.0-1", Some(Level::Premajor)),
            ("1.0.0-1", "1.1.0-1", Some(Level::Preminor)),
            ("1.0.0-1", "1.0.1-1", Some(Level::Prepatch)),
            ("1.7.2-1", "1.8.1", Some(Level::Minor)),
            ("1.1.1-pre", "2.1.1-pre", Some(Level::Premajor)),
            ("1.1.1-pre", "2.1.1", Some(Level::Major)),
            ("1.2.3-1", "1.2.3", Some(Level::Patch)),
            ("1.4.0-1", "2.3.5", Some(Level::Major)),
            ("1.6.1-5", "1.7.2", Some(Level::Minor)),
            ("2.0.0-1", "2.1.1", Some(Level::Major)),
        ];
        for (a, b, want) in cases {
            assert_eq!(diff(a, b), *want, "diff({a}, {b})");
        }
    }
}
