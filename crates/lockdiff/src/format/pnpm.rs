//! pnpm `pnpm-lock.yaml`, read the way `pnpm install --frozen-lockfile`
//! reads it: lockfileVersion 9.x as pnpm 10.34.9 does, 5.x and 6.x as
//! pnpm 8.15.9 does (the newest pnpm that still reads them; pnpm 9+ ignores
//! them and pnpm 8 refuses 9.x).
//!
//! The reading is a port of pnpm's own code, JavaScript coercions included:
//! `@pnpm/lockfile.fs` `readWantedLockfile` (BOM, a leading environment
//! document, js-yaml 4 with duplicate keys refused, v9 `packages` merged
//! into `snapshots`, v6 inline specifiers and `/name@version` paths
//! converted back), `nameVerFromPkgSnapshot`, `pkgSnapshotToResolution`
//! (registry tarball URLs computed with `get-npm-tarball-url` against
//! `https://registry.npmjs.org/`, pnpm 10's refusal of a registry-style
//! dependency path backed by another kind of resolution) and
//! `dependency-path`. A file pnpm refuses is an error here too. A file with
//! git conflict markers, which pnpm merges on the fly, is refused.
//!
//! One [`Package`] per package snapshot (v9 `snapshots`, older `packages`),
//! its id the key the file writes (`debug@4.4.3(supports-color@7.2.0)`,
//! `/is-number@7.0.0`, `/is-number/7.0.0`). `resolved` is what pnpm fetches:
//! the tarball URL (computed for registry packages), `git+<repo>#<commit>`
//! for git, `file:<dir>` for directories. Flags come from `dev`, `optional`
//! and `requiresBuild` (v5/v6). `requiresBuild` is not a record of install
//! scripts: pnpm 7 and 8 also write it, without looking, for every package
//! that was optional when they resolved it (and keep it after), so
//! [`Lockfile::records_install_scripts`] is false and no install-script
//! signal is drawn from it. Every importer (`.` is the root) declares
//! its `dependencies`, `devDependencies` and `optionalDependencies`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::js;
use super::yaml::{self, Flavor, Yaml};
use crate::{Declared, DepKind, Format, Lockfile, Package, ParseError};

const REGISTRY: &str = "https://registry.npmjs.org/";

/// Why a read stopped.
enum Fail {
    /// pnpm's BROKEN_LOCKFILE (YAML or conversion error).
    Broken(String),
    /// Any other error pnpm throws.
    Other(String),
    /// Conflict markers: pnpm would merge the two sides.
    Conflict,
}

fn err(msg: String) -> ParseError {
    ParseError {
        offset: None,
        message: msg,
    }
}

/// `(name, value)` pairs of a dependency block; `None` is `undefined`.
type Refs = Vec<(String, Option<Yaml>)>;

/// `(lockfile key, depPath, snapshot)` per package.
type Snapshots = Vec<(String, String, Yaml)>;

/// One importer after pnpm's conversion: specifiers and, per dependency
/// field, (name, reference).
struct Importer {
    id: String,
    specifiers: Refs,
    fields: Vec<(DepKind, Refs)>,
}

impl Importer {
    fn specifier(&self, name: &str) -> Option<&Yaml> {
        self.specifiers
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.as_ref())
    }
}

/// A converted lockfile: (internal depPath, id as the file writes it, snapshot).
struct Model {
    major: u64,
    v9: bool,
    packages: Vec<(String, String, Yaml)>,
    importers: Vec<Importer>,
}

/// Parse `pnpm-lock.yaml`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let model = match read_v9(text) {
        Ok(Some(m)) => m,
        Ok(None) => read_v5_v6(text)?,
        Err(Fail::Broken(m)) => {
            if yaml_says_v9(text) {
                return Err(err(format!("pnpm-lock.yaml is broken: {m}")));
            }
            read_v5_v6(text)?
        }
        Err(Fail::Other(m)) => return Err(err(m)),
        Err(Fail::Conflict) => return Err(conflict()),
    };
    build(model)
}

fn conflict() -> ParseError {
    err(String::from(
        "pnpm-lock.yaml has git conflict markers; pnpm would merge both sides on install, which is not supported: resolve the conflict first",
    ))
}

fn is_diff(s: &str) -> bool {
    s.contains("<<<<<<<") && s.contains("=======") && s.contains(">>>>>>>")
}

/// pnpm 10's extractMainDocument: a leading `---` document (pnpm's
/// environment lockfile) is dropped.
fn extract_main_document(s: &str) -> &str {
    if !s.starts_with("---\n") {
        return s;
    }
    match s[4..].find("\n---\n") {
        Some(i) => &s[4 + i + 5..],
        None => s,
    }
}

/// `(lockfile.lockfileVersion ?? 0).toString()`
fn version_text(v: Option<&Yaml>) -> String {
    if js::nullish(v) {
        String::from("0")
    } else {
        js::string(v)
    }
}

