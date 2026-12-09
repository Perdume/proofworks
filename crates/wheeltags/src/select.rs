//! Which wheel pip installs from a set of files of one project
//! (`pip install --only-binary=:all:` with no version constraint).
//!
//! pip 26.3 (`PackageFinder` / `CandidateEvaluator`):
//! 1. drops wheels none of whose tags the environment accepts;
//! 2. drops pre-releases (`a`, `b`, `rc`, `.dev`) when a final release is
//!    left, unless pre-releases are allowed (`--pre`);
//! 3. takes the maximum of (version, -tag priority, build tag): the highest
//!    version wins, then the best tag, then the highest build tag, and on a
//!    complete tie the first file listed.

use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::check::Checker;
use crate::filename::WheelName;

/// The outcome for one project.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Selection {
    /// Index (into the input) of the wheel pip installs, if any.
    pub chosen: Option<usize>,
    /// Indexes of installable wheels dropped because they are pre-releases
    /// and a final release is available.
    pub prerelease_skipped: Vec<usize>,
    /// Indexes of installable wheels, best first (pip's order).
    pub ranked: Vec<usize>,
}

/// Choose among `wheels` (all of one project) the way pip does.
pub fn select(wheels: &[WheelName], checker: &Checker, allow_prereleases: bool) -> Selection {
    let installable: Vec<(usize, usize)> = wheels
        .iter()
        .enumerate()
        .filter_map(|(i, w)| checker.best(&w.tags).map(|(p, _)| (i, p)))
        .collect();
    let any_final = installable
        .iter()
        .any(|&(i, _)| !wheels[i].version.is_prerelease());
    let mut prerelease_skipped = Vec::new();
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    for &(i, p) in &installable {
        if !allow_prereleases && any_final && wheels[i].version.is_prerelease() {
            prerelease_skipped.push(i);
        } else {
            candidates.push((i, p));
        }
    }
    let key = |a: &(usize, usize), b: &(usize, usize)| -> Ordering {
        let (wa, wb) = (&wheels[a.0], &wheels[b.0]);
        wa.version
            .cmp(&wb.version)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| wa.build.cmp(&wb.build))
    };
    // Python's max() keeps the first of equal maxima; a stable sort by
    // descending key does the same for the whole ranking.
    let mut ranked = candidates.clone();
    ranked.sort_by(|a, b| key(b, a));
    Selection {
        chosen: ranked.first().map(|&(i, _)| i),
        prerelease_skipped,
        ranked: ranked.into_iter().map(|(i, _)| i).collect(),
    }
}
