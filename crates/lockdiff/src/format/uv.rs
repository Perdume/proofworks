//! uv `uv.lock` (schema `version = 1`), read the way uv 0.11 reads it
//! (`uv_resolver::lock`: `LockWire`, `PackageWire::unwire`, `Lock::new`).
//!
//! * `version` must be 1 (uv refuses other schema versions).
//! * Each `[[package]]` is identified by name, version and source
//!   (`registry`, `git`, `url`, `path`, `directory`, `editable`, `virtual`);
//!   a second package with the same three is an error.
//! * A registry package must have a version, and every wheel's file name must
//!   carry that version (with or without its local label), as uv checks.
//! * Dependency edges may omit version and source when the name has a single
//!   package; otherwise an edge without a source is an error, and so is an
//!   edge to a package that is not in the file.
//!
//! The project's own packages are the workspace members (`[manifest]
//! members`, or the package at `.` when there is no manifest); their
//! `dependencies`, `optional-dependencies` and `dependency-groups` are the
//! direct dependencies, with the ranges from `[package.metadata]`. A package
//! is *dev* when only dependency groups reach it and *optional* when only
//! extras do (what `uv export --no-default-groups` without and with
//! `--all-extras` leaves out).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::python::{Ctx, builds_from_source, canonical_name, err, is_wheel, toml, url_file_name};
use crate::{Artifact, Declared, DepKind, Format, Lockfile, Package, ParseError, Source};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Src {
    kind: &'static str,
    value: String,
    subdirectory: Option<String>,
}

impl Src {
    fn text(&self) -> String {
        match &self.subdirectory {
            Some(s) => format!("{}={} (subdirectory {s})", self.kind, self.value),
            None => format!("{}={}", self.kind, self.value),
        }
    }
    fn is_source_tree(&self) -> bool {
        matches!(self.kind, "directory" | "editable" | "virtual")
    }
}

fn source(c: &Ctx) -> Result<Src, ParseError> {
    let Some(s) = c.table_opt("source")? else {
        return Err(err(format!("{}.source: missing", c.path)));
    };
    for kind in [
        "registry",
        "git",
        "url",
        "path",
        "directory",
        "editable",
        "virtual",
    ] {
        if let Some(v) = s.str_opt(kind)? {
            if kind == "git" && urlguard::Url::parse(v).is_err() {
                return Err(err(format!("{}: invalid git source URL `{v}`", s.path)));
            }
            return Ok(Src {
                kind,
                value: v.to_string(),
                subdirectory: s.str_opt("subdirectory")?.map(ToString::to_string),
            });
        }
    }
    Err(err(format!("{}: unknown source kind", s.path)))
}

struct Dep {
    name: String,
    version: Option<String>,
    source: Option<Src>,
    extras: Vec<String>,
}

fn deps(list: Vec<Ctx>) -> Result<Vec<Dep>, ParseError> {
    let mut out = Vec::with_capacity(list.len());
    for d in list {
        out.push(Dep {
            name: canonical_name(d.str("name")?),
            version: d.str_opt("version")?.map(ToString::to_string),
            source: match d.get("source") {
                Some(_) => Some(source(&d)?),
                None => None,
            },
            extras: d
                .strings("extra")?
                .iter()
                .map(|e| canonical_name(e))
                .collect(),
        });
    }
    Ok(out)
}