fn yaml_says_v9(text: &str) -> bool {
    match yaml::parse(extract_main_document(text), Flavor::Pnpm) {
        Ok(d) => {
            let v = js::prop(Some(&d.root), "lockfileVersion");
            js::semver_major(&js::comver_to_semver(&version_text(v))) == Some(9)
        }
        Err(_) => false,
    }
}

/// Check the version against pnpm's `wantedVersions` majors.
fn version_ok(v: Option<&Yaml>, majors: &[u64]) -> Result<(u64, bool), Fail> {
    let sv = js::comver_to_semver(&version_text(v));
    match js::semver_major(&sv) {
        Some(m) => Ok((m, majors.contains(&m))),
        None => Err(Fail::Other(format!(
            "pnpm-lock.yaml: Invalid Version: {sv}"
        ))),
    }
}

// --- pnpm 10: lockfileVersion 9 -----------------------------------------------

fn read_v9(text: &str) -> Result<Option<Model>, Fail> {
    let main = extract_main_document(text);
    let broken = |m: String| {
        if is_diff(main) {
            Fail::Conflict
        } else {
            Fail::Broken(m)
        }
    };
    let root = yaml::parse(main, Flavor::Pnpm)
        .map_err(|e| broken(e.to_string()))?
        .root;
    let (packages, importers) = convert_v9(&root).map_err(broken)?;
    let (major, ok) = version_ok(js::prop(Some(&root), "lockfileVersion"), &[9])?;
    if !ok {
        return Ok(None);
    }
    Ok(Some(Model {
        major,
        v9: true,
        packages,
        importers,
    }))
}

/// convertToLockfileObject.
fn convert_v9(root: &Yaml) -> Result<(Snapshots, Vec<Importer>), String> {
    if matches!(root, Yaml::Null) {
        return Err(String::from(
            "Cannot destructure the lockfile: it is empty or null",
        ));
    }
    let r = Some(root);
    let pkg_info = js::Props::new(js::prop(r, "packages"));
    let mut out = Vec::new();
    let snaps = js::prop(r, "snapshots");
    let snap_entries = if js::nullish(snaps) {
        Vec::new()
    } else {
        js::entries(snaps.unwrap())
    };
    for (dp, snap) in snap_entries {
        if matches!(snap, Yaml::Null) {
            return Err(String::from("Cannot convert undefined or null to object"));
        }
        // Object.assign(snapshot, packages[removeSuffix(depPath)])
        let mut merged: Vec<(String, Yaml)> = match &snap {
            Yaml::Map(m) => m.clone(),
            _ => Vec::new(),
        };
        if let Some(Yaml::Map(info)) = pkg_info.get(&remove_suffix(&dp)) {
            for (k, v) in info {
                set(&mut merged, k, v.clone());
            }
        }
        // enrichGitHostedFlag
        if let Some(Yaml::Map(res)) = merged
            .iter()
            .rev()
            .find(|(k, _)| k == "resolution")
            .map(|(_, v)| v)
        {
            let res = Yaml::Map(res.clone());
            let rr = Some(&res);
            if js::prop(rr, "type").is_none() && js::nullish(js::prop(rr, "gitHosted")) {
                if let Some(t) = js::prop(rr, "tarball") {
                    if !matches!(t, Yaml::Null) {
                        let t = js::str(Some(t))
                            .ok_or_else(|| String::from("url.toLowerCase is not a function"))?;
                        if git_hosted_lower(t) {
                            let mut m = match res {
                                Yaml::Map(m) => m,
                                _ => unreachable!(),
                            };
                            set(&mut m, "gitHosted", Yaml::Bool(true));
                            set(&mut merged, "resolution", Yaml::Map(m));
                        }
                    }
                }
            }
        }
        out.push((dp.clone(), dp, Yaml::Map(merged)));
    }
    let imps = js::prop(r, "importers");
    let mut importers = Vec::new();
    if !js::nullish(imps) {
        for (id, from) in js::entries(imps.unwrap()) {
            importers.push(revert_project_snapshot(id, &from)?);
        }
    }
    Ok((out, importers))
}

fn set(m: &mut Vec<(String, Yaml)>, k: &str, v: Yaml) {
    match m.iter_mut().find(|(ok, _)| ok == k) {
        Some(slot) => slot.1 = v,
        None => m.push((k.to_string(), v)),
    }
}

