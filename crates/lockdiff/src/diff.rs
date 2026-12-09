//! Package-level comparison of two lockfiles.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::ToString;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::level::{self, Level};
use crate::{Change, ChangeKind, Counts, DepKind, Lockfile, Package, Report, Versioning};

/// Per-name view of one lockfile.
pub(crate) struct Names<'a> {
    /// name -> distinct versions (sorted by precedence, then text)
    pub versions: BTreeMap<&'a str, Vec<&'a str>>,
    /// name -> every instance
    pub instances: BTreeMap<&'a str, Vec<&'a Package>>,
    /// name -> the most direct declaration kind
    pub direct: BTreeMap<&'a str, DepKind>,
}

pub(crate) fn names(lock: &Lockfile) -> Names<'_> {
    let scheme = lock.format.versioning();
    let mut instances: BTreeMap<&str, Vec<&Package>> = BTreeMap::new();
    for p in &lock.packages {
        if p.link.is_some() || p.metadata_only {
            continue; // a link's target is counted where it lives
        }
        instances.entry(p.name.as_str()).or_default().push(p);
    }
    let mut versions = BTreeMap::new();
    for (name, ps) in &instances {
        let mut vs: Vec<&str> = ps.iter().map(|p| p.version.as_str()).collect();
        vs.sort_by(|a, b| version_order(scheme, a, b));
        vs.dedup();
        // npm v1 does not record the version of directory and link
        // dependencies: an empty version only says the name is there
        if vs.len() > 1 {
            vs.retain(|v| !v.is_empty());
        }
        versions.insert(*name, vs);
    }
    let by_id: BTreeMap<&str, &Package> =
        lock.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut direct: BTreeMap<&str, DepKind> = BTreeMap::new();
    for d in &lock.declared {
        let Some(id) = &d.resolved_id else { continue };
        let Some(p) = by_id.get(id.as_str()) else {
            continue;
        };
        let target = match &p.link {
            Some(t) => match by_id.get(t.as_str()) {
                Some(tp) => *tp,
                None => continue,
            },
            None => *p,
        };
        let e = direct.entry(target.name.as_str()).or_insert(d.kind);
        if d.kind < *e {
            *e = d.kind;
        }
    }
    Names {
        versions,
        instances,
        direct,
    }
}

/// Whether a package counts as installed (not a link, not metadata only).
fn counted(p: &Package) -> bool {
    p.link.is_none() && !p.metadata_only
}

/// Order versions by precedence; strings that are not versions after, by text.
fn version_order(scheme: Versioning, a: &str, b: &str) -> Ordering {
    match level::compare_in(scheme, a, b) {
        Some(Ordering::Equal) | None => {
            let sa = level::is_version(scheme, a);
            let sb = level::is_version(scheme, b);
            sb.cmp(&sa).then_with(|| a.cmp(b))
        }
        Some(o) => o,
    }
}

