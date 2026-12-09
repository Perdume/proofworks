//! Security signals: facts about a lockfile change that a line diff hides.
//!
//! Every signal compares the new lockfile with the old one and reports only
//! what is new, so re-running on an unchanged file says nothing.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::diff::Names;
use crate::source::{self, Source};
use crate::{Format, HazardKind, Lockfile, Package, Signal, SignalKind, Versioning};

/// At most this many signals of one kind are listed; the rest are counted.
pub const PER_KIND: usize = 20;

fn sig(kind: SignalKind, p: &Package, before: Option<String>, after: Option<String>) -> Signal {
    Signal {
        kind,
        name: p.name.clone(),
        version: p.version.clone(),
        id: p.id.clone(),
        before,
        after,
        more: 0,
    }
}

fn real(p: &Package) -> bool {
    p.link.is_none()
}

pub(crate) fn signals(
    before: &Lockfile,
    after: &Lockfile,
    b: &Names,
    _a: &Names,
    notes: &mut Vec<String>,
) -> Vec<Signal> {
    let mut out: Vec<Signal> = Vec::new();

    // name@version -> first instance before
    let mut b_nv: BTreeMap<(&str, &str), &Package> = BTreeMap::new();
    for p in before.packages.iter().filter(|p| real(p)) {
        b_nv.entry((p.name.as_str(), p.version.as_str()))
            .or_insert(p);
    }

    // --- integrity-changed / integrity-removed / integrity-missing -----------
    // Yarn 2+ never records a checksum for a conditional package: losing one
    // there is a property of the format unless the old lockfile is Yarn 2+ too
    let before_berry = before.format == Format::Yarn && before.schema > 1;
    let sep = after.format.hash_separator();
    let expects_integrity = expects_integrity(after);
    let mut seen_nv: BTreeSet<(&str, &str)> = BTreeSet::new();
    for p in after.packages.iter().filter(|p| real(p)) {
        if !seen_nv.insert((p.name.as_str(), p.version.as_str())) {
            continue;
        }
        match b_nv.get(&(p.name.as_str(), p.version.as_str())) {
            Some(old) => {
                match (&old.integrity, &p.integrity) {
                    (Some(x), Some(y)) if x != y && source::hashes_differ(x, y, sep) => {
                        out.push(sig(
                            SignalKind::IntegrityChanged,
                            p,
                            Some(x.clone()),
                            Some(y.clone()),
                        ));
                    }
                    (Some(x), None)
                        if !p.bundled
                            && !(p.conditional && !before_berry)
                            && matches!(p.source(), Source::Registry | Source::Tarball) =>
                    {
                        out.push(sig(SignalKind::IntegrityRemoved, p, Some(x.clone()), None));
                    }
                    _ => {}
                }
                // per file: the same file name with another hash
                for f in &p.files {
                    let Some(of) = old.files.iter().find(|o| o.name == f.name) else {
                        continue;
                    };
                    match (&of.hash, &f.hash) {
                        (Some(x), Some(y)) if x != y && source::hashes_differ(x, y, ':') => {
                            out.push(sig(
                                SignalKind::IntegrityChanged,
                                p,
                                Some(format!("{} {x}", f.name)),
                                Some(format!("{} {y}", f.name)),
                            ));
                        }
                        (Some(x), None) => {
                            out.push(sig(
                                SignalKind::IntegrityRemoved,
                                p,
                                Some(format!("{} {x}", f.name)),
                                None,
                            ));
                        }
                        _ => {}
                    }
                }
            }
            None => {
                if expects_integrity
                    && p.integrity.is_none()
                    && p.files.iter().all(|f| f.hash.is_none())
                    && !p.bundled
                    && !p.conditional
                    && p.source() == Source::Registry
                {
                    out.push(sig(
                        SignalKind::IntegrityMissing,
                        p,
                        None,
                        p.resolved.clone(),
                    ));
                }
            }
        }
    }

    // --- resolved-mismatch ---------------------------------------------------
    let pep440 = after.format.versioning() == Versioning::Pep440;
    let mismatch = |p: &Package| -> Option<String> {
        if pep440 {
            return python_file_mismatch(p);
        }
        let r = p.resolved.as_deref()?;
        let (n, v) = source::registry_tarball(r)?;
        let want_v = source::normalized_semver(&p.version).unwrap_or_else(|| p.version.clone());
        if n != p.name || v != want_v {
            Some(format!("{n}@{v}"))
        } else {
            None
        }
    };
    let old_mismatch: BTreeSet<(&str, &str, Option<&str>)> = before
        .packages
        .iter()
        .filter(|p| real(p) && mismatch(p).is_some())
        .map(|p| (p.name.as_str(), p.version.as_str(), p.resolved.as_deref()))
        .collect();
    for p in after.packages.iter().filter(|p| real(p)) {
        if let Some(names) = mismatch(p) {
            if !old_mismatch.contains(&(p.name.as_str(), p.version.as_str(), p.resolved.as_deref()))
            {
                let after_text = if pep440 {
                    names
                } else {
                    format!("{names} ({})", p.resolved.as_deref().unwrap_or(""))
                };
                out.push(Signal {
                    before: Some(format!("{}@{}", p.name, p.version)),
                    after: Some(after_text),
                    ..sig(SignalKind::ResolvedMismatch, p, None, None)
                });
            }
        }
    }

    // --- new-host --------------------------------------------------------------
    let mut known: BTreeSet<String> = after
        .format
        .default_hosts()
        .iter()
        .chain(before.format.default_hosts())
        .map(|h| h.to_string())
        .collect();
    for p in &before.packages {
        for u in p.urls() {
            if let Some(h) = source::host(u) {
                known.insert(h);
            }
        }
    }
    let mut by_host: BTreeMap<String, Vec<&Package>> = BTreeMap::new();
    for p in after.packages.iter().filter(|p| real(p)) {
        let mut hosts: BTreeSet<String> = BTreeSet::new();
        for u in p.urls() {
            if let Some(h) = source::host(u) {
                if !known.contains(&h) {
                    hosts.insert(h);
                }
            }
        }
        for h in hosts {
            by_host.entry(h).or_default().push(p);
        }
    }
    for (h, ps) in by_host {
        let first = ps[0];
        out.push(Signal {
            more: ps.len() - 1,
            ..sig(SignalKind::NewHost, first, None, Some(h))
        });
    }

    // --- duplicate-key / sections-disagree ------------------------------------
    for (hk, sk) in [
        (HazardKind::DuplicateKey, SignalKind::DuplicateKey),
        (HazardKind::SectionsDisagree, SignalKind::SectionsDisagree),
    ] {
        let old: BTreeSet<&str> = before
            .hazards
            .iter()
            .filter(|h| h.kind == hk)
            .map(|h| h.path.as_str())
            .collect();
        for h in after
            .hazards
            .iter()
            .filter(|h| h.kind == hk && !old.contains(h.path.as_str()))
        {
            out.push(Signal {
                kind: sk,
                name: h.name.clone(),
                version: h.version.clone(),
                id: h.path.clone(),
                before: None,
                after: Some(h.detail.clone()),
                more: 0,
            });
        }
    }

    // --- install-script --------------------------------------------------------
    let before_has_packages = before.packages.iter().any(real);
    if !before.records_install_scripts && before_has_packages {
        if after.records_install_scripts {
            notes.push(if before.format == Format::Npm {
                String::from(
                    "install scripts not compared: the old lockfile is npm lockfileVersion 1, which does not record them",
                )
            } else {
                format!(
                    "install scripts not compared: the old lockfile ({}) does not record them",
                    before.format.label(before.schema)
                )
            });
        }
    } else if after.records_install_scripts {
        let had: BTreeSet<&str> = before
            .packages
            .iter()
            .filter(|p| real(p) && p.install_script)
            .map(|p| p.name.as_str())
            .collect();
        let mut done: BTreeSet<&str> = BTreeSet::new();
        for p in after
            .packages
            .iter()
            .filter(|p| real(p) && p.install_script)
        {
            if !had.contains(p.name.as_str()) && done.insert(p.name.as_str()) {
                let s = match b.versions.get(p.name.as_str()) {
                    Some(v) => sig(
                        SignalKind::InstallScript,
                        p,
                        Some(format!("{} {} without one", p.name, v.join(", "))),
                        None,
                    ),
                    None => sig(
                        SignalKind::InstallScript,
                        p,
                        None,
                        Some(String::from("a new package that runs an install script")),
                    ),
                };
                out.push(s);
            }
        }
    }

    // --- non-registry-source ---------------------------------------------------
    // a git source is the same commit however the format spells it; a local
    // path (inside the project, so in the same change) only counts when the
    // name was not local or a link before
    let key_of = |p: &Package| p.resolved.as_deref().map(source::source_key);
    let old_local: BTreeSet<&str> = before
        .packages
        .iter()
        .filter(|p| matches!(p.source(), Source::Local | Source::Link))
        .map(|p| p.name.as_str())
        .collect();
    let old_sources: BTreeSet<(&str, Option<String>)> = before
        .packages
        .iter()
        .filter(|p| real(p))
        .map(|p| (p.name.as_str(), key_of(p)))
        .collect();
    let mut done: BTreeSet<(&str, Option<String>)> = BTreeSet::new();
    for p in after.packages.iter().filter(|p| real(p) && !p.bundled) {
        if !matches!(
            p.source(),
            Source::Git | Source::Tarball | Source::Local | Source::Replaced
        ) {
            continue;
        }
        if p.source() == Source::Local && old_local.contains(p.name.as_str()) {
            continue;
        }
        let key = (p.name.as_str(), key_of(p));
        if old_sources.contains(&key) || !done.insert(key) {
            continue;
        }
        // the project's own code (a Cargo workspace member or path
        // dependency, a uv project member): the diff shows it, unless the
        // name came from somewhere else before
        if p.origin == Some(Source::Local)
            && p.resolved.is_none()
            && !b.instances.get(p.name.as_str()).is_some_and(|ps| {
                ps.iter()
                    .any(|q| q.source() != Source::Local || q.resolved.is_some())
            })
        {
            continue;
        }
        let prev = b
            .instances
            .get(p.name.as_str())
            .and_then(|ps| ps.iter().find_map(|q| q.resolved.clone()));
        out.push(sig(
            SignalKind::NonRegistrySource,
            p,
            prev,
            p.resolved.clone(),
        ));
    }

    // --- range-mismatch --------------------------------------------------------
    let old_bad: BTreeSet<(String, String, String)> = range_mismatches(before)
        .into_iter()
        .map(|(d, p)| (d.0, d.1, p.version.clone()))
        .collect();
    for ((from, name, spec), p) in range_mismatches(after) {
        if old_bad.contains(&(from.clone(), name.clone(), p.version.clone())) {
            continue;
        }
        let before = if from.is_empty() {
            format!("the project declares {name}@{spec}")
        } else if from == "yarn.lock" && after.schema == 1 {
            format!("yarn.lock entry {name}@{spec}")
        } else {
            format!("{from} declares {name}@{spec}")
        };
        out.push(Signal {
            // the name the project uses (a link target's lockfile entry may lack it)
            name: name.clone(),
            before: Some(before),
            after: Some(format!("locked {}", p.version)),
            ..sig(SignalKind::RangeMismatch, p, None, None)
        });
    }

    // --- insecure-url ------------------------------------------------------------
    let old_urls: BTreeSet<&str> = before.packages.iter().flat_map(|p| p.urls()).collect();
    let mut by_scheme: BTreeMap<String, Vec<&Package>> = BTreeMap::new();
    for p in after.packages.iter().filter(|p| real(p)) {
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for r in p.urls() {
            if old_urls.contains(r) {
                continue;
            }
            if let Some(s) = source::scheme(r) {
                if s == "http" || s == "git" || s == "git+http" {
                    let h = source::host(r).unwrap_or_default();
                    keys.insert(format!("{s}://{h}"));
                }
            }
        }
        for k in keys {
            by_scheme.entry(k).or_default().push(p);
        }
    }
    for (k, ps) in by_scheme {
        out.push(Signal {
            more: ps.len() - 1,
            ..sig(SignalKind::InsecureUrl, ps[0], None, Some(k))
        });
    }

    // order and cap
    out.sort_by(|x, y| {
        y.kind
            .severity()
            .cmp(&x.kind.severity())
            .then(x.kind.cmp(&y.kind))
            .then_with(|| x.name.cmp(&y.name))
            .then_with(|| x.id.cmp(&y.id))
    });
    let mut capped: Vec<Signal> = Vec::with_capacity(out.len());
    let mut i = 0;
    while i < out.len() {
        let kind = out[i].kind;
        let mut j = i;
        while j < out.len() && out[j].kind == kind {
            j += 1;
        }
        let n = j - i;
        for (k, s) in out[i..j].iter().enumerate() {
            if k < PER_KIND {
                capped.push(s.clone());
            }
        }
        if n > PER_KIND {
            let extra: usize = out[i + PER_KIND..j].iter().map(|s| 1 + s.more).sum();
            capped.last_mut().unwrap().more += extra;
        }
        i = j;
    }
    capped
}