/// revertProjectSnapshot: inline `{specifier, version}` back to separate
/// specifiers and references (the same in pnpm 8 and 10).
fn revert_project_snapshot(id: String, from: &Yaml) -> Result<Importer, String> {
    if matches!(from, Yaml::Null) {
        return Err(String::from(
            "Cannot read properties of null (reading 'dependencies')",
        ));
    }
    let mut specifiers: Vec<(String, Option<Yaml>)> = Vec::new();
    let mut fields = Vec::new();
    for (field, kind) in [
        ("dependencies", DepKind::Prod),
        ("devDependencies", DepKind::Dev),
        ("optionalDependencies", DepKind::Optional),
    ] {
        let block = js::prop(Some(from), field);
        if js::nullish(block) {
            continue;
        }
        let mut resolved = Vec::new();
        for (name, val) in js::entries(block.unwrap()) {
            if matches!(val, Yaml::Null) {
                return Err(String::from("Cannot destructure a null dependency"));
            }
            let spec = js::prop(Some(&val), "specifier").cloned();
            let version = js::prop(Some(&val), "version").cloned();
            let existing = specifiers
                .iter()
                .rev()
                .find(|(k, _)| *k == name)
                .and_then(|(_, v)| v.clone());
            if !js::nullish(existing.as_ref()) && !js::strict_eq(existing.as_ref(), spec.as_ref()) {
                return Err(format!(
                    "Project snapshot lists the same dependency more than once with conflicting versions: {name}"
                ));
            }
            specifiers.retain(|(k, _)| *k != name);
            specifiers.push((name.clone(), spec));
            resolved.push((name, version));
        }
        fields.push((kind, resolved));
    }
    Ok(Importer {
        id,
        specifiers,
        fields,
    })
}

// --- pnpm 8: lockfileVersion 5.x and 6.x ---------------------------------------

fn read_v5_v6(text: &str) -> Result<Model, ParseError> {
    let r = (|| -> Result<Model, Fail> {
        let broken = |m: String| {
            if is_diff(text) {
                Fail::Conflict
            } else {
                Fail::Broken(m)
            }
        };
        let root = yaml::parse(text, Flavor::Pnpm)
            .map_err(|e| broken(e.to_string()))?
            .root;
        let lf = convert_v5_v6(root).map_err(broken)?;
        let (major, ok) = version_ok(lf.version.as_ref(), &[5, 6])?;
        if !ok {
            return Err(Fail::Other(String::from(
                "pnpm-lock.yaml: lockfileVersion is not one pnpm reads (5.x, 6.x, 9.x)",
            )));
        }
        Ok(Model {
            major,
            v9: false,
            packages: lf.packages,
            importers: lf.importers,
        })
    })();
    match r {
        Ok(m) => Ok(m),
        Err(Fail::Broken(m)) => Err(err(format!("pnpm-lock.yaml is broken: {m}"))),
        Err(Fail::Other(m)) => Err(err(m)),
        Err(Fail::Conflict) => Err(conflict()),
    }
}

struct V8 {
    version: Option<Yaml>,
    packages: Vec<(String, String, Yaml)>,
    importers: Vec<Importer>,
}

