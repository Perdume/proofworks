//! Cargo `Cargo.lock`, read the way Cargo 1.97 reads it
//! (`cargo::core::resolver::encode::into_resolve` and the
//! `cargo-util-schemas` lockfile types).
//!
//! * `version = 3` and `4` are read; any other number is refused, as Cargo
//!   refuses it. No `version` key is the old encoding, "v1" until an inline
//!   `checksum` or a dependency without version or source shows it is "v2".
//! * Each `[[package]]` (and the very old `[root]` table) is one package;
//!   `name`, `version` and `source` identify it, and a second entry with the
//!   same three is an error. `source` must be `registry+`, `sparse+`, `git+`
//!   or `path+` and a URL.
//! * Dependencies are `"name"`, `"name version"` or `"name version (source)"`,
//!   looked up as Cargo does: by name, then version (a missing version needs
//!   the name to be unique), then source (a missing source takes the only
//!   path package, else the only package). An edge Cargo cannot resolve is
//!   dropped, as Cargo drops it.
//! * Checksums come from `checksum` or, in v1, from `[metadata]`
//!   `"checksum name version (source)" = "<hex>"` (`<none>` is none). When a
//!   v2+ file also has `[metadata]` checksums, Cargo discards every checksum
//!   (it suspects a bad merge) and so does this reader.
//!
//! What Cargo would also consult and a lockfile alone does not hold: the
//! workspace's manifests. A package without `source` is a workspace member or
//! a path dependency (Cargo matches it against the manifests and forgets it if
//! no manifest has it); every such package is kept here, and the dependencies
//! of these local packages are the project's direct dependencies.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::python::{Ctx, err, toml};
use crate::{Declared, DepKind, Format, Lockfile, Package, ParseError, Source};

/// A `source` value: its kind and the part Cargo compares (the URL without
/// the `#revision` a git source carries).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SourceId {
    kind: &'static str,
    url: String,
}

fn source_id(s: &str) -> Result<SourceId, ParseError> {
    let Some((kind, url)) = s.split_once('+') else {
        return Err(err(format!("invalid source `{s}`")));
    };
    let kind = match kind {
        "registry" => "registry",
        "sparse" => "sparse",
        "git" => "git",
        "path" => "path",
        other => return Err(err(format!("unsupported source protocol: {other}"))),
    };
    // Cargo parses the URL (the whole `sparse+https://…` for sparse); an
    // unparsable one is an error
    let to_parse = if kind == "sparse" { s } else { url };
    if urlguard::Url::parse(to_parse).is_err() || !to_parse.contains(':') {
        return Err(err(format!("invalid url `{url}`")));
    }
    // SourceId equality ignores the precise git revision after `#`
    let key = match kind {
        "git" => url.split('#').next().unwrap_or(url).to_string(),
        _ => url.to_string(),
    };
    Ok(SourceId { kind, url: key })
}

/// `name[ version][ (source)]`
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EncId {
    name: String,
    version: Option<String>,
    source: Option<SourceId>,
}

fn enc_id(s: &str) -> Result<EncId, ParseError> {
    let mut it = s.splitn(3, ' ');
    let name = it.next().unwrap_or("").to_string();
    let version = it.next().map(ToString::to_string);
    let source = match it.next() {
        Some(src) => match src.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
            Some(inner) => Some(source_id(inner)?),
            None => return Err(err(format!("invalid serialized PackageId `{s}`"))),
        },
        None => None,
    };
    Ok(EncId {
        name,
        version,
        source,
    })
}

struct Entry {
    name: String,
    version: String,
    source_text: Option<String>,
    source: Option<SourceId>,
    checksum: Option<String>,
    deps: Vec<EncId>,
}

fn entry(c: &Ctx) -> Result<Entry, ParseError> {
    let name = c.str("name")?.to_string();
    let version = c.str("version")?.to_string();
    let source_text = c.str_opt("source")?.map(ToString::to_string);
    let source = source_text.as_deref().map(source_id).transpose()?;
    let checksum = c.str_opt("checksum")?.map(ToString::to_string);
    let mut deps = Vec::new();
    for d in c.strings("dependencies")? {
        deps.push(enc_id(d)?);
    }
    if let Some(r) = c.str_opt("replace")? {
        enc_id(r)?;
    }
    Ok(Entry {
        name,
        version,
        source_text,
        source,
        checksum,
        deps,
    })
}

