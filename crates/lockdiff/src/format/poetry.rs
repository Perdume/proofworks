//! Poetry `poetry.lock`, read the way Poetry 2.4 reads it
//! (`poetry.packages.locker.Locker`: `_get_lock_data`, `_get_locked_package`).
//!
//! * `[metadata]` with `lock-version` is required, and the version must be
//!   `>=1,<3` (Poetry refuses others; 2.2 and later are read with a warning).
//! * Each `[[package]]` needs `name`, `version`, `optional` and
//!   `python-versions`. Its files come from its own `files` (lock 1.1 and
//!   later), else from `[metadata.hashes]` (hashes without file names, lock
//!   1.0), else, for a package that is not from git, a directory or a URL,
//!   from `[metadata.files]` (keyed by name; a `file` source keeps only its
//!   own file name).
//! * The source is `[package.source]` `type` (`git`, `directory`, `file`,
//!   `url`, `legacy` for another index; none for PyPI) and `url`.
//!
//! A poetry.lock does not record the project's own dependencies (they live in
//! pyproject.toml), so nothing is known to be direct. Lock 2.1 records each
//! package's dependency `groups`: a package outside `main` is dev-only. Lock
//! 1.x records `category = "dev"` instead.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::python::{Ctx, builds_from_source, canonical_name, err, is_wheel, toml, url_file_name};
use crate::{Artifact, Format, Lockfile, Package, ParseError, Source};

fn files_of(list: Vec<Ctx>) -> Result<Vec<Artifact>, ParseError> {
    let mut out = Vec::with_capacity(list.len());
    for f in list {
        out.push(Artifact {
            name: f.str("file")?.to_string(),
            url: None,
            hash: f.str_opt("hash")?.map(ToString::to_string),
        });
    }
    Ok(out)
}

fn lock_version(s: &str) -> Option<(u32, u32)> {
    let v = verdiff::pep440::parse(s)?;
    let n =
        |i: usize| -> Option<u32> { v.release.get(i).map(|x| x.parse().ok()).unwrap_or(Some(0)) };
    Some((n(0)?, n(1)?))
}

/// Read a `poetry.lock`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let doc = toml(bytes)?;
    let root = Ctx::new(&doc, "");
    let Some(meta) = root.table_opt("metadata")? else {
        return Err(err(
            "the lock file does not have a metadata entry (Poetry asks to regenerate it)",
        ));
    };
    let Some(lv) = meta.str_opt("lock-version")? else {
        return Err(err(
            "metadata.lock-version is missing (Poetry asks to regenerate the lock file)",
        ));
    };
    let (major, minor) =
        lock_version(lv).ok_or_else(|| err(format!("metadata.lock-version: invalid `{lv}`")))?;
    if !(1..3).contains(&major) {
        return Err(err(format!(
            "lock-version {lv} is not compatible with Poetry (reads >=1,<3)"
        )));
    }
    let mut notes = Vec::new();
    if (major, minor) > (2, 1) {
        notes.push(format!(
            "lock-version {lv} is newer than Poetry 2.4 writes (2.1); Poetry reads it with a warning"
        ));
    }
    let meta_files = meta.table_opt("files")?;
    let meta_hashes = meta.table_opt("hashes")?;

    struct Entry {
        name: String,
        version: String,
        kind: Option<String>,
        url: Option<String>,
        reference: Option<String>,
        files: Vec<Artifact>,
        optional: bool,
        dev: bool,
    }
    let mut entries = Vec::new();
    for p in root.tables("package")? {
        let raw_name = p.str("name")?;
        let name = canonical_name(raw_name);
        let version = p.str("version")?.to_string();
        if verdiff::pep440::parse(&version).is_none() {
            return Err(err(format!(
                "package `{raw_name}`: invalid version `{version}`"
            )));
        }
        let optional = p
            .bool_opt("optional")?
            .ok_or_else(|| err(format!("{}.optional: missing", p.path)))?;
        p.str("python-versions")?;
        let src = p.table_opt("source")?;
        let kind = match &src {
            Some(s) => s.str_opt("type")?.map(ToString::to_string),
            None => None,
        };
        let url = match &src {
            Some(s) => s.str_opt("url")?.map(ToString::to_string),
            None => None,
        };
        let reference = match &src {
            Some(s) => match s.str_opt("resolved_reference")? {
                Some(r) => Some(r.to_string()),
                None => s.str_opt("reference")?.map(ToString::to_string),
            },
            None => None,
        };
        let files = if p.get("files").is_some() {
            files_of(p.tables("files")?)?
        } else if let Some(h) = &meta_hashes {
            h.strings(raw_name)
                .or_else(|_| h.strings(&name))?
                .iter()
                .map(|x| Artifact {
                    name: x.to_string(),
                    url: None,
                    hash: Some(x.to_string()),
                })
                .collect()
        } else if matches!(kind.as_deref(), Some("git" | "directory" | "url")) {
            Vec::new()
        } else {
            let Some(mf) = &meta_files else {
                return Err(err(format!(
                    "package `{raw_name}` has no files and the lock file no metadata.files"
                )));
            };
            let key = if mf.get(raw_name).is_some() {
                raw_name
            } else {
                return Err(err(format!("metadata.files has no entry for `{raw_name}`")));
            };
            let all = files_of(mf.tables(key)?)?;
            if kind.as_deref() == Some("file") {
                let want = url_file_name(url.as_deref().unwrap_or(""));
                all.into_iter().filter(|f| f.name == want).collect()
            } else {
                all
            }
        };
        let groups = p.strings("groups")?;
        let category = p.str_opt("category")?;
        let dev = if !groups.is_empty() {
            !groups.contains(&"main")
        } else {
            category == Some("dev")
        };
        entries.push(Entry {
            name,
            version,
            kind,
            url,
            reference,
            files,
            optional,
            dev,
        });
    }

    let mut count: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for e in &entries {
        *count.entry((&e.name, &e.version)).or_default() += 1;
    }
    let mut packages = Vec::with_capacity(entries.len());
    for e in &entries {
        let (origin, resolved) = match e.kind.as_deref() {
            None => (Source::Registry, None),
            Some("legacy") => (Source::Registry, e.url.clone()),
            Some("git") => (
                Source::Git,
                e.url.as_ref().map(|u| match &e.reference {
                    Some(r) => format!("git+{u}#{r}"),
                    None => format!("git+{u}"),
                }),
            ),
            Some("url") => (Source::Tarball, e.url.clone()),
            Some(_) => (Source::Local, e.url.clone()),
        };
        let install_script = match e.kind.as_deref() {
            None | Some("legacy") => builds_from_source(&e.files),
            Some("git") => true,
            Some("url" | "file") => !is_wheel(&url_file_name(e.url.as_deref().unwrap_or(""))),
            Some(_) => true,
        };
        let base = format!("{}@{}", e.name, e.version);
        let id = if count[&(e.name.as_str(), e.version.as_str())] > 1 {
            format!("{base} ({})", resolved.as_deref().unwrap_or("pypi"))
        } else {
            base
        };
        packages.push(Package {
            id,
            name: e.name.clone(),
            version: e.version.clone(),
            resolved,
            dev: e.dev,
            optional: e.optional,
            install_script,
            origin: Some(origin),
            files: e.files.clone(),
            ..Package::default()
        });
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Lockfile {
        format: Format::Poetry,
        schema: major * 100 + minor,
        packages,
        declared: Vec::new(),
        records_direct: false,
        records_install_scripts: true,
        hazards: Vec::new(),
        notes,
    })
}