/// convertFromLockfileFileMutable + revertFromInlineSpecifiersFormatIfNecessary.
fn convert_v5_v6(root: Yaml) -> Result<V8, String> {
    let mut lf: Vec<(String, Yaml)> = match root {
        Yaml::Map(m) => m,
        Yaml::Seq(_) => Vec::new(),
        _ => {
            return Err(String::from(
                "Cannot create property 'importers' on a non-object lockfile",
            ));
        }
    };
    if !lf.iter().any(|(k, _)| k == "importers") {
        let get = |lf: &Vec<(String, Yaml)>, k: &str| {
            lf.iter()
                .rev()
                .find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        let mut imp: Vec<(String, Yaml)> = Vec::new();
        let specs = get(&lf, "specifiers");
        imp.push((
            String::from("specifiers"),
            if js::nullish(specs.as_ref()) {
                Yaml::Map(Vec::new())
            } else {
                specs.unwrap()
            },
        ));
        for f in ["optionalDependencies", "dependencies", "devDependencies"] {
            if let Some(v) = get(&lf, f) {
                if !matches!(v, Yaml::Null) {
                    imp.push((f.to_string(), v));
                }
            }
        }
        lf.retain(|(k, _)| {
            !matches!(
                k.as_str(),
                "specifiers" | "optionalDependencies" | "dependencies" | "devDependencies"
            )
        });
        lf.push((
            String::from("importers"),
            Yaml::Map(alloc::vec![(String::from("."), Yaml::Map(imp))]),
        ));
    }
    let lfy = Yaml::Map(lf);
    let r = Some(&lfy);
    let lv = js::prop(r, "lockfileVersion");
    if js::nullish(lv) {
        return Err(String::from(
            "Cannot read properties of undefined (reading 'toString')",
        ));
    }
    let lv_s = js::string(lv);
    let inline =
        lv_s.starts_with("6.") || (js::str(lv).is_some() && lv_s.ends_with("-inlineSpecifiers"));
    let raw_packages = js::prop(r, "packages");
    let raw_importers = js::prop(r, "importers");
    if !inline {
        // 5.x: the importers keep separate specifiers
        let mut importers = Vec::new();
        if !js::nullish(raw_importers) {
            for (id, imp) in js::entries(raw_importers.unwrap()) {
                importers.push(v5_importer(id, &imp));
            }
        }
        let packages = if js::nullish(raw_packages) {
            Vec::new()
        } else {
            js::entries(raw_packages.unwrap())
                .into_iter()
                .map(|(k, v)| (k.clone(), k, v))
                .collect()
        };
        return Ok(V8 {
            version: lv.cloned(),
            packages,
            importers,
        });
    }
    let lv_str =
        js::str(lv).ok_or_else(|| String::from("lockfileVersion.replace is not a function"))?;
    let orig = lv_str.replacen("-inlineSpecifiers", "", 1);
    if js::number(&orig).is_nan() {
        return Err(format!(
            "Unable to revert lockfile from inline specifiers format. Invalid version parsed: {orig}"
        ));
    }
    if js::nullish(raw_importers) {
        return Err(String::from("Cannot convert undefined or null to object"));
    }
    let mut importers = Vec::new();
    for (id, imp) in js::entries(raw_importers.unwrap()) {
        importers.push(revert_project_snapshot(id, &imp)?);
    }
    let six = orig.starts_with("6.");
    let mut packages: Vec<(String, String, Yaml)> = Vec::new();
    if six {
        for imp in &mut importers {
            for (_, deps) in &mut imp.fields {
                for (_, r) in deps.iter_mut() {
                    let s = js::str(r.as_ref())
                        .ok_or_else(|| String::from("oldRef.startsWith is not a function"))?;
                    *r = Some(Yaml::Str(new_ref_to_old(s)));
                }
            }
        }
        let entries = if js::nullish(raw_packages) {
            Vec::new()
        } else {
            js::entries(raw_packages.unwrap())
        };
        let mut at: alloc::collections::BTreeMap<String, usize> =
            alloc::collections::BTreeMap::new();
        for (dp, snap) in entries {
            let mut m: Vec<(String, Yaml)> = match &snap {
                Yaml::Map(m) => m.clone(),
                Yaml::Null => Vec::new(),
                other => js::entries(other),
            };
            for f in ["dependencies", "optionalDependencies"] {
                if let Some(slot) = m.iter_mut().rev().find(|(k, _)| k == f) {
                    if !matches!(slot.1, Yaml::Null) {
                        let mut conv = Vec::new();
                        for (n, r) in js::entries(&slot.1) {
                            let s = js::str(Some(&r)).ok_or_else(|| {
                                String::from("oldRef.startsWith is not a function")
                            })?;
                            conv.push((n, Yaml::Str(new_ref_to_old(s))));
                        }
                        slot.1 = Yaml::Map(conv);
                    }
                }
            }
            let key = v6_to_v5(&dp);
            // Object.fromEntries: a repeated key keeps the last value
            match at.get(&key) {
                Some(&i) => {
                    packages[i].1 = dp;
                    packages[i].2 = Yaml::Map(m);
                }
                None => {
                    at.insert(key.clone(), packages.len());
                    packages.push((key, dp, Yaml::Map(m)));
                }
            }
        }
    } else if !js::nullish(raw_packages) {
        packages = js::entries(raw_packages.unwrap())
            .into_iter()
            .map(|(k, v)| (k.clone(), k, v))
            .collect();
    }
    let version = if lv_str.ends_with("-inlineSpecifiers") {
        Some(Yaml::Num(yaml::js_number(js::number(&orig))))
    } else {
        lv.cloned()
    };
    Ok(V8 {
        version,
        packages,
        importers,
    })
}

/// A 5.x importer: `specifiers` and reference maps as written.
fn v5_importer(id: String, imp: &Yaml) -> Importer {
    let i = Some(imp);
    let specs = js::prop(i, "specifiers");
    let specifiers = if js::nullish(specs) {
        Vec::new()
    } else {
        js::entries(specs.unwrap())
            .into_iter()
            .map(|(k, v)| (k, Some(v)))
            .collect()
    };
    let mut fields = Vec::new();
    for (field, kind) in [
        ("dependencies", DepKind::Prod),
        ("devDependencies", DepKind::Dev),
        ("optionalDependencies", DepKind::Optional),
    ] {
        let b = js::prop(i, field);
        if !js::nullish(b) {
            fields.push((
                kind,
                js::entries(b.unwrap())
                    .into_iter()
                    .map(|(k, v)| (k, Some(v)))
                    .collect(),
            ));
        }
    }
    Importer {
        id,
        specifiers,
        fields,
    }
}

// --- the model ------------------------------------------------------------------

fn build(m: Model) -> Result<Lockfile, ParseError> {
    let mut packages = Vec::new();
    for (dp, id, snap) in &m.packages {
        let row = if m.v9 {
            package_v9(dp, snap)
        } else {
            package_v8(dp, snap)
        };
        let (name, version, res) = row.map_err(err)?;
        let s = Some(snap);
        let resolved = resolved_of(&res);
        let r = Some(&res);
        let integrity = if js::nullish(js::prop(r, "integrity")) {
            None
        } else {
            Some(js::string(js::prop(r, "integrity")))
        };
        packages.push(Package {
            id: id.clone(),
            name,
            version,
            resolved: if resolved.is_empty() {
                None
            } else {
                Some(resolved)
            },
            integrity,
            dev: matches!(js::prop(s, "dev"), Some(Yaml::Bool(true))),
            optional: matches!(js::prop(s, "optional"), Some(Yaml::Bool(true))),
            install_script: matches!(js::prop(s, "requiresBuild"), Some(Yaml::Bool(true))),
            ..Package::default()
        });
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));
    let mut declared = Vec::new();
    for imp in &m.importers {
        let from = if imp.id == "." {
            String::new()
        } else {
            imp.id.clone()
        };
        for (kind, deps) in &imp.fields {
            for (name, r) in deps {
                let Some(spec) = js::str(imp.specifier(name)) else {
                    continue;
                };
                let resolved_id = js::str(r.as_ref()).and_then(|r| {
                    let dp = if m.v9 {
                        ref_to_relative_v9(r, name)
                    } else {
                        ref_to_relative_v8(r, name)
                    };
                    let dp = dp.unwrap_or_else(|| String::from("null"));
                    m.packages
                        .iter()
                        .rev()
                        .find(|(k, _, _)| *k == dp)
                        .map(|(_, id, _)| id.clone())
                });
                declared.push(Declared {
                    from: from.clone(),
                    name: name.clone(),
                    spec: spec.to_string(),
                    kind: *kind,
                    resolved_id,
                });
            }
        }
    }
    Ok(Lockfile {
        format: Format::Pnpm,
        schema: m.major as u32,
        packages,
        declared,
        records_direct: true,
        records_install_scripts: false,
        records_integrity: true,
        hazards: Vec::new(),
        notes: Vec::new(),
    })
}

