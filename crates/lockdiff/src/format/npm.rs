//! npm `package-lock.json` / `npm-shrinkwrap.json` / `node_modules/.package-lock.json`,
//! lockfileVersion 1 to 4, read the way npm's Arborist `loadVirtual` reads it
//! (the code behind `npm ls --package-lock-only` and `npm ci`).
//!
//! * lockfileVersion 2, 3 and 4 have a flat `packages` map keyed by install
//!   location; npm reads only that map whenever it is present (even empty).
//! * lockfileVersion 1 has only the nested `dependencies` tree, whose
//!   `version` field may hold a version, an `npm:` alias, a git URL, a
//!   `file:` path or a tarball URL; npm migrates it entry by entry
//!   (`Shrinkwrap#metaFromLock`), and so does [`parse`].
//! * lockfileVersion 2 carries both. npm 7+ reads `packages`, npm 6 and
//!   v1-only tools read `dependencies`; [`parse`] reads both and records every
//!   difference as a [`HazardKind::SectionsDisagree`].

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::arborist;
use super::npa::{self, Hosted, Spec};
use crate::json::{self, Value};
use crate::{Declared, DepKind, Format, Hazard, HazardKind, Lockfile, Package, ParseError};

/// The newest lockfileVersion npm (12) reads; newer files are refused, as npm does.
pub const MAX_LOCKFILE_VERSION: u32 = 4;

/// One entry's metadata, as npm keeps it in `Shrinkwrap.data.packages`.
#[derive(Clone, Debug, Default)]
struct Meta {
    name: Option<String>,
    version: Option<String>,
    resolved: Option<String>,
    integrity: Option<String>,
    dev: bool,
    optional: bool,
    dev_optional: bool,
    peer: bool,
    in_bundle: bool,
    install: bool,
    link: bool,
    deps: Vec<(String, String, DepKind)>,
    bundle: Option<Vec<String>>,
    workspaces: Vec<String>,
}

fn err(message: String) -> ParseError {
    ParseError {
        offset: None,
        message,
    }
}

/// Parse an npm lockfile.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let doc = json::parse(bytes)?;
    if !matches!(doc, Value::Object(_)) {
        return Err(err(String::from("the top level is not a JSON object")));
    }
    let lv = json::number(json::get(&doc, "lockfileVersion"));
    if let Some(v) = lv {
        if v > MAX_LOCKFILE_VERSION as f64 {
            return Err(err(format!(
                "unsupported lockfileVersion {v} (npm reads up to {MAX_LOCKFILE_VERSION})"
            )));
        }
    }
    let schema = match lv {
        Some(v) if v >= 1.0 && v <= MAX_LOCKFILE_VERSION as f64 && (v as u32) as f64 == v => {
            v as u32
        }
        _ => 1,
    };

    let mut hazards = Vec::new();
    for (path, key) in json::duplicates(&doc, 200) {
        let mut p = path.clone();
        json::push_key(&mut p, &key);
        hazards.push(Hazard {
            kind: HazardKind::DuplicateKey,
            name: String::new(),
            version: String::new(),
            path: p,
            detail: format!(
                "key {key:?} appears more than once{}; npm uses the last value",
                in_where(&path)
            ),
        });
    }

    let packages = json::get(&doc, "packages");
    let dependencies = json::get(&doc, "dependencies");
    let v2plus = json::truthy(packages);
    let (metas, records_direct) = if v2plus {
        (read_packages(packages.unwrap())?, true)
    } else if json::truthy(dependencies) {
        (read_v1(dependencies.unwrap()), false)
    } else {
        (Vec::new(), v2plus)
    };

    let mut lock = build(metas, schema, records_direct, !v2plus)?;
    lock.records_install_scripts = v2plus;
    if v2plus && json::truthy(dependencies) {
        // npm 6 and v1-only readers install from this section instead.
        if let Ok(old) = build(read_v1(dependencies.unwrap()), schema, false, true) {
            sections_disagree(&lock, &old, &mut hazards);
        }
    }
    label_duplicates(&lock, v2plus, &mut hazards);
    lock.hazards = hazards;
    Ok(lock)
}