/// Pair removed versions with added ones: first within the same caret group,
/// then the leftovers in ascending order.
fn pair<'a>(
    scheme: Versioning,
    removed: &[&'a str],
    added: &[&'a str],
) -> (Vec<(&'a str, &'a str)>, Vec<&'a str>, Vec<&'a str>) {
    let caret_group = |v: &str| level::caret_group(scheme, v);
    let mut used_r = alloc::vec![false; removed.len()];
    let mut used_a = alloc::vec![false; added.len()];
    let mut pairs = Vec::new();
    for (j, a) in added.iter().enumerate() {
        let ga = caret_group(a);
        if ga.is_none() {
            continue;
        }
        // the highest removed version of the same group
        let mut best: Option<usize> = None;
        for (i, r) in removed.iter().enumerate() {
            if !used_r[i] && caret_group(r) == ga {
                best = Some(i);
            }
        }
        if let Some(i) = best {
            used_r[i] = true;
            used_a[j] = true;
            pairs.push((removed[i], *a));
        }
    }
    let rest_r: Vec<&str> = removed
        .iter()
        .zip(&used_r)
        .filter(|(_, u)| !**u)
        .map(|(r, _)| *r)
        .collect();
    let rest_a: Vec<&str> = added
        .iter()
        .zip(&used_a)
        .filter(|(_, u)| !**u)
        .map(|(a, _)| *a)
        .collect();
    let n = rest_r.len().min(rest_a.len());
    for k in 0..n {
        pairs.push((rest_r[k], rest_a[k]));
    }
    (pairs, rest_r[n..].to_vec(), rest_a[n..].to_vec())
}

/// Compare two lockfiles.
pub fn diff(before: &Lockfile, after: &Lockfile) -> Report {
    let scheme = after.format.versioning();
    let b = names(before);
    let a = names(after);
    let mut changes = Vec::new();
    let empty: Vec<&str> = Vec::new();
    let all: BTreeSet<&str> = b
        .versions
        .keys()
        .chain(a.versions.keys())
        .copied()
        .collect();
    for name in all {
        let vb = b.versions.get(name).unwrap_or(&empty);
        let va = a.versions.get(name).unwrap_or(&empty);
        let removed: Vec<&str> = vb.iter().filter(|v| !va.contains(v)).copied().collect();
        let added: Vec<&str> = va.iter().filter(|v| !vb.contains(v)).copied().collect();
        if removed.is_empty() && added.is_empty() {
            continue;
        }
        let unknown = |vs: &Vec<&str>| vs.len() == 1 && vs[0].is_empty();
        if !vb.is_empty() && !va.is_empty() && (unknown(vb) || unknown(va)) {
            continue; // the version is unknown on one side: nothing to compare
        }
        let direct = a.direct.get(name).or_else(|| b.direct.get(name)).copied();
        let dev_side = if va.is_empty() { &b } else { &a };
        let dev = dev_side
            .instances
            .get(name)
            .map(|ps| ps.iter().all(|p| p.dev))
            .unwrap_or(false);
        let mk = |kind: ChangeKind, from: Option<&str>, to: Option<&str>| {
            let (lvl, breaking) = match (from, to) {
                (Some(f), Some(t)) => (
                    level::diff_in(scheme, f, t),
                    kind == ChangeKind::Upgraded && level::leaves_caret_in(scheme, f, t),
                ),
                _ => (None, false),
            };
            Change {
                name: name.to_string(),
                kind,
                from: from.map(ToString::to_string),
                to: to.map(ToString::to_string),
                level: lvl,
                breaking,
                direct,
                dev,
                versions_before: vb.len(),
                versions_after: va.len(),
            }
        };
        if vb.is_empty() {
            for v in &added {
                changes.push(mk(ChangeKind::Added, None, Some(v)));
            }
            continue;
        }
        if va.is_empty() {
            for v in &removed {
                changes.push(mk(ChangeKind::Removed, Some(v), None));
            }
            continue;
        }
        let (pairs, only_r, only_a) = pair(scheme, &removed, &added);
        for (f, t) in pairs {
            let kind = match level::compare_in(scheme, f, t) {
                Some(Ordering::Less) => ChangeKind::Upgraded,
                Some(Ordering::Greater) => ChangeKind::Downgraded,
                _ => ChangeKind::Changed,
            };
            changes.push(mk(kind, Some(f), Some(t)));
        }
        for v in only_r {
            changes.push(mk(ChangeKind::RemovedVersion, Some(v), None));
        }
        for v in only_a {
            changes.push(mk(ChangeKind::AddedVersion, None, Some(v)));
        }
    }
    changes.sort_by(|x, y| {
        rank(x)
            .cmp(&rank(y))
            .then_with(|| x.name.cmp(&y.name))
            .then_with(|| x.from.cmp(&y.from))
    });

    let mut counts = Counts {
        packages_before: before.packages.iter().filter(|p| counted(p)).count(),
        packages_after: after.packages.iter().filter(|p| counted(p)).count(),
        names_before: b.versions.len(),
        names_after: a.versions.len(),
        duplicated_before: b.versions.values().filter(|v| v.len() > 1).count(),
        duplicated_after: a.versions.values().filter(|v| v.len() > 1).count(),
        ..Counts::default()
    };
    for c in &changes {
        match c.kind {
            ChangeKind::Added => counts.added += 1,
            ChangeKind::Removed => counts.removed += 1,
            ChangeKind::Downgraded => counts.downgraded += 1,
            ChangeKind::Changed => counts.changed += 1,
            ChangeKind::Upgraded => {
                match c.level {
                    Some(Level::Major | Level::Premajor) => counts.major += 1,
                    Some(Level::Minor | Level::Preminor) => counts.minor += 1,
                    Some(Level::Patch | Level::Prepatch) => counts.patch += 1,
                    Some(Level::Prerelease) | None => counts.prerelease += 1,
                }
                if c.breaking {
                    counts.breaking += 1;
                }
            }
            ChangeKind::AddedVersion | ChangeKind::RemovedVersion => {}
        }
    }
    // names counted once for added/removed
    counts.added = changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Added)
        .map(|c| &c.name)
        .collect::<BTreeSet<_>>()
        .len();
    counts.removed = changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Removed)
        .map(|c| &c.name)
        .collect::<BTreeSet<_>>()
        .len();

    let mut notes = Vec::new();
    if before.format != after.format || before.schema != after.schema {
        notes.push(alloc::format!(
            "the format changed from {} to {}",
            before.format.label(before.schema),
            after.format.label(after.schema)
        ));
    }
    for (side, lock) in [("before", before), ("after", after)] {
        for n in &lock.notes {
            notes.push(alloc::format!("{side}: {n}"));
        }
    }
    let signals = crate::signals::signals(before, after, &b, &a, &mut notes);
    Report {
        before: (before.format, before.schema),
        after: (after.format, after.schema),
        counts,
        signals,
        changes,
        notes,
        records_direct: before.records_direct || after.records_direct,
    }
}

/// Sort key: direct first, then downgrades, caret-breaking upgrades, added,
/// removed, minor, patch, prerelease, other version churn.
fn rank(c: &Change) -> (u8, u8) {
    let d = match c.direct {
        Some(_) => 0,
        None => 1,
    };
    let k = match c.kind {
        ChangeKind::Downgraded => 0,
        ChangeKind::Upgraded
            if c.breaking || matches!(c.level, Some(Level::Major | Level::Premajor)) =>
        {
            1
        }
        ChangeKind::Changed => 2,
        ChangeKind::Added => 3,
        ChangeKind::Removed => 4,
        ChangeKind::Upgraded => match c.level {
            Some(Level::Minor | Level::Preminor) => 5,
            Some(Level::Patch | Level::Prepatch) => 6,
            _ => 7,
        },
        ChangeKind::AddedVersion => 8,
        ChangeKind::RemovedVersion => 9,
    };
    (d, k)
}