/// `{...resolution}` as an owned map (non-objects spread to their indices).
fn spread(v: Option<&Yaml>) -> Vec<(String, Yaml)> {
    match v {
        Some(Yaml::Map(m)) => m.clone(),
        Some(other @ (Yaml::Seq(_) | Yaml::Str(_))) => js::entries(other),
        _ => Vec::new(),
    }
}

/// The oracle's resolvedOf: what pnpm fetches.
fn resolved_of(res: &Yaml) -> String {
    let r = Some(res);
    let ty = js::prop(r, "type");
    let or_empty = |v: Option<&Yaml>| {
        if js::nullish(v) {
            String::new()
        } else {
            js::string(v)
        }
    };
    if js::str(ty) == Some("git") {
        let repo = or_empty(js::prop(r, "repo"));
        let b = repo.as_bytes();
        let has = b.len() >= 4 && &b[..3] == b"git" && matches!(b[3], b'+' | b':' | b'@');
        let repo = if has { repo } else { format!("git+{repo}") };
        return format!("{repo}#{}", or_empty(js::prop(r, "commit")));
    }
    if js::str(ty) == Some("directory") {
        return format!("file:{}", or_empty(js::prop(r, "directory")));
    }
    if !js::nullish(ty) {
        return String::new();
    }
    or_empty(js::prop(r, "tarball"))
}

type Row = (String, String, Yaml);

/// `tarball?.startsWith(p)`: `None` for nullish, an error for a non-string.
fn starts_with(t: Option<&Yaml>, p: &str) -> Result<bool, String> {
    if js::nullish(t) {
        return Ok(false);
    }
    match js::str(t) {
        Some(s) => Ok(s.starts_with(p)),
        None => Err(String::from(
            "resolution.tarball.startsWith is not a function",
        )),
    }
}

