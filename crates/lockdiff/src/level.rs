//! How big a version change is, exactly as node-semver says.

use alloc::format;
use core::cmp::Ordering;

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
