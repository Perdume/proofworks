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

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use core::ops::Bound;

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
///
/// The result is the left fold's. Once the accumulator is long it is kept as
/// a map by upper bound, and each specifier's step ([`intersect_into`])
/// touches only the intervals it changes. This crate's earlier version built
/// a whole new list for every specifier, which cost the square of their
/// number (every `!=V` adds an interval; 2,000 of them, `!=0,!=1,...` in
/// 16 KB, took four seconds).
pub(crate) fn intersect_all<I: IntoIterator<Item = Vec<Interval>>>(per_spec: I) -> Vec<Interval> {
    // Past this many intervals the map, below the other the list (cheaper
    // when short).
    const TO_MAP: usize = 64;
    const TO_LIST: usize = 16;
    let mut per_spec = per_spec.into_iter();
    let Some(mut list) = per_spec.next() else {
        return full();
    };
    let mut map: Option<BTreeMap<ByUpper, Lower>> = None;
    for r in per_spec {
        match &mut map {
            None => {
                let x = intersect(&list, &r);
                if x.is_empty() {
                    return x;
                }
                list = x;
                // Only an output of `intersect` goes into the map: every
                // interval not empty, in order of both bounds, no two uppers
                // equal (see `intersect_into`).
                if list.len() > TO_MAP {
                    map = Some(
                        core::mem::take(&mut list)
                            .into_iter()
                            .map(|i| (ByUpper(i.upper), i.lower))
                            .collect(),
                    );
                }
            }
            Some(m) => {
                intersect_into(m, &r);
                if m.is_empty() {
                    return Vec::new();
                }
                if m.len() < TO_LIST {
                    list = core::mem::take(m)
                        .into_iter()
                        .map(|(upper, lower)| iv(lower, upper.0))
                        .collect();
                    map = None;
                }
            }
        }
    }
    match map {
        Some(m) => m
            .into_iter()
            .map(|(upper, lower)| iv(lower, upper.0))
            .collect(),
        None => list,
    }
}

/// An upper bound as a map key, ordered as `UpperBound.__lt__` orders bounds.
#[derive(Clone, Debug)]
struct ByUpper(Upper);