/// Direct declarations whose installed version is outside the declared range:
/// `((from, name, spec), package)`, judged like npm's `depValid` on the edge
/// npm keeps (one per name: a later list in peer, optional-peer, prod,
/// optional, dev order replaces an earlier one; a root dependency on a
/// workspace is a workspace edge). Only semver ranges and `npm:` aliases to
/// one are checked; tags, URLs, git and paths are not ranges.
///
/// A Yarn 1 `yarn.lock` records no declarations, but each entry key is a
/// `name@range` that the project or a dependency declares; every key is
/// checked against its entry's version, with `from` set to `"yarn.lock"`.
pub fn range_mismatches(lock: &Lockfile) -> Vec<((String, String, String), &Package)> {
    use crate::DepKind;
    let rank = |k: DepKind| match k {
        DepKind::Peer => 0,
        DepKind::PeerOptional => 1,
        DepKind::Prod => 2,
        DepKind::Optional => 3,
        DepKind::Dev => 4,
    };
    let mut effective: BTreeMap<(&str, &str), &crate::Declared> = BTreeMap::new();
    for d in &lock.declared {
        let e = effective
            .entry((d.from.as_str(), d.name.as_str()))
            .or_insert(d);
        if rank(d.kind) >= rank(e.kind) {
            *e = d;
        }
    }
    let by_id: BTreeMap<&str, &Package> =
        lock.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut out = Vec::new();
    for d in effective.values() {
        let Some(id) = &d.resolved_id else { continue };
        let Some(mut p) = by_id.get(id.as_str()).copied() else {
            continue;
        };
        if let Some(t) = &p.link {
            if d.from.is_empty() && !t.split('/').any(|s| s == "node_modules") {
                continue; // the root's edge to a workspace
            }
            match by_id.get(t.as_str()) {
                Some(tp) => p = tp,
                None => continue,
            }
        }
        if lock.format.versioning() == Versioning::Pep440 {
            // a PEP 508 specifier set; pre-releases allowed, since the
            // resolver may have been told to take them
            let spec = d.spec.trim();
            if spec.is_empty() {
                continue;
            }
            let Ok(set) = verdiff::pep440::SpecifierSet::parse(spec) else {
                continue;
            };
            if verdiff::pep440::parse(&p.version).is_none() {
                continue;
            }
            if !set.contains(&p.version, Some(true)) {
                out.push(((d.from.clone(), d.name.clone(), d.spec.clone()), p));
            }
            continue;
        }
        if !matches!(lock.format, Format::Npm | Format::Yarn | Format::Pnpm) {
            continue; // Cargo and Go record no ranges
        }
        let range = match d.spec.strip_prefix("npm:") {
            Some(rest) => {
                let at = if let Some(r) = rest.strip_prefix('@') {
                    r.find('@').map(|i| i + 1)
                } else {
                    rest.find('@')
                };
                match at {
                    Some(i) => rest[i + 1..].trim().to_string(),
                    // Yarn 2+ reads `npm:<range>` as a range of the package
                    // itself; npm and pnpm read `npm:<x>` as the package x
                    None if lock.format == Format::Yarn && semverreq::valid_range(rest) => {
                        rest.to_string()
                    }
                    None => String::from("*"),
                }
            }
            None => d.spec.trim().to_string(),
        };
        if range.is_empty() || range == "*" || !semverreq::valid_range(&range) {
            continue;
        }
        if verdiff::parse(&p.version).is_none() {
            continue;
        }
        if !semverreq::satisfies(&p.version, &range) {
            out.push(((d.from.clone(), d.name.clone(), d.spec.clone()), p));
        }
    }
    if lock.format == crate::Format::Yarn && lock.schema == 1 {
        for p in &lock.packages {
            if verdiff::parse(&p.version).is_none() {
                continue;
            }
            for key in p.id.split(", ") {
                let (name, spec) = crate::format::yarn::normalize_pattern(key);
                // `alias@npm:real@range`; a bare `npm:` is not a range here
                let range = match spec.strip_prefix("npm:") {
                    Some(rest) => match normalize_pattern_range(rest) {
                        Some(r) => r,
                        None => continue,
                    },
                    None => spec.trim().to_string(),
                };
                if range.is_empty() || range == "*" || !semverreq::valid_range(&range) {
                    continue;
                }
                if !semverreq::satisfies(&p.version, &range) {
                    out.push(((String::from("yarn.lock"), name, spec), p));
                }
            }
        }
    }
    out
}