/// Cargo's `semver::Version::parse`: `major.minor.patch[-pre][+build]`, no
/// `v`, no leading zeros in numbers, each number at most `u64::MAX`.
fn valid_semver(v: &str) -> bool {
    let (core, build) = match v.split_once('+') {
        Some((c, b)) => (c, Some(b)),
        None => (v, None),
    };
    let (nums, pre) = match core.split_once('-') {
        Some((n, p)) => (n, Some(p)),
        None => (core, None),
    };
    let num_ok = |n: &str| {
        !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit())
            && (n == "0" || !n.starts_with('0'))
            && n.parse::<u64>().is_ok()
    };
    let parts: Vec<&str> = nums.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|p| num_ok(p)) {
        return false;
    }
    let ident_ok = |s: &str, numeric_rule: bool| {
        !s.is_empty()
            && s.split('.').all(|id| {
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !(numeric_rule
                        && id.bytes().all(|b| b.is_ascii_digit())
                        && id.len() > 1
                        && id.starts_with('0'))
            })
    };
    pre.is_none_or(|p| ident_ok(p, true)) && build.is_none_or(|b| ident_ok(b, false))
}

/// Read a `Cargo.lock`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let doc = toml(bytes)?;
    let text = super::python::utf8(bytes)?;
    let root = Ctx::new(&doc, "");

    let mut version: u32 = match root.int_opt("version")? {
        Some(4) => 4,
        Some(3) => 3,
        Some(5) => return Err(err("lock file version `5` requires `-Znext-lockfile-bump`")),
        Some(n) if (0..=u32::MAX as i64).contains(&n) => {
            return Err(err(format!(
                "lock file version `{n}` was found, but this version of Cargo does not understand this lock file, perhaps Cargo needs to be updated?"
            )));
        }
        Some(n) => return Err(err(format!("version: invalid value {n}, expected u32"))),
        None => 1,
    };

    let mut entries: Vec<Entry> = Vec::new();
    if let Some(r) = root.table_opt("root")? {
        entries.push(entry(&r)?);
    }
    for p in root.tables("package")? {
        entries.push(entry(&p)?);
    }
    let metadata: Vec<(&str, &str)> = match root.table_opt("metadata")? {
        None => Vec::new(),
        Some(m) => {
            let mut out = Vec::new();
            for (k, v) in m.table.iter() {
                match v {
                    tomlguard::Value::String(s) => out.push((k, s.as_str())),
                    v => {
                        return Err(err(format!(
                            "metadata.{k}: expected a string, found {}",
                            v.type_name()
                        )));
                    }
                }
            }
            out
        }
    };
    if let Some(patch) = root.table_opt("patch")? {
        for u in patch.tables("unused")? {
            entry(&u)?;
        }
    }

    // live packages, keyed like Cargo's PackageId
    type PackageKey = (String, String, Option<(String, String)>);
    let mut seen: BTreeSet<PackageKey> = BTreeSet::new();
    for e in &entries {
        let src_key = e.source.as_ref().map(|s| {
            // duplicate detection compares the whole parsed URL (revision too)
            let full = e.source_text.as_deref().unwrap_or("");
            (s.kind.to_string(), full.to_string())
        });
        if !seen.insert((e.name.clone(), e.version.clone(), src_key)) {
            return Err(err(format!(
                "package `{}` is specified twice in the lockfile",
                e.name
            )));
        }
        if !valid_semver(&e.version) {
            return Err(err(format!(
                "package `{}`: invalid version `{}`",
                e.name, e.version
            )));
        }
    }
    let mut checksums: BTreeMap<usize, Option<String>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if let Some(c) = &e.checksum {
            version = version.max(2);
            checksums.insert(i, Some(c.clone()));
        }
    }

    // name -> version -> [(source, index)]
    type BySource<'a> = Vec<(Option<&'a SourceId>, usize)>;
    let mut map: BTreeMap<&str, BTreeMap<&str, BySource>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        map.entry(e.name.as_str())
            .or_default()
            .entry(e.version.as_str())
            .or_default()
            .push((e.source.as_ref(), i));
    }
    let lookup = |id: &EncId, version: &mut u32| -> Option<usize> {
        let by_version = map.get(id.name.as_str())?;
        let by_source = match &id.version {
            Some(v) => by_version.get(v.as_str())?,
            None => {
                *version = (*version).max(2);
                if by_version.len() == 1 {
                    by_version.values().next()?
                } else {
                    return None;
                }
            }
        };
        match &id.source {
            Some(s) => by_source
                .iter()
                .find(|(src, _)| *src == Some(s))
                .map(|(_, i)| *i),
            None => {
                let mut paths = by_source
                    .iter()
                    .filter(|(src, _)| src.is_none_or(|s| s.kind == "path"));
                if let Some((_, i)) = paths.next() {
                    if paths.next().is_some() {
                        return None;
                    }
                    Some(*i)
                } else if by_source.len() == 1 {
                    *version = (*version).max(2);
                    Some(by_source[0].1)
                } else {
                    None
                }
            }
        }
    };

    let mut edges: Vec<Vec<usize>> = Vec::with_capacity(entries.len());
    for e in &entries {
        let mut to = Vec::new();
        for d in &e.deps {
            if let Some(j) = lookup(d, &mut version) {
                to.push(j);
            }
        }
        edges.push(to);
    }

    // v1 checksums in [metadata]
    let mut had_metadata_checksums = false;
    for (k, v) in &metadata {
        let Some(rest) = k.strip_prefix("checksum ") else {
            continue;
        };
        had_metadata_checksums = true;
        let id = enc_id(rest).map_err(|_| err("invalid encoding of checksum in lockfile"))?;
        let Some(i) = lookup(&id, &mut version) else {
            continue;
        };
        checksums.insert(
            i,
            if *v == "<none>" {
                None
            } else {
                Some(v.to_string())
            },
        );
    }
    let mut notes = Vec::new();
    if had_metadata_checksums && version >= 2 {
        checksums.clear();
        notes.push(String::from(
            "the file has inline checksums and [metadata] checksums; Cargo discards both (a bad merge) and recomputes them",
        ));
    }
    if version == 1 && text.ends_with('\n') && !text.ends_with("\n\n") && entries.len() == 1 {
        version = 2;
    }

    // ids: name@version, plus the source when two entries share both
    let mut count: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for e in &entries {
        *count.entry((&e.name, &e.version)).or_default() += 1;
    }
    let ids: Vec<String> = entries
        .iter()
        .map(|e| {
            let base = format!("{}@{}", e.name, e.version);
            if count[&(e.name.as_str(), e.version.as_str())] > 1 {
                format!("{base} ({})", e.source_text.as_deref().unwrap_or("path"))
            } else {
                base
            }
        })
        .collect();

    let mut packages = Vec::with_capacity(entries.len());
    let mut declared = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let origin = match e.source.as_ref().map(|s| s.kind) {
            Some("registry" | "sparse") => Source::Registry,
            Some("git") => Source::Git,
            _ => Source::Local,
        };
        packages.push(Package {
            id: ids[i].clone(),
            name: e.name.clone(),
            version: e.version.clone(),
            resolved: e.source_text.clone(),
            integrity: checksums
                .get(&i)
                .cloned()
                .flatten()
                .map(|c| format!("sha256:{c}")),
            origin: Some(origin),
            ..Package::default()
        });
        if origin == Source::Local {
            for &j in &edges[i] {
                declared.push(Declared {
                    from: ids[i].clone(),
                    name: entries[j].name.clone(),
                    spec: String::new(),
                    kind: DepKind::Prod,
                    resolved_id: Some(ids[j].clone()),
                });
            }
        }
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Lockfile {
        format: Format::Cargo,
        schema: version,
        packages,
        declared,
        records_direct: true,
        records_install_scripts: false,
        hazards: Vec::new(),
        notes,
    })
}