/// pnpm 10's nameVerFromPkgSnapshot + pkgSnapshotToResolution.
fn package_v9(dp: &str, snap: &Yaml) -> Result<Row, String> {
    let s = Some(snap);
    let parsed = dp_parse_v9(dp);
    let name = parsed.name.clone();
    let version: Option<Yaml> = match js::prop(s, "version") {
        Some(v) if !matches!(v, Yaml::Null) => Some(v.clone()),
        _ => parsed.version.clone().map(Yaml::Str),
    };
    // assertRegistryShapedResolution
    if parsed.name.is_some()
        && parsed.version.is_some()
        && parsed.non_semver.is_none()
        && !registry_shaped(js::prop(s, "resolution"))
    {
        return Err(format!(
            "Cannot use the lockfile entry of \"{dp}\": its registry-style dependency path is backed by a non-registry resolution (pnpm 10 refuses it)"
        ));
    }
    let res = js::prop(s, "resolution");
    if js::nullish(res) {
        return Err(format!(
            "{dp}: Cannot read properties of undefined (reading 'type')"
        ));
    }
    let ty = js::prop(res, "type");
    let tarball = js::prop(res, "tarball");
    // A registry tarball without integrity (pnpm 10's
    // MISSING_TARBALL_INTEGRITY at fetch time) is still listed, with the
    // tarball it would fetch; the integrity-missing signal reports it.
    if js::truthy(ty)
        || starts_with(tarball, "file:")?
        || matches!(js::prop(res, "gitHosted"), Some(Yaml::Bool(true)))
    {
        return Ok((
            name.unwrap_or_default(),
            version_string(version.as_ref()),
            res.unwrap().clone(),
        ));
    }
    let url = if !js::truthy(tarball) {
        let (Some(n), true) = (
            name.as_deref().filter(|n| !n.is_empty()),
            js::truthy(version.as_ref()),
        ) else {
            return Err(format!(
                "Couldn't get tarball URL from dependency path {dp}"
            ));
        };
        npm_tarball_url(n, version.as_ref().unwrap())?
    } else {
        join_url(&js::string(tarball))?
    };
    let mut out = spread(res);
    set(&mut out, "tarball", Yaml::Str(url));
    Ok((
        name.unwrap_or_default(),
        version_string(version.as_ref()),
        Yaml::Map(out),
    ))
}

/// pnpm 8's nameVerFromPkgSnapshot + pkgSnapshotToResolution.
fn package_v8(dp: &str, snap: &Yaml) -> Result<Row, String> {
    if matches!(snap, Yaml::Null) {
        return Err(format!(
            "{dp}: Cannot read properties of null (reading 'name')"
        ));
    }
    let s = Some(snap);
    let sname = js::prop(s, "name");
    let (name, version): (Option<Yaml>, Option<Yaml>) = if js::truthy(sname) {
        (sname.cloned(), js::prop(s, "version").cloned())
    } else {
        let p = dp_parse_v8(dp)?;
        (p.name.map(Yaml::Str), p.version.map(Yaml::Str))
    };
    let name_s = if js::nullish(name.as_ref()) {
        String::new()
    } else {
        js::string(name.as_ref())
    };
    let res = js::prop(s, "resolution");
    if js::nullish(res) {
        return Err(format!(
            "{dp}: Cannot read properties of undefined (reading 'type')"
        ));
    }
    let tarball = js::prop(res, "tarball");
    let keep = js::truthy(js::prop(res, "type")) || starts_with(tarball, "file:")? || {
        let t = if js::nullish(tarball) {
            ""
        } else {
            js::str(tarball).ok_or_else(|| String::from("url.startsWith is not a function"))?
        };
        git_hosted_lower_case_sensitive(t)
    };
    if keep {
        return Ok((
            name_s,
            version_string(version.as_ref()),
            res.unwrap().clone(),
        ));
    }
    if !js::nullish(name.as_ref()) && js::str(name.as_ref()).is_none() {
        return Err(String::from("name.startsWith is not a function"));
    }
    let url = if !js::truthy(tarball) {
        let p = dp_parse_v8(dp)?;
        match (p.name.filter(|n| !n.is_empty()), p.version) {
            (Some(n), Some(v)) => npm_tarball_url(&n, &Yaml::Str(v))?,
            _ => {
                return Err(format!(
                    "Couldn't get tarball URL from dependency path {dp}"
                ));
            }
        }
    } else {
        join_url(&js::string(tarball))?
    };
    let mut out = spread(res);
    set(&mut out, "tarball", Yaml::Str(url));
    Ok((name_s, version_string(version.as_ref()), Yaml::Map(out)))
}

fn version_string(v: Option<&Yaml>) -> String {
    if js::nullish(v) {
        String::new()
    } else {
        js::string(v)
    }
}

/// `new URL(tarball, registry).toString()`
fn join_url(t: &str) -> Result<String, String> {
    urlguard::Url::parse_with_base(t, REGISTRY)
        .map(|u| u.href())
        .map_err(|_| format!("Invalid URL: {t}"))
}

/// get-npm-tarball-url 2.1.0.
fn npm_tarball_url(name: &str, version: &Yaml) -> Result<String, String> {
    let scopeless = if !name.starts_with('@') {
        String::from(name)
    } else {
        name.split('/')
            .nth(1)
            .map(String::from)
            .unwrap_or_else(|| String::from("undefined"))
    };
    let v = match version {
        Yaml::Str(s) => match s.find('+') {
            Some(i) => String::from(&s[..i]),
            None => s.clone(),
        },
        // arrays have indexOf but not substring
        Yaml::Seq(items) if !items.iter().any(|i| matches!(i, Yaml::Str(s) if s == "+")) => {
            js::string(Some(version))
        }
        _ => return Err(String::from("version.indexOf is not a function")),
    };
    Ok(format!("{REGISTRY}{name}/-/{scopeless}-{v}.tgz"))
}