impl Ord for ByUpper {
    fn cmp(&self, other: &Self) -> Ordering {
        if upper_lt(&self.0, &other.0) {
            Ordering::Less
        } else if upper_lt(&other.0, &self.0) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

impl PartialOrd for ByUpper {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for ByUpper {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for ByUpper {}

/// `acc = intersect(acc, right)` for an accumulator that came out of
/// [`intersect`], with `right` one specifier's ranges.
///
/// The merge visits `acc` in order, each interval with `right[j]` until one
/// reaches `right[j]`'s upper bound; then `j` moves on. An interval that lies
/// inside `right[j]` (its lower bound not below `right[j]`'s, its upper bound
/// below) comes out of the merge unchanged: `max`/`min` keep its own bounds,
/// and it is not empty, because `intersect` pushed it after the same check.
/// Here such a run is stepped over in one search, and only the intervals the
/// merge changes, splits or drops are taken out and replaced.
///
/// That needs `acc` in order of both bounds with no two uppers equal, which
/// the merge keeps when `right` comes from [`for_spec`]: its outputs' bounds
/// never go down, and an upper can repeat only when `acc[i]` and `right[j]`
/// end at the same bound, where the next pair `(acc[i], right[j + 1])` is
/// empty because `right[j + 1]` starts at or after that bound and `right[j]`'s
/// upper bound is exclusive (`!=V`, `!=V.*`). `tests` compare this with
/// the plain fold.
fn intersect_into(acc: &mut BTreeMap<ByUpper, Lower>, right: &[Interval]) {
    // Intervals the merge computes rather than copies, and what it makes of
    // them, in order.
    let mut replaced: Vec<ByUpper> = Vec::new();
    let mut made: Vec<Interval> = Vec::new();
    // The merge's `i`: the first interval at or after this key.
    let mut from: Bound<ByUpper> = Bound::Unbounded;
    let mut ran_out = false;
    let mut j = 0;
    'merge: while j < right.len() {
        let r = &right[j];
        let mut rest = acc.range((from.clone(), Bound::Unbounded));
        loop {
            let Some(entry) = rest.next() else {
                ran_out = true;
                break 'merge;
            };
            // The interval the last `right[j]` stopped at is taken out
            // already, so it is computed again for this one too.
            let (key, lower) = if lower_lt(entry.1, &r.lower) || replaced.last() == Some(entry.0) {
                entry
            } else {
                // From here on every interval starts inside `r` (lower bounds
                // only grow), so up to the first that reaches `r`'s upper
                // bound they are copied as they are.
                match acc.range(ByUpper(r.upper.clone())..).next() {
                    Some(e) => e,
                    None => {
                        ran_out = true;
                        break 'merge;
                    }
                }
            };
            let lo = max_lower(lower, &r.lower);
            let hi = min_upper(&key.0, &r.upper);
            if !range_is_empty(lo, hi) {
                made.push(iv(lo.clone(), hi.clone()));
            }
            if replaced.last() != Some(key) {
                replaced.push(key.clone());
            }
            if upper_lt(&key.0, &r.upper) {
                continue;
            }
            from = Bound::Included(key.clone());
            j += 1;
            continue 'merge;
        }
    }
    if !ran_out {
        // `right` ended: the merge visited nothing after the interval it
        // stopped at (that one is in `replaced`).
        match &from {
            Bound::Included(k) => {
                while acc.last_key_value().is_some_and(|(last, _)| last > k) {
                    acc.pop_last();
                }
            }
            _ => acc.clear(),
        }
    }
    for k in &replaced {
        acc.remove(k);
    }
    for i in made {
        let clash = acc.insert(ByUpper(i.upper), i.lower);
        debug_assert!(clash.is_none(), "two intervals end at the same bound");
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pep440::Specifier;
    use alloc::format;

    /// The plain left fold (this crate's earlier version): a whole new list
    /// for every specifier. `longest` is the longest list on the way.
    fn list_fold(per_spec: Vec<Vec<Interval>>, longest: &mut usize) -> Vec<Interval> {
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
            *longest = (*longest).max(acc.as_ref().map_or(0, Vec::len));
        }
        acc.unwrap_or_else(full)
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn n(&mut self, m: usize) -> usize {
            (self.next() % m as u64) as usize
        }
    }

    /// A version from a small space, so that sets have many distinct bounds
    /// and also equal bounds spelled differently (`1.0`, `1.0.0`, `1.00`).
    fn version(rng: &mut Rng, local: bool) -> String {
        let mut s = String::new();
        if rng.n(30) == 0 {
            s.push_str("1!");
        }
        for i in 0..1 + rng.n(3) {
            if i > 0 {
                s.push('.');
            }
            s.push_str(["0", "1", "2", "3", "4", "00", "10"][rng.n(7)]);
        }
        if rng.n(4) == 0 {
            s.push_str(["a", "b", "rc"][rng.n(3)]);
            s.push_str(["0", "1", "2"][rng.n(3)]);
        }
        if rng.n(5) == 0 {
            s.push_str(&format!(".post{}", rng.n(3)));
        }
        if rng.n(5) == 0 {
            s.push_str(&format!(".dev{}", rng.n(3)));
        }
        if local && rng.n(6) == 0 {
            s.push_str(["+l", "+1", "+a.2"][rng.n(3)]);
        }
        s
    }

    #[test]
    fn map_fold_is_the_list_fold() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let (mut sets, mut long) = (0, 0);
        for _ in 0..80 {
            // A run of `!=` (each adds an interval, so the map takes over),
            // then specifiers that cut the list from below, from above or
            // both among more `!=`, then `!=` again.
            let (grow, mixed, more) = (rng.n(250), rng.n(40), rng.n(40));
            let mut per_spec = Vec::new();
            let mut texts: Vec<String> = Vec::new();
            for k in 0..grow + mixed + more {
                let op = if k < grow || k >= grow + mixed || rng.n(3) == 0 {
                    "!="
                } else {
                    [">=", "<=", "<", ">", "~=", ">=", "<", "<=", "==", "==="][rng.n(10)]
                };
                let wildcard = matches!(op, "==" | "!=") && rng.n(40) == 0;
                let text = if wildcard {
                    format!("{op}{}.*", ["0", "1", "2", "1.0", "1.1", "2.3"][rng.n(6)])
                } else {
                    format!("{op}{}", version(&mut rng, matches!(op, "==" | "!=")))
                };
                if let Ok(s) = Specifier::parse(&text) {
                    per_spec.push(s.ranges());
                    texts.push(text);
                }
            }
            let mut longest = 0;
            let want = list_fold(per_spec.clone(), &mut longest);
            long += usize::from(longest > 64);
            if intersect_all(per_spec.clone()) != want {
                // The shortest prefix that differs, for the message.
                let n = (1..=per_spec.len())
                    .find(|&n| {
                        intersect_all(per_spec[..n].to_vec())
                            != list_fold(per_spec[..n].to_vec(), &mut 0)
                    })
                    .unwrap();
                panic!(
                    "map and list differ after {}\nmap:  {}\nlist: {}",
                    texts[..n].join(","),
                    format(&intersect_all(per_spec[..n].to_vec())),
                    format(&list_fold(per_spec[..n].to_vec(), &mut 0))
                );
            }
            sets += 1;
        }
        assert!(
            long > sets / 2,
            "only {long} of {sets} sets reached the map"
        );
    }
}