/// Names the package whose entry holds each duplicate key.
fn label_duplicates(lock: &Lockfile, v2plus: bool, hazards: &mut [Hazard]) {
    if !hazards.iter().any(|h| h.kind == HazardKind::DuplicateKey) {
        return;
    }
    let mut prefixes: Vec<(String, &Package)> = Vec::new();
    for p in &lock.packages {
        let mut path = String::new();
        if v2plus {
            json::push_key(&mut path, "packages");
            json::push_key(&mut path, &p.id);
        } else {
            if !p.id.starts_with("node_modules/") {
                continue;
            }
            for seg in p.id.split("node_modules/").skip(1) {
                if !path.is_empty() {
                    path.push('.');
                }
                path.push_str("dependencies");
                json::push_key(&mut path, seg.trim_end_matches('/'));
            }
        }
        prefixes.push((path, p));
    }
    // the longest prefix wins: node_modules/a/node_modules/b over node_modules/a
    prefixes.sort_by_key(|p| core::cmp::Reverse(p.0.len()));
    for h in hazards
        .iter_mut()
        .filter(|h| h.kind == HazardKind::DuplicateKey)
    {
        let hit = prefixes.iter().find(|(pre, _)| {
            h.path.starts_with(pre.as_str())
                && matches!(
                    h.path.as_bytes().get(pre.len()),
                    None | Some(b'.') | Some(b'[')
                )
        });
        if let Some((_, p)) = hit {
            h.name = p.name.clone();
            h.version = p.version.clone();
        }
    }
}

fn in_where(path: &str) -> String {
    if path.is_empty() {
        String::from(" at the top level")
    } else {
        format!(" in {path}")
    }
}

// ---------------------------------------------------------------------------
// lockfileVersion 2+: the `packages` map
// ---------------------------------------------------------------------------

fn read_packages(packages: &Value) -> Result<Vec<(String, Meta)>, ParseError> {
    let mut out = Vec::new();
    for (loc, v) in json::members(packages) {
        if !matches!(v, Value::Object(_)) {
            return Err(err(format!("packages[{loc:?}] is not an object")));
        }
        out.push((loc, read_meta(v)));
    }
    Ok(out)
}