/// assertRegistryShapedResolution's lowercase test.
fn git_hosted_lower(url: &str) -> bool {
    let l = url.to_lowercase();
    (l.starts_with("https://codeload.github.com/")
        || l.starts_with("https://bitbucket.org/")
        || l.starts_with("https://gitlab.com/"))
        && l.contains("tar.gz")
}

/// pnpm 8's isGitHostedPkgUrl.
fn git_hosted_lower_case_sensitive(url: &str) -> bool {
    git_hosted_prefix(url) && url.contains("tar.gz")
}

/// pkgSnapshotToResolution's own isGitHostedTarballUrl (pnpm 10).
fn git_hosted_prefix(url: &str) -> bool {
    url.starts_with("https://codeload.github.com/")
        || url.starts_with("https://bitbucket.org/")
        || url.starts_with("https://gitlab.com/")
}

/// isRegistryShapedResolution (pnpm 10).
fn registry_shaped(res: Option<&Yaml>) -> bool {
    if js::nullish(res) {
        return true;
    }
    if !js::is_object(res) {
        return false;
    }
    let ty = js::prop(res, "type");
    if js::str(ty) == Some("variations") {
        return match js::prop(res, "variants") {
            Some(Yaml::Seq(vs)) => vs
                .iter()
                .all(|v| registry_shaped(js::prop(Some(v), "resolution"))),
            _ => false,
        };
    }
    if !js::nullish(ty) {
        return false;
    }
    let gh = js::prop(res, "gitHosted");
    if !js::nullish(gh) && !matches!(gh, Some(Yaml::Bool(false))) {
        return false;
    }
    if let Some(t) = js::str(js::prop(res, "tarball")) {
        if !t.is_empty() {
            let b = t.as_bytes();
            let scheme = b[0].is_ascii_alphabetic() && {
                let mut i = 1;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'.' | b'-'))
                {
                    i += 1;
                }
                i < b.len() && b[i] == b':'
            };
            if scheme {
                let l = t.to_ascii_lowercase();
                if !(l.starts_with("http://") || l.starts_with("https://")) {
                    return false;
                }
                if git_hosted_lower(t) {
                    return false;
                }
            } else if t.starts_with('/') || t.starts_with('\\') {
                return false;
            }
        }
    }
    true
}

// --- dependency-path ---------------------------------------------------------------

/// UTF-16 view: pnpm's string indices count UTF-16 units.
struct U16 {
    u: Vec<u16>,
}

impl U16 {
    fn new(s: &str) -> U16 {
        U16 {
            u: s.encode_utf16().collect(),
        }
    }
    fn len(&self) -> usize {
        self.u.len()
    }
    fn index_of(&self, pat: &str, from: usize) -> Option<usize> {
        let p: Vec<u16> = pat.encode_utf16().collect();
        if p.is_empty() {
            return Some(from.min(self.len()));
        }
        (from..self.len()).find(|&i| self.u[i..].starts_with(&p))
    }
    fn last_index_of(&self, pat: u16, from: usize) -> Option<usize> {
        if self.u.is_empty() {
            return None;
        }
        let start = from.min(self.len() - 1);
        (0..=start).rev().find(|&i| self.u[i] == pat)
    }
    fn sub(&self, a: usize, b: usize) -> String {
        let (a, b) = (a.min(self.len()), b.min(self.len()));
        let (a, b) = if a > b { (b, a) } else { (a, b) };
        String::from_utf16_lossy(&self.u[a..b])
    }
    fn from(&self, a: usize) -> String {
        self.sub(a, self.len())
    }
}

const LP: u16 = b'(' as u16;
const RP: u16 = b')' as u16;

/// pnpm 10 indexOfDepPathSuffix: (peersIndex, patchHashIndex).
fn index_of_suffix(s: &U16) -> (Option<usize>, Option<usize>) {
    if s.u.last() != Some(&RP) {
        return (None, None);
    }
    let mut open = 1i64;
    let mut i = s.len() as isize - 2;
    while i >= 0 {
        let c = s.u[i as usize];
        if c == LP {
            open -= 1;
        } else if c == RP {
            open += 1;
        } else if open == 0 {
            let at = i as usize + 1;
            if s.from(at).starts_with("(patch_hash=") {
                return (s.index_of("(", at + 1), Some(at));
            }
            return (Some(at), None);
        }
        i -= 1;
    }
    (None, None)
}

/// pnpm 10 removeSuffix.
fn remove_suffix(dp: &str) -> String {
    let s = U16::new(dp);
    match index_of_suffix(&s) {
        (_, Some(p)) => s.sub(0, p),
        (Some(p), None) => s.sub(0, p),
        _ => String::from(dp),
    }
}

struct Parsed {
    name: Option<String>,
    version: Option<String>,
    non_semver: Option<String>,
}