/// The range of `name@range` (scoped names too), if there is an `@range`.
fn normalize_pattern_range(s: &str) -> Option<String> {
    let at = match s.strip_prefix('@') {
        Some(r) => r.find('@').map(|i| i + 1)?,
        None => s.find('@')?,
    };
    Some(s[at + 1..].trim().to_string())
}

/// Whether every registry package of this lockfile should carry a hash, so a
/// new one without any is worth a signal.
fn expects_integrity(lock: &Lockfile) -> bool {
    match lock.format {
        Format::Npm => lock.schema >= 2,
        Format::Yarn | Format::Pnpm => true,
        Format::Cargo | Format::Poetry | Format::Uv | Format::Pdm => true,
        // pip's hash-checking mode is all or nothing
        Format::Pip => lock.packages.iter().any(|p| p.integrity.is_some()),
        _ => false,
    }
}

/// A Python package whose wheel or sdist file name names another project or
/// version: `requests 2.32.3` with `evil-1.0-py3-none-any.whl`.
fn python_file_mismatch(p: &Package) -> Option<String> {
    for f in &p.files {
        let Some((project, version)) = crate::format::python_file_name(&f.name) else {
            continue;
        };
        let same_name =
            crate::format::canonical_name(&project) == crate::format::canonical_name(&p.name);
        let same_version = match (
            verdiff::pep440::parse(&version),
            verdiff::pep440::parse(&p.version),
        ) {
            (Some(a), Some(b)) => verdiff::pep440::compare(&a, &b) == core::cmp::Ordering::Equal,
            _ => version == p.version,
        };
        if !same_name || !same_version {
            return Some(f.name.clone());
        }
    }
    None
}