/// `name -> [Dep]` tables (`optional-dependencies`, `dev-dependencies`).
fn dep_map(c: &Ctx, keys: &[&str]) -> Result<Vec<(String, Vec<Dep>)>, ParseError> {
    for key in keys {
        if let Some(t) = c.table_opt(key)? {
            let mut out = Vec::new();
            for (k, _) in t.table.iter() {
                out.push((canonical_name(k), deps(t.tables(k)?)?));
            }
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

struct Entry {
    name: String,
    version: Option<String>,
    source: Src,
    files: Vec<Artifact>,
    deps: Vec<Dep>,
    optional: Vec<(String, Vec<Dep>)>,
    groups: Vec<(String, Vec<Dep>)>,
    /// requires-dist and requires-dev: name -> specifiers
    ranges: BTreeMap<String, Vec<String>>,
}

fn artifact(c: &Ctx, sdist: bool) -> Result<Artifact, ParseError> {
    let url = c.str_opt("url")?;
    let path = c.str_opt("path")?;
    let filename = c.str_opt("filename")?;
    let name = match (filename, url, path) {
        (Some(f), _, _) => f.to_string(),
        (None, Some(u), _) => url_file_name(u),
        (None, None, Some(p)) => url_file_name(p),
        (None, None, None) if sdist => String::from("sdist"),
        _ => {
            return Err(err(format!(
                "{}: a wheel needs url, path or filename",
                c.path
            )));
        }
    };
    Ok(Artifact {
        name,
        url: url.map(ToString::to_string),
        hash: c.str_opt("hash")?.map(ToString::to_string),
    })
}

fn requirements(
    c: &Ctx,
    key: &str,
    ranges: &mut BTreeMap<String, Vec<String>>,
) -> Result<(), ParseError> {
    for r in c.tables(key)? {
        let name = canonical_name(r.str("name")?);
        let spec = r.str_opt("specifier")?.unwrap_or("").to_string();
        ranges.entry(name).or_default().push(spec);
    }
    Ok(())
}

/// Read a `uv.lock`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let doc = toml(bytes)?;
    let root = Ctx::new(&doc, "");
    let version = match root.int_opt("version")? {
        Some(1) => 1,
        Some(v) => {
            return Err(err(format!(
                "unsupported uv.lock schema version (v{v}); uv reads only v1"
            )));
        }
        None => return Err(err("version: missing")),
    };
    let members: BTreeSet<String> = match root.table_opt("manifest")? {
        Some(m) => m
            .strings("members")?
            .iter()
            .map(|s| canonical_name(s))
            .collect(),
        None => BTreeSet::new(),
    };

    let mut entries: Vec<Entry> = Vec::new();
    let tables = {
        let mut t = root.tables("package")?;
        if t.is_empty() {
            t = root.tables("distribution")?;
        }
        t
    };
    for p in tables {
        let name = canonical_name(p.str("name")?);
        let version = p.str_opt("version")?.map(ToString::to_string);
        let src = source(&p)?;
        if src.kind == "registry" && version.is_none() {
            return Err(err(format!(
                "package `{name}` from a registry has no version"
            )));
        }
        let mut files = Vec::new();
        if let Some(s) = p.table_opt("sdist")? {
            files.push(artifact(&s, true)?);
        }
        for w in p.tables("wheels")? {
            let a = artifact(&w, false)?;
            if let (Some(v), Some((_, wv))) = (&version, super::python_file_name(&a.name)) {
                let same = match (verdiff::pep440::parse(v), verdiff::pep440::parse(&wv)) {
                    (Some(x), Some(y)) => {
                        verdiff::pep440::compare(&x, &y) == core::cmp::Ordering::Equal
                            || verdiff::pep440::compare(&x, &y.public())
                                == core::cmp::Ordering::Equal
                    }
                    _ => *v == wv,
                };
                if !same {
                    return Err(err(format!(
                        "package `{name}` {v} has a wheel for version {wv}: {}",
                        a.name
                    )));
                }
            }
            files.push(a);
        }
        let mut ranges = BTreeMap::new();
        if let Some(m) = p.table_opt("metadata")? {
            requirements(&m, "requires-dist", &mut ranges)?;
            let dev = match m.table_opt("requires-dev")? {
                Some(t) => Some(t),
                None => m.table_opt("dependency-groups")?,
            };
            if let Some(t) = dev {
                for (k, _) in t.table.iter() {
                    requirements(&t, k, &mut ranges)?;
                }
            }
        }
        entries.push(Entry {
            name,
            version,
            source: src,
            files,
            deps: deps(p.tables("dependencies")?)?,
            optional: dep_map(&p, &["optional-dependencies"])?,
            groups: dep_map(&p, &["dev-dependencies", "dependency-groups"])?,
            ranges,
        });
    }

    // ids, duplicate check, the unambiguous names
    let mut by_key: BTreeMap<(String, Option<String>, Src), usize> = BTreeMap::new();
    let mut per_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if by_key
            .insert((e.name.clone(), e.version.clone(), e.source.clone()), i)
            .is_some()
        {
            return Err(err(format!(
                "found duplicate package `{}=={}` @ {}",
                e.name,
                e.version.as_deref().unwrap_or(""),
                e.source.text()
            )));
        }
        per_name.entry(e.name.as_str()).or_default().push(i);
    }
    let resolve = |d: &Dep| -> Result<usize, ParseError> {
        let only = per_name
            .get(d.name.as_str())
            .filter(|v| v.len() == 1)
            .map(|v| v[0]);
        let src = match &d.source {
            Some(s) => s.clone(),
            None => match only {
                Some(i) => entries[i].source.clone(),
                None => {
                    return Err(err(format!(
                        "dependency `{}` has no source and the name is ambiguous",
                        d.name
                    )));
                }
            },
        };
        let version = match &d.version {
            Some(v) => Some(v.clone()),
            None => match only {
                Some(i) => entries[i].version.clone(),
                None if src.is_source_tree() => None,
                None => {
                    return Err(err(format!(
                        "dependency `{}` has no version and the name is ambiguous",
                        d.name
                    )));
                }
            },
        };
        by_key
            .get(&(d.name.clone(), version.clone(), src))
            .copied()
            .ok_or_else(|| {
                err(format!(
                    "dependency `{}=={}` is not a package of the lockfile",
                    d.name,
                    version.as_deref().unwrap_or("")
                ))
            })
    };

    let is_member = |e: &Entry| {
        if members.is_empty() {
            e.source.is_source_tree() && (e.source.value == "." || e.source.value.is_empty())
        } else {
            members.contains(&e.name) && e.source.is_source_tree()
        }
    };

    // resolve every edge (also validates them): (entry index, extras)
    type Resolved = Vec<(usize, Vec<String>)>;
    struct Edges {
        deps: Resolved,
        optional: Vec<(String, Resolved)>,
        groups: Vec<(String, Resolved)>,
    }
    let mut edges: Vec<Edges> = Vec::with_capacity(entries.len());
    for e in &entries {
        let one = |list: &[Dep]| -> Result<Resolved, ParseError> {
            let mut out = Vec::new();
            for d in list {
                out.push((resolve(d)?, d.extras.clone()));
            }
            Ok(out)
        };
        let mut optional = Vec::new();
        for (k, list) in &e.optional {
            optional.push((k.clone(), one(list)?));
        }
        let mut groups = Vec::new();
        for (k, list) in &e.groups {
            groups.push((k.clone(), one(list)?));
        }
        edges.push(Edges {
            deps: one(&e.deps)?,
            optional,
            groups,
        });
    }

    // reachability: prod, prod + extras, everything
    let reach = |starts: Resolved| -> Vec<bool> {
        let mut seen: BTreeSet<(usize, String)> = BTreeSet::new();
        let mut hit = alloc::vec![false; entries.len()];
        let mut stack: Resolved = starts;
        while let Some((i, extras)) = stack.pop() {
            let fresh_pkg = !hit[i];
            hit[i] = true;
            if fresh_pkg {
                stack.extend(edges[i].deps.iter().cloned());
            }
            for x in extras {
                if !seen.insert((i, x.clone())) {
                    continue;
                }
                for (k, list) in &edges[i].optional {
                    if *k == x {
                        stack.extend(list.iter().cloned());
                    }
                }
            }
        }
        hit
    };
    let mut prod = Vec::new();
    let mut extra = Vec::new();
    let mut all = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if !is_member(e) {
            continue;
        }
        prod.push((i, Vec::new()));
        for (k, _) in &edges[i].optional {
            extra.push((i, alloc::vec![k.clone()]));
        }
        for (_, list) in &edges[i].groups {
            all.extend(list.iter().cloned());
        }
    }
    let p_set = reach(prod.clone());
    let mut pe = prod.clone();
    pe.extend(extra.iter().cloned());
    let e_set = reach(pe.clone());
    pe.extend(all);
    let a_set = reach(pe);

    let mut count: BTreeMap<(&str, Option<&str>), usize> = BTreeMap::new();
    for e in &entries {
        *count.entry((&e.name, e.version.as_deref())).or_default() += 1;
    }
    let ids: Vec<String> = entries
        .iter()
        .map(|e| {
            let base = match &e.version {
                Some(v) => format!("{}@{v}", e.name),
                None => e.name.clone(),
            };
            if count[&(e.name.as_str(), e.version.as_deref())] > 1 {
                format!("{base} ({})", e.source.text())
            } else {
                base
            }
        })
        .collect();

    let mut packages = Vec::with_capacity(entries.len());
    let mut declared = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let member = is_member(e);
        let (origin, resolved) = match e.source.kind {
            "registry" => {
                let local = !e.source.value.contains("://");
                (
                    if local {
                        Source::Local
                    } else {
                        Source::Registry
                    },
                    Some(e.source.value.clone()),
                )
            }
            "git" => (Source::Git, Some(e.source.value.clone())),
            "url" => (Source::Tarball, Some(e.source.value.clone())),
            _ if member => (Source::Local, None),
            _ => (Source::Local, Some(e.source.value.clone())),
        };
        let install_script = match e.source.kind {
            "registry" => builds_from_source(&e.files),
            "url" => !is_wheel(&url_file_name(&e.source.value)),
            "path" => !is_wheel(&e.source.value),
            "virtual" => false,
            _ => !member,
        };
        let reached = p_set[i] || e_set[i] || a_set[i];
        // a virtual member (`[tool.uv] package = false`, a workspace root
        // without a project) installs nothing: like npm's root it only
        // declares dependencies
        if e.source.kind != "virtual" {
            packages.push(Package {
                id: ids[i].clone(),
                name: e.name.clone(),
                version: e.version.clone().unwrap_or_default(),
                resolved,
                integrity: None,
                dev: reached && !member && !e_set[i],
                optional: reached && !member && e_set[i] && !p_set[i],
                install_script,
                origin: Some(origin),
                files: e.files.clone(),
                ..Package::default()
            });
        }
        if member {
            let spec = |name: &str| -> String {
                match e.ranges.get(name) {
                    Some(v) if v.len() == 1 => v[0].clone(),
                    _ => String::new(),
                }
            };
            let mut push = |j: usize, kind: DepKind| {
                declared.push(Declared {
                    from: ids[i].clone(),
                    name: entries[j].name.clone(),
                    spec: spec(&entries[j].name),
                    kind,
                    resolved_id: Some(ids[j].clone()),
                });
            };
            for (j, _) in &edges[i].deps {
                push(*j, DepKind::Prod);
            }
            for (_, list) in &edges[i].optional {
                for (j, _) in list {
                    push(*j, DepKind::Optional);
                }
            }
            for (_, list) in &edges[i].groups {
                for (j, _) in list {
                    push(*j, DepKind::Dev);
                }
            }
        }
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Lockfile {
        format: Format::Uv,
        schema: version,
        packages,
        declared,
        records_direct: true,
        records_install_scripts: true,
        hazards: Vec::new(),
        notes: Vec::new(),
    })
}