/// pnpm 10 dependency-path parse.
fn dp_parse_v9(dp: &str) -> Parsed {
    let none = Parsed {
        name: None,
        version: None,
        non_semver: None,
    };
    let s = U16::new(dp);
    let Some(sep) = s.index_of("@", 1) else {
        return none;
    };
    let name = s.sub(0, sep);
    let v = U16::new(&s.from(sep + 1));
    if v.len() == 0 {
        return none;
    }
    let version = match index_of_suffix(&v) {
        (None, None) => v.from(0),
        (None, Some(ph)) => v.sub(0, ph),
        (Some(pi), None) => v.sub(0, pi),
        (Some(_), Some(ph)) => v.sub(0, ph),
    };
    if js::semver_valid(&version) {
        Parsed {
            name: Some(name),
            version: Some(version),
            non_semver: None,
        }
    } else {
        Parsed {
            name: Some(name),
            version: None,
            non_semver: Some(version),
        }
    }
}

/// pnpm 8 dependency-path parse (throws for an invalid relative path).
fn dp_parse_v8(dp: &str) -> Result<Parsed, String> {
    let is_absolute = !dp.starts_with('/');
    let mut parts: Vec<String> = dp.split('/').map(String::from).collect();
    if !is_absolute {
        parts.remove(0);
    }
    if is_absolute && !parts.is_empty() {
        parts.remove(0); // host
    }
    let none = Parsed {
        name: None,
        version: None,
        non_semver: None,
    };
    if parts.is_empty() {
        return Ok(none);
    }
    let first = parts.remove(0);
    let name = if first.starts_with('@') {
        let second = if parts.is_empty() {
            String::from("undefined")
        } else {
            parts.remove(0)
        };
        format!("{first}/{second}")
    } else {
        first
    };
    let mut version = parts.join("/");
    if !version.is_empty() {
        if version.contains('(') && version.ends_with(')') {
            if let Some(i) = version.find('(') {
                version.truncate(i);
            }
        } else if let Some(i) = version.find('_') {
            version.truncate(i);
        }
        if js::semver_valid(&version) {
            return Ok(Parsed {
                name: Some(name),
                version: Some(version),
                non_semver: None,
            });
        }
    }
    if !is_absolute {
        return Err(format!("{dp} is an invalid relative dependency path"));
    }
    Ok(none)
}

/// pnpm 10 refToRelative.
fn ref_to_relative_v9(r: &str, name: &str) -> Option<String> {
    if r.starts_with("link:") {
        return None;
    }
    if r.starts_with('@') {
        return Some(String::from(r));
    }
    let Some(at) = r.find('@') else {
        return Some(format!("{name}@{r}"));
    };
    let colon = r.find(':');
    let bracket = r.find('(');
    if colon.is_none_or(|c| at < c) && bracket.is_none_or(|b| at < b) {
        return Some(String::from(r));
    }
    Some(format!("{name}@{r}"))
}

/// pnpm 8 refToRelative.
fn ref_to_relative_v8(r: &str, name: &str) -> Option<String> {
    if r.starts_with("link:") {
        return None;
    }
    if r.starts_with("file:") {
        return Some(String::from(r));
    }
    let s = U16::new(r);
    let no_slash_before_paren = match s.index_of("(", 0) {
        Some(p) => s.last_index_of(b'/' as u16, p).is_none(),
        None => false,
    };
    if !r.contains('/') || no_slash_before_paren {
        return Some(format!("/{name}/{r}"));
    }
    Some(String::from(r))
}

/// pnpm 8 indexOfPeersSuffix.
fn index_of_peers_suffix_v8(s: &U16) -> isize {
    if s.u.last() != Some(&RP) {
        return -1;
    }
    let mut open = 1i64;
    let mut i = s.len() as isize - 2;
    while i >= 0 {
        let c = s.u[i as usize];
        if c == LP {
            open -= 1;
        } else if c == RP {
            open += 1;
        } else if open == 0 {
            return i + 1;
        }
        i -= 1;
    }
    -1
}

/// convertLockfileV6DepPathToV5DepPath.
fn v6_to_v5(dp: &str) -> String {
    let s = U16::new(dp);
    if s.index_of("@", 2).is_none() || dp.starts_with("file:") {
        return String::from(dp);
    }
    let from = match s.index_of("/@", 0) {
        Some(i) => i + 2,
        None => 1,
    };
    let index: isize = s.index_of("@", from).map(|i| i as isize).unwrap_or(-1);
    if dp.contains('(') && index > index_of_peers_suffix_v8(&s) {
        return String::from(dp);
    }
    // JavaScript substring clamps negative indices to 0
    let cut = index.max(0) as usize;
    format!("{}/{}", s.sub(0, cut), s.from((index + 1).max(0) as usize))
}

/// convertNewRefToOldRef.
fn new_ref_to_old(r: &str) -> String {
    if r.starts_with("link:") || r.starts_with("file:") {
        return String::from(r);
    }
    if r.contains('@') {
        return v6_to_v5(r);
    }
    String::from(r)
}
