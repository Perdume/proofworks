//! The version ranges a PEP 440 specifier set accepts, as `packaging` 26.3
//! computes them (`packaging/_ranges.py`).
//!
//! Every specifier is a sorted list of disjoint intervals over the PEP 440
//! order, and a set is their intersection. Most bounds are versions, but three
//! specifier rules need a point *between* versions, which `packaging` calls a
//! boundary:
//!
//! - `AFTER_LOCALS(V)` sits above `V` and every `V+local`, below `V.post0`.
//!   It is the upper bound of `<=V` and `==V` and the lower side of `!=V`
//!   (when the specifier has no local label), so `==1.0` matches
//!   `1.0+cu121` and `!=1.0` excludes it.
//! - `AFTER_POSTS(V)` sits above `V`, `V+local` and every `V.postN`. It is the
//!   lower bound of `>V`, so `>1.0` does not match `1.0.post1`.
//!
//! [`Interval`]'s `Display` is `packaging`'s own notation
//! (`[1.0, 2.0.dev0)`, `(1.0[AFTER_POSTS], +inf)`), which
//! `tests/specifiers.rs` compares with `packaging` for every corpus set.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use super::num;
use super::specifier::Operator;
use super::{Key, LocalKey, Pep440, cmp_key, compare, trimmed};

/// A point on the PEP 440 version line: a version, or a boundary just above
/// a family of versions.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Point {
    /// A version.
    Version(Pep440),
    /// Just above `V` and every `V+local`, below `V.post0`.
    AfterLocals(Pep440),
    /// Just above `V`, every `V+local` and every `V.postN`.
    AfterPosts(Pep440),
}

impl Point {
    fn key(&self) -> Key<'_> {
        match self {
            Point::Version(v) => v.key(),
            Point::AfterLocals(v) => Key {
                local: LocalKey::Inf,
                ..v.key()
            },
            Point::AfterPosts(v) => Key {
                post_rank: 1,
                post_n: None,
                dev_rank: 1,
                dev_n: "0",
                local: LocalKey::Inf,
                ..v.key()
            },
        }
    }

    /// The version the point is at or above.
    pub fn version(&self) -> &Pep440 {
        match self {
            Point::Version(v) | Point::AfterLocals(v) | Point::AfterPosts(v) => v,
        }
    }
}

fn cmp_point(a: &Point, b: &Point) -> Ordering {
    cmp_key(&a.key(), &b.key())
}

/// `packaging`'s `_bound_version_str`: `1.0`, `1.0[AFTER_LOCALS]`.
impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Point::Version(v) => write!(f, "{v}"),
            Point::AfterLocals(v) => write!(f, "{v}[AFTER_LOCALS]"),
            Point::AfterPosts(v) => write!(f, "{v}[AFTER_POSTS]"),
        }
    }
}

/// A lower bound; `at: None` is unbounded (-inf).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lower {
    /// Where the bound is (`None`: -inf).
    pub at: Option<Point>,
    /// `[` (true) or `(` (false).
    pub inclusive: bool,
}

/// An upper bound; `at: None` is unbounded (+inf).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Upper {
    /// Where the bound is (`None`: +inf).
    pub at: Option<Point>,
    /// `]` (true) or `)` (false).
    pub inclusive: bool,
}

/// One contiguous range of versions.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Interval {
    /// Lower bound.
    pub lower: Lower,
    /// Upper bound.
    pub upper: Upper,
}

const NEG_INF: Lower = Lower {
    at: None,
    inclusive: false,
};
const POS_INF: Upper = Upper {
    at: None,
    inclusive: false,
};

fn full() -> Vec<Interval> {
    vec![Interval {
        lower: NEG_INF,
        upper: POS_INF,
    }]
}

fn lo(p: Point, inclusive: bool) -> Lower {
    Lower {
        at: Some(p),
        inclusive,
    }
}
fn up(p: Point, inclusive: bool) -> Upper {
    Upper {
        at: Some(p),
        inclusive,
    }
}
fn iv(lower: Lower, upper: Upper) -> Interval {
    Interval { lower, upper }
}