fn read_meta(v: &Value) -> Meta {
    let s = |k: &str| json::string(json::get(v, k)).filter(|x| !x.is_empty());
    let t = |k: &str| json::truthy(json::get(v, k));
    let mut deps = Vec::new();
    let optional_names: Vec<String> =
        json::members(json::get(v, "optionalDependencies").unwrap_or(&Value::Null))
            .into_iter()
            .map(|(k, _)| k)
            .collect();
    let peer_meta = json::get(v, "peerDependenciesMeta");
    for (field, kind) in [
        ("dependencies", DepKind::Prod),
        ("devDependencies", DepKind::Dev),
        ("optionalDependencies", DepKind::Optional),
        ("peerDependencies", DepKind::Peer),
    ] {
        if let Some(obj) = json::get(v, field) {
            for (name, spec) in json::members(obj) {
                let spec = match spec {
                    Value::String(s) => json::utf16(s),
                    _ => continue,
                };
                let kind = match kind {
                    DepKind::Prod if optional_names.contains(&name) => continue,
                    DepKind::Peer => {
                        let opt = peer_meta
                            .and_then(|m| json::get(m, &name))
                            .map(|m| json::truthy(json::get(m, "optional")));
                        if opt == Some(true) {
                            DepKind::PeerOptional
                        } else {
                            DepKind::Peer
                        }
                    }
                    k => k,
                };
                deps.push((name, spec, kind));
            }
        }
    }
    let bundle =
        match json::get(v, "bundleDependencies").or_else(|| json::get(v, "bundledDependencies")) {
            Some(Value::Array(items)) => {
                Some(items.iter().filter_map(|i| json::string(Some(i))).collect())
            }
            Some(Value::Bool(true)) => Some(
                deps.iter()
                    .filter(|d| d.2 == DepKind::Prod)
                    .map(|d| d.0.clone())
                    .collect(),
            ),
            _ => None,
        };
    let workspaces = match json::get(v, "workspaces") {
        Some(Value::Array(items)) => items.iter().filter_map(|i| json::string(Some(i))).collect(),
        Some(o @ Value::Object(_)) => match json::get(o, "packages") {
            Some(Value::Array(items)) => {
                items.iter().filter_map(|i| json::string(Some(i))).collect()
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    Meta {
        bundle,
        workspaces,
        name: s("name"),
        version: s("version"),
        resolved: s("resolved"),
        integrity: s("integrity"),
        dev: t("dev"),
        optional: t("optional"),
        dev_optional: t("devOptional"),
        peer: t("peer"),
        in_bundle: t("inBundle"),
        install: t("hasInstallScript"),
        link: t("link"),
        deps,
    }
}

// ---------------------------------------------------------------------------
// lockfileVersion 1: the nested `dependencies` tree (Shrinkwrap#loadAll)
// ---------------------------------------------------------------------------

fn read_v1(dependencies: &Value) -> Vec<(String, Meta)> {
    let mut out: Vec<(String, Meta)> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    load_all(String::new(), dependencies, &mut out, &mut index, 0);
    out
}

fn put(
    out: &mut Vec<(String, Meta)>,
    index: &mut BTreeMap<String, usize>,
    loc: String,
    meta: Meta,
) {
    match index.get(&loc) {
        Some(&i) => out[i].1 = meta,
        None => {
            index.insert(loc.clone(), out.len());
            out.push((loc, meta));
        }
    }
}

fn load_all(
    location: String,
    deps: &Value,
    out: &mut Vec<(String, Meta)>,
    index: &mut BTreeMap<String, usize>,
    depth: usize,
) {
    if depth > 256 {
        return;
    }
    for (name, lock) in json::members(deps) {
        let loc = if location.is_empty() {
            format!("node_modules/{name}")
        } else {
            format!("{location}/node_modules/{name}")
        };
        let mut children_at = loc.clone();
        if let Some(target) = meta_from_lock(&loc, &name, lock, false, out, index) {
            children_at = target;
        }
        if let Some(d) = json::get(lock, "dependencies") {
            if json::truthy(Some(d)) {
                load_all(children_at, d, out, index, depth + 1);
            }
        }
    }
}

/// `specFromLock(name, lock)`: the best npm-package-arg reading of a v1 entry.
fn spec_from_lock(lock: &Value, version: Option<&str>) -> Option<Spec> {
    let from = json::string(json::get(lock, "from")).filter(|s| !s.is_empty());
    let resolved = json::string(json::get(lock, "resolved")).filter(|s| !s.is_empty());
    let integrity = json::truthy(json::get(lock, "integrity"));
    if let Some(v) = version {
        if let Some(spec) = npa::resolve(v) {
            if integrity || matches!(spec, Spec::Git { .. }) {
                return Some(spec);
            }
        }
    }
    if let Some(f) = &from {
        if let Some(spec) = npa::resolve(f) {
            if let (true, Some(v)) = (spec.registry(), version) {
                return npa::resolve(v);
            } else if resolved.is_none() {
                return Some(spec);
            }
        }
    }
    if let Some(r) = &resolved {
        if let Some(spec) = npa::resolve(r) {
            return Some(spec);
        }
    }
    npa::resolve(version.unwrap_or(""))
}

/// `Shrinkwrap#metaFromLock`. Stores the entry; returns the link target when
/// the entry is a `file:` directory (whose children live under the target).
/// `drop_version` is the `{ ...lock, version: null }` npm uses for a link target.
fn meta_from_lock(
    location: &str,
    name: &str,
    lock: &Value,
    drop_version: bool,
    out: &mut Vec<(String, Meta)>,
    index: &mut BTreeMap<String, usize>,
) -> Option<String> {
    if !matches!(lock, Value::Object(_)) {
        put(out, index, location.to_string(), Meta::default());
        return None;
    }
    let version = if drop_version {
        None
    } else {
        json::string(json::get(lock, "version")).filter(|s| !s.is_empty())
    };
    let spec = spec_from_lock(lock, version.as_deref());
    if let Some(Spec::Directory { path }) = &spec {
        let target = path.clone();
        put(
            out,
            index,
            location.to_string(),
            Meta {
                link: true,
                resolved: Some(target.clone()),
                ..Meta::default()
            },
        );
        if !index.contains_key(&target) {
            meta_from_lock(&target, name, lock, true, out, index);
        }
        return Some(target);
    }
    let mut meta = base_meta(lock);
    let resolved = json::string(json::get(lock, "resolved")).filter(|s| !s.is_empty());
    let integrity = json::string(json::get(lock, "integrity")).filter(|s| !s.is_empty());
    meta.integrity = integrity.clone();
    let registry = spec.as_ref().map(|s| s.registry()).unwrap_or(false);
    if version.is_some() && integrity.is_none() {
        match &spec {
            Some(Spec::Git { resolved }) => {
                meta.resolved = Some(resolved.clone());
                put(out, index, location.to_string(), meta);
                return None;
            }
            Some(s) if s.registry() => meta.version = version.clone(),
            _ => {}
        }
    }
    if resolved.is_some() || (spec.is_some() && !registry) {
        match &spec {
            Some(s) if s.registry() => meta.resolved = resolved.clone(),
            Some(Spec::File { path }) => meta.resolved = Some(format!("file:{path}")),
            Some(Spec::Git { resolved }) => meta.resolved = Some(resolved.clone()),
            Some(Spec::Remote { url }) => meta.resolved = Some(url.clone()),
            _ => {}
        }
    }
    if meta.version.is_none() {
        match &spec {
            Some(Spec::File { path }) => {
                let fetch = format!("file:{path}");
                if let Some((n, v)) = version_from_tgz(name, &fetch)
                    .or_else(|| version_from_tgz(name, meta.resolved.as_deref()?))
                {
                    meta.version = Some(v);
                    if n != name {
                        meta.name = Some(n);
                    }
                }
            }
            Some(Spec::Remote { url }) => {
                if let Some((n, v)) = version_from_tgz(name, url)
                    .or_else(|| version_from_tgz(name, meta.resolved.as_deref()?))
                {
                    meta.version = Some(v);
                    if n != name {
                        meta.name = Some(n);
                    }
                }
            }
            Some(Spec::Alias { name: real, sub }) => {
                meta.name = Some(real.clone());
                meta.version = Some(sub.clone());
            }
            Some(Spec::Version(v)) => meta.version = Some(v.clone()),
            _ => {}
        }
    }
    put(out, index, location.to_string(), meta);
    None
}

fn base_meta(lock: &Value) -> Meta {
    let mut deps = Vec::new();
    if let Some(req) = json::get(lock, "requires") {
        if matches!(req, Value::Object(_)) {
            for (n, s) in json::members(req) {
                if let Value::String(s) = s {
                    deps.push((n, json::utf16(s), DepKind::Prod));
                }
            }
        }
    }
    Meta {
        dev: json::truthy(json::get(lock, "dev")),
        optional: json::truthy(json::get(lock, "optional")),
        in_bundle: json::truthy(json::get(lock, "bundled")),
        deps,
        ..Meta::default()
    }
}

/// npm's `version-from-tgz`: name and version from a tarball file name.
fn version_from_tgz(name: &str, tgz: &str) -> Option<(String, String)> {
    let base = tgz.rsplit('/').next()?;
    if !base.ends_with(".tgz") {
        return None;
    }
    let lower = tgz.to_ascii_lowercase();
    if lower.starts_with("http:/") || lower.starts_with("https:/") {
        if let Some(r) = crate::source::registry_tarball(tgz) {
            return Some(r);
        }
    }
    let mut split = name.rsplit('/');
    let project = split.next()?;
    let scope = split.next();
    let rest = base.strip_prefix(project)?.strip_prefix('-')?;
    let v = crate::source::normalized_semver(&rest[..rest.len() - 4])?;
    let n = match scope {
        Some(s) if s.starts_with('@') => format!("{s}/{project}"),
        _ => project.to_string(),
    };
    Some((n, v))
}

// ---------------------------------------------------------------------------
// Building the package list (Arborist loadVirtual)
// ---------------------------------------------------------------------------

/// `@npmcli/name-from-folder`.
fn name_from_folder(loc: &str) -> String {
    let mut it = loc.rsplit('/');
    let base = it.next().unwrap_or("");
    match it.next() {
        Some(scope) if scope.starts_with('@') => format!("{scope}/{base}"),
        _ => base.to_string(),
    }
}

/// npm's `consistentResolve` for a `resolved` value read from `packages`.
fn consistent_resolve(r: &str) -> String {
    if r.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) {
        let mut p = &r[5..];
        while p.starts_with("//") {
            p = &p[1..];
        }
        return format!("file:{}", or_dot(npa::normalize(p)));
    }
    if let Some(h) = Hosted::from_url(r) {
        return h.consistent();
    }
    if r.starts_with('.') || r.starts_with('/') || r.starts_with("~/") {
        return format!("file:{}", or_dot(npa::normalize(r)));
    }
    r.to_string()
}

fn or_dot(s: String) -> String {
    if s.is_empty() { String::from(".") } else { s }
}

fn dirname(loc: &str) -> &str {
    match loc.rfind('/') {
        Some(i) => &loc[..i],
        None => "",
    }
}

fn build(
    metas: Vec<(String, Meta)>,
    schema: u32,
    records_direct: bool,
    v1: bool,
) -> Result<Lockfile, ParseError> {
    let mut by_loc: BTreeMap<String, Meta> = BTreeMap::new();
    let mut root = Meta::default();
    for (loc, mut meta) in metas {
        if loc.is_empty() {
            root = meta;
            continue;
        }
        if meta.name.is_none() && !meta.link {
            meta.name = Some(name_from_folder(&loc));
        }
        by_loc.insert(loc, meta);
    }
    // links must point at an entry (Arborist: EMISSINGTARGET)
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for (loc, meta) in &by_loc {
        if meta.link {
            let target = npa::normalize(meta.resolved.as_deref().unwrap_or(""));
            if target.is_empty() || !by_loc.contains_key(&target) {
                return Err(err(format!(
                    "{loc:?} is a link to {target:?}, which is not in the lockfile (npm: EMISSINGTARGET)"
                )));
            }
            targets.insert(loc.clone(), target);
        }
    }

    // workspaces: folders matching the root's globs, named by their entries
    let locs: Vec<&str> = by_loc.keys().map(|k| k.as_str()).collect();
    let ws_locs = arborist::match_workspaces(&root.workspaces, &locs);
    let ws: Vec<(String, String)> = ws_locs
        .iter()
        .map(|l| {
            (
                by_loc[l]
                    .name
                    .clone()
                    .unwrap_or_else(|| name_from_folder(l)),
                l.clone(),
            )
        })
        .collect();

    let mut inputs = Vec::with_capacity(by_loc.len() + 1);
    let to_input = |loc: &str, m: &Meta| arborist::Input {
        loc: loc.to_string(),
        link_target: targets.get(loc).cloned(),
        dev: m.dev,
        optional: m.optional,
        dev_optional: m.dev_optional,
        peer: m.peer,
        in_bundle: m.in_bundle,
        bundle: m.bundle.clone(),
        deps: m.deps.iter().map(|(n, _, k)| (n.clone(), *k)).collect(),
    };
    inputs.push(to_input("", &root));
    for (loc, m) in &by_loc {
        inputs.push(to_input(loc, m));
    }
    let graph = arborist::compute(&inputs, &ws, v1);
    let mut notes = Vec::new();
    if graph.bundle_fallbacks > 0 {
        notes.push(format!(
            "bundled-dependency membership of {} packages is the lockfile's own flag: the search for it \
             exceeded {} steps",
            graph.bundle_fallbacks,
            arborist::BUNDLE_BUDGET
        ));
    }

    let mut packages = Vec::with_capacity(by_loc.len());
    for (k, (loc, meta)) in by_loc.iter().enumerate() {
        let (f, in_bundle) = graph.flags[k + 1];
        let flags = (
            f.dev,
            f.optional,
            f.dev_optional && !f.dev && !f.optional,
            f.peer,
        );
        if let Some(target) = targets.get(loc) {
            let t = &by_loc[target];
            packages.push(Package {
                id: loc.clone(),
                name: t.name.clone().unwrap_or_else(|| name_from_folder(target)),
                version: t.version.clone().unwrap_or_default(),
                resolved: Some(format!(
                    "file:{}",
                    or_dot(npa::relpath(dirname(loc), target))
                )),
                integrity: None,
                dev: flags.0,
                optional: flags.1,
                dev_optional: flags.2,
                peer: flags.3,
                bundled: in_bundle,
                install_script: t.install,
                link: Some(target.clone()),
                conditional: false,
                origin: None,
                files: Vec::new(),
                alternates: Vec::new(),
                metadata_only: false,
            });
            continue;
        }
        packages.push(Package {
            id: loc.clone(),
            name: meta.name.clone().unwrap_or_default(),
            version: meta.version.clone().unwrap_or_default(),
            resolved: meta.resolved.as_deref().map(consistent_resolve),
            integrity: meta.integrity.clone(),
            dev: flags.0,
            optional: flags.1,
            dev_optional: flags.2,
            peer: flags.3,
            bundled: in_bundle,
            install_script: meta.install,
            link: None,
            conditional: false,
            origin: None,
            files: Vec::new(),
            alternates: Vec::new(),
            metadata_only: false,
        });
    }

    let mut declared = Vec::new();
    if records_direct {
        let mut declare = |from: &str, deps: &[(String, String, DepKind)]| {
            for (name, spec, kind) in deps {
                declared.push(Declared {
                    from: from.to_string(),
                    name: name.clone(),
                    spec: spec.clone(),
                    kind: *kind,
                    resolved_id: resolve_dep(&by_loc, from, name),
                });
            }
        };
        declare("", &root.deps);
        // every package folder outside node_modules is the project's own
        // (a workspace, a link target, or a stale workspace npm still reads)
        for (loc, m) in &by_loc {
            if !m.link && !loc.split('/').any(|s| s == "node_modules") {
                declare(loc, &m.deps);
            }
        }
    }

    Ok(Lockfile {
        format: Format::Npm,
        schema,
        packages,
        declared,
        records_direct,
        records_install_scripts: false,
        hazards: Vec::new(),
        notes,
    })
}

/// Arborist `node.resolve(name)`: the nearest `node_modules/<name>` from
/// `from` up through the packages above it to the root.
fn resolve_dep(by_loc: &BTreeMap<String, Meta>, from: &str, name: &str) -> Option<String> {
    let segs: Vec<&str> = from.split('/').filter(|s| !s.is_empty()).collect();
    for k in (0..=segs.len()).rev() {
        let prefix = segs[..k].join("/");
        if k != segs.len() && !prefix.is_empty() && !by_loc.contains_key(&prefix) {
            continue;
        }
        let check = if prefix.is_empty() {
            format!("node_modules/{name}")
        } else {
            format!("{prefix}/node_modules/{name}")
        };
        if by_loc.contains_key(&check) {
            return Some(check);
        }
    }
    None
}

/// Compare the `packages` reading with the `dependencies` reading of a v2 file.
fn sections_disagree(new: &Lockfile, old: &Lockfile, hazards: &mut Vec<Hazard>) {
    let old_by: BTreeMap<&str, &Package> =
        old.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let new_by: BTreeMap<&str, &Package> =
        new.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut n = 0;
    let mut push = |p: &Package, detail: String, hazards: &mut Vec<Hazard>| {
        n += 1;
        if n <= 200 {
            hazards.push(Hazard {
                kind: HazardKind::SectionsDisagree,
                path: p.id.clone(),
                name: p.name.clone(),
                version: p.version.clone(),
                detail,
            });
        }
    };
    for p in &new.packages {
        if p.link.is_some() || !p.id.contains("node_modules/") {
            continue;
        }
        match old_by.get(p.id.as_str()) {
            None => push(
                p,
                String::from("in `packages` (npm 7+) but not in `dependencies` (npm 6)"),
                hazards,
            ),
            Some(o) => {
                if o.link.is_some() {
                    continue;
                }
                let mut diffs = Vec::new();
                if !o.version.is_empty() && !p.version.is_empty() && o.version != p.version {
                    diffs.push(format!("version {} vs {}", o.version, p.version));
                }
                if o.name != p.name && !o.version.is_empty() {
                    diffs.push(format!("name {} vs {}", o.name, p.name));
                }
                if let (Some(a), Some(b)) = (&o.integrity, &p.integrity) {
                    if a != b {
                        diffs.push(format!("integrity {} vs {}", short(a), short(b)));
                    }
                }
                if let (Some(a), Some(b)) = (&o.resolved, &p.resolved) {
                    if a != b && !a.starts_with("file:") && !b.starts_with("file:") {
                        diffs.push(format!("resolved {a} vs {b}"));
                    }
                }
                if !diffs.is_empty() {
                    push(
                        p,
                        format!(
                            "`dependencies` (npm 6) vs `packages` (npm 7+): {}",
                            diffs.join(", ")
                        ),
                        hazards,
                    );
                }
            }
        }
    }
    for o in &old.packages {
        if o.link.is_some() || !o.id.contains("node_modules/") {
            continue;
        }
        if !new_by.contains_key(o.id.as_str()) && !under_link(&o.id, new) {
            push(
                o,
                String::from("in `dependencies` (npm 6) but not in `packages` (npm 7+)"),
                hazards,
            );
        }
    }
}

fn under_link(id: &str, lock: &Lockfile) -> bool {
    lock.packages
        .iter()
        .any(|p| p.link.is_some() && id.starts_with(&p.id) && id[p.id.len()..].starts_with('/'))
}

/// First 16 characters of an integrity string, for messages.
pub fn short(s: &str) -> String {
    let mut out: String = s.chars().take(20).collect();
    if s.chars().count() > 20 {
        out.push('…');
    }
    out
}