impl Lower {
    /// Does `v` lie at or above this bound (`packaging`'s `_above`)?
    pub fn admits(&self, v: &Pep440) -> bool {
        match &self.at {
            None => true,
            Some(Point::Version(b)) => {
                let c = compare(b, v);
                c == Ordering::Less || (self.inclusive && c == Ordering::Equal)
            }
            // A boundary sits between versions: inclusive or not, a version
            // is above it exactly when its key is.
            Some(p) => cmp_key(&v.key(), &p.key()) == Ordering::Greater,
        }
    }
}

impl Upper {
    /// Does `v` lie at or below this bound (`packaging`'s `_below`)?
    pub fn admits(&self, v: &Pep440) -> bool {
        match &self.at {
            None => true,
            Some(Point::Version(b)) => {
                let c = compare(v, b);
                c == Ordering::Less || (self.inclusive && c == Ordering::Equal)
            }
            Some(p @ Point::AfterLocals(_)) => cmp_key(&v.key(), &p.key()) == Ordering::Less,
            // Not produced by a specifier; packaging falls back to `V >= v`.
            Some(Point::AfterPosts(b)) => compare(b, v) != Ordering::Less,
        }
    }
}

fn point_eq(a: &Option<Point>, b: &Option<Point>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => cmp_point(x, y) == Ordering::Equal,
        _ => false,
    }
}

/// `LowerBound.__lt__`.
fn lower_lt(a: &Lower, b: &Lower) -> bool {
    match (&a.at, &b.at) {
        (None, None) => false,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(x), Some(y)) => match cmp_point(x, y) {
            Ordering::Less => true,
            Ordering::Greater => false,
            Ordering::Equal => a.inclusive && !b.inclusive,
        },
    }
}

fn lower_eq(a: &Lower, b: &Lower) -> bool {
    point_eq(&a.at, &b.at) && a.inclusive == b.inclusive
}

/// `UpperBound.__lt__`.
fn upper_lt(a: &Upper, b: &Upper) -> bool {
    match (&a.at, &b.at) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(x), Some(y)) => match cmp_point(x, y) {
            Ordering::Less => true,
            Ordering::Greater => false,
            Ordering::Equal => !a.inclusive && b.inclusive,
        },
    }
}

/// Python's `max(a, b)` under `functools.total_ordering`: `b` only when
/// `b > a`, so of two equal bounds the left one (and its spelling) is kept.
fn max_lower<'a>(a: &'a Lower, b: &'a Lower) -> &'a Lower {
    if !lower_lt(b, a) && !lower_eq(b, a) {
        b
    } else {
        a
    }
}

/// Python's `min(a, b)`: `b` only when `b < a`.
fn min_upper<'a>(a: &'a Upper, b: &'a Upper) -> &'a Upper {
    if upper_lt(b, a) { b } else { a }
}

fn v(epoch: &str, release: Vec<String>) -> Pep440 {
    Pep440 {
        epoch: epoch.into(),
        release,
        pre: None,
        post: None,
        dev: None,
        local: None,
    }
}

/// `0.dev0`, the smallest PEP 440 version.
fn min_version() -> Pep440 {
    Pep440 {
        dev: Some("0".into()),
        ..v("0", vec!["0".into()])
    }
}

/// `1.2` → `1.3.dev0`.
fn next_prefix_dev0(base: &Pep440) -> Pep440 {
    let mut release = base.release.clone();
    if let Some(last) = release.last_mut() {
        *last = num::inc(last);
    }
    Pep440 {
        dev: Some("0".into()),
        ..v(&base.epoch, release)
    }
}

/// `1.2` → `1.2.dev0` (epoch and release only).
fn base_dev0(base: &Pep440) -> Pep440 {
    Pep440 {
        dev: Some("0".into()),
        ..v(&base.epoch, base.release.clone())
    }
}

/// `least_version_above`: the smallest real version above a boundary.
fn least_version_above(p: &Point) -> Option<Pep440> {
    match p {
        Point::Version(_) => None,
        Point::AfterLocals(b) => Some(match &b.dev {
            Some(d) => Pep440 {
                dev: Some(num::inc(d)),
                local: None,
                ..b.clone()
            },
            None => Pep440 {
                post: Some(b.post.as_deref().map_or_else(|| "0".into(), num::inc)),
                dev: Some("0".into()),
                local: None,
                ..b.clone()
            },
        }),
        Point::AfterPosts(b) => b.pre.as_ref().map(|(label, n)| Pep440 {
            pre: Some((*label, num::inc(n))),
            post: None,
            dev: Some("0".into()),
            local: None,
            ..b.clone()
        }),
    }
}

/// `range_is_empty`.
fn range_is_empty(lower: &Lower, upper: &Upper) -> bool {
    let Some(u) = &upper.at else {
        return false;
    };
    let Some(l) = &lower.at else {
        return !upper.inclusive
            && matches!(u, Point::Version(uv) if compare(uv, &min_version()) != Ordering::Greater);
    };
    if !matches!(l, Point::Version(_)) {
        if let Some(succ) = least_version_above(l) {
            let succ = Point::Version(succ);
            return match cmp_point(u, &succ) {
                Ordering::Equal => !upper.inclusive,
                o => o == Ordering::Less,
            };
        }
    }
    match cmp_point(l, u) {
        Ordering::Equal => !(lower.inclusive && upper.inclusive),
        o => o == Ordering::Greater,
    }
}

/// `intersect_ranges`: two-pointer merge of two sorted interval lists.
fn intersect(left: &[Interval], right: &[Interval]) -> Vec<Interval> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        let (l, r) = (&left[i], &right[j]);
        let lower = max_lower(&l.lower, &r.lower);
        let upper = min_upper(&l.upper, &r.upper);
        if !range_is_empty(lower, upper) {
            out.push(iv(lower.clone(), upper.clone()));
        }
        if upper_lt(&l.upper, &r.upper) {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Ranges for `==V.*` / `!=V.*`: `==1.2.*` is `[1.2.dev0, 1.3.dev0)`.
fn wildcard(op: Operator, base: &Pep440) -> Vec<Interval> {
    let lower = base_dev0(base);
    let upper = next_prefix_dev0(base);
    if op == Operator::Equal {
        vec![iv(
            lo(Point::Version(lower), true),
            up(Point::Version(upper), false),
        )]
    } else {
        vec![
            iv(NEG_INF, up(Point::Version(lower), false)),
            iv(lo(Point::Version(upper), true), POS_INF),
        ]
    }
}

/// `standard_ranges`.
fn standard(op: Operator, ver: &Pep440, has_local: bool) -> Vec<Interval> {
    let at = |p: &Pep440| Point::Version(p.clone());
    match op {
        Operator::GreaterEqual => vec![iv(lo(at(ver), true), POS_INF)],
        Operator::LessEqual => vec![iv(NEG_INF, up(Point::AfterLocals(ver.clone()), true))],
        Operator::Greater => {
            if let Some(d) = &ver.dev {
                // >V.devN: the next version is V.dev(N+1).
                let next = Pep440 {
                    dev: Some(num::inc(d)),
                    local: None,
                    ..ver.clone()
                };
                vec![iv(lo(Point::Version(next), true), POS_INF)]
            } else if let Some(p) = &ver.post {
                // >V.postN: the next version is V.post(N+1).dev0.
                let next = Pep440 {
                    post: Some(num::inc(p)),
                    dev: Some("0".into()),
                    local: None,
                    ..ver.clone()
                };
                vec![iv(lo(Point::Version(next), true), POS_INF)]
            } else {
                // >V excludes V, V+local and every V.postN.
                vec![iv(lo(Point::AfterPosts(ver.clone()), false), POS_INF)]
            }
        }
        Operator::Less => {
            // <V excludes V's own pre-releases unless V is one.
            let bound = if ver.is_prerelease() {
                ver.clone()
            } else {
                Pep440 {
                    dev: Some("0".into()),
                    local: None,
                    ..ver.clone()
                }
            };
            if compare(&bound, &min_version()) != Ordering::Greater {
                Vec::new()
            } else {
                vec![iv(NEG_INF, up(Point::Version(bound), false))]
            }
        }
        Operator::Equal | Operator::NotEqual => {
            // Without a local label, V's local versions match V.
            let upper = if has_local {
                at(ver)
            } else {
                Point::AfterLocals(ver.clone())
            };
            if op == Operator::Equal {
                vec![iv(lo(at(ver), true), up(upper, true))]
            } else {
                vec![
                    iv(NEG_INF, up(at(ver), false)),
                    iv(lo(upper, false), POS_INF),
                ]
            }
        }
        Operator::Compatible => {
            // ~=1.4.5 is >=1.4.5, ==1.4.*; the upper bound drops the last
            // release component and bumps the one before it.
            let prefix = &ver.release[..ver.release.len() - 1];
            let upper = next_prefix_dev0(&v(&ver.epoch, prefix.to_vec()));
            vec![iv(lo(at(ver), true), up(Point::Version(upper), false))]
        }
        Operator::Arbitrary => full(),
    }
}

/// The ranges of one specifier: `op` with its version text (which decides
/// wildcard and local handling) and the parsed version (without `.*`).
pub(crate) fn for_spec(op: Operator, text: &str, ver: Option<&Pep440>) -> Vec<Interval> {
    match (op, ver) {
        (Operator::Arbitrary, _) | (_, None) => full(),
        (_, Some(ver)) if text.ends_with(".*") => wildcard(op, ver),
        (_, Some(ver)) => standard(op, ver, text.contains('+')),
    }
}

/// `intersect_specifier_bounds`: fold left, stop once empty.
pub(crate) fn intersect_all<I: IntoIterator<Item = Vec<Interval>>>(per_spec: I) -> Vec<Interval> {
    let mut acc: Option<Vec<Interval>> = None;
    for r in per_spec {
        acc = Some(match acc {
            None => r,
            Some(a) => {
                let x = intersect(&a, &r);
                if x.is_empty() {
                    return x;
                }
                x
            }
        });
    }
    acc.unwrap_or_else(full)
}

/// `matches_bounds_only`: is `v` in one of the sorted, disjoint `ranges`?
pub fn contains(ranges: &[Interval], v: &Pep440) -> bool {
    for r in ranges {
        if !r.lower.admits(v) {
            return false;
        }
        if r.upper.admits(v) {
            return true;
        }
    }
    false
}

/// `_nearest_release_above_prerelease`.
fn nearest_release_above_prerelease(v: &Pep440) -> Pep440 {
    if v.pre.is_some() {
        Pep440 {
            pre: None,
            post: None,
            dev: None,
            local: None,
            ..v.clone()
        }
    } else {
        Pep440 {
            dev: None,
            local: None,
            ..v.clone()
        }
    }
}

/// `_lowest_release_at_or_above`.
fn lowest_release_at_or_above(at: Option<&Point>) -> Pep440 {
    match at {
        None => v("0", vec!["0".into()]),
        Some(Point::Version(x)) if !x.is_prerelease() => x.clone(),
        Some(Point::Version(x)) => nearest_release_above_prerelease(x),
        Some(Point::AfterLocals(x) | Point::AfterPosts(x)) => {
            if x.is_prerelease() {
                nearest_release_above_prerelease(x)
            } else {
                Pep440 {
                    post: Some(x.post.as_deref().map_or_else(|| "0".into(), num::inc)),
                    local: None,
                    ..x.clone()
                }
            }
        }
    }
}

/// `ranges_are_prerelease_only`: every interval holds only pre-releases.
pub(crate) fn prerelease_only(ranges: &[Interval]) -> bool {
    for r in ranges {
        let nearest = Point::Version(lowest_release_at_or_above(r.lower.at.as_ref()));
        let Some(u) = &r.upper.at else {
            return false;
        };
        match cmp_point(&nearest, u) {
            Ordering::Less => return false,
            Ordering::Equal if r.upper.inclusive => return false,
            _ => {}
        }
    }
    true
}

/// Was `v`'s epoch and trimmed release the same as `w`'s?
pub(crate) fn same_release(v: &Pep440, w: &Pep440) -> bool {
    v.epoch == w.epoch && trimmed(&v.release) == trimmed(&w.release)
}

impl fmt::Display for Interval {
    /// `packaging`'s `_format_intervals` for one interval.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.lower.at {
            None => f.write_str("(-inf")?,
            Some(p) => write!(f, "{}{p}", if self.lower.inclusive { '[' } else { '(' })?,
        }
        f.write_str(", ")?;
        match &self.upper.at {
            None => f.write_str("+inf)"),
            Some(p) => write!(f, "{p}{}", if self.upper.inclusive { ']' } else { ')' }),
        }
    }
}

/// `" | "`-joined intervals, `packaging`'s `_format_intervals`; empty for
/// no interval.
pub fn format(ranges: &[Interval]) -> String {
    let mut s = String::new();
    for (i, r) in ranges.iter().enumerate() {
        if i > 0 {
            s.push_str(" | ");
        }
        s.push_str(&alloc::format!("{r}"));
    }
    s
}
