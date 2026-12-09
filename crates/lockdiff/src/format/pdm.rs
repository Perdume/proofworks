//! PDM `pdm.lock` (lock_version 4.x), read the way PDM 2.29 reads it
//! (`pdm.project.lockfile.PDMLock.compatibility` and
//! `pdm.models.repositories.lock.LockedRepository._read_pdm_lock`).
//!
//! * `[metadata] lock_version` must be 4.x with a minor version PDM knows
//!   (up to 4.6); a missing or other version is refused, as PDM refuses it.
//! * Each `[[package]]` is a requirement (`name`, `version`, a VCS key `git`
//!   / `hg` / `svn` / `bzr` with `revision`, `url`, or `path`) with its
//!   `files` (`file` or, with the `static_urls` strategy only, `url`; PDM
//!   refuses URLs otherwise) and `groups`.
//! * PDM writes one more entry for each set of extras a package is used with
//!   (`requests` and `requests` with `extras = ["socks"]`); both are the same
//!   installed package, so an entry with extras is folded into the entry
//!   without them when there is one.
//!
//! A pdm.lock does not record the project's own dependencies, so nothing is
//! known to be direct. A package outside the `default` group belongs only to
//! dev or optional groups and is marked dev.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::python::{Ctx, builds_from_source, canonical_name, err, is_wheel, toml, url_file_name};
use crate::{Artifact, Format, Lockfile, Package, ParseError, Source};

/// The newest lock_version PDM 2.29 writes.
const SPEC_MINOR: u32 = 6;

/// Read a `pdm.lock`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let doc = toml(bytes)?;
    let root = Ctx::new(&doc, "");
    if root.get("lock-version").is_some() {
        return Err(err(
            "this is a pylock.toml (PEP 751) file, not a pdm.lock; lockdiff does not read pylock.toml yet",
        ));
    }
    let meta = root.table_opt("metadata")?;
    let lv = match &meta {
        Some(m) => m.str_opt("lock_version")?,
        None => None,
    };
    let Some(lv) = lv else {
        return Err(err(
            "metadata.lock_version is missing: PDM cannot read this lock file",
        ));
    };
    let v = verdiff::pep440::parse(lv)
        .ok_or_else(|| err(format!("metadata.lock_version: invalid `{lv}`")))?;
    let num = |i: usize| -> u32 { v.release.get(i).and_then(|x| x.parse().ok()).unwrap_or(0) };
    let (major, minor) = (num(0), num(1));
    if major != 4 || minor > SPEC_MINOR {
        return Err(err(format!(
            "lock_version {lv} is not compatible with PDM 2.29 (reads 4.0 to 4.{SPEC_MINOR})"
        )));
    }
    let strategy: Vec<&str> = match &meta {
        Some(m) => m.strings("strategy")?,
        None => Vec::new(),
    };
    let static_urls = strategy.contains(&"static_urls");
    let mut notes = Vec::new();
    if let Some(m) = &meta {
        if m.get("files").is_some() {
            notes.push(String::from(
                "metadata.files (from PDM before 2.8) is ignored by current PDM, and so here",
            ));
        }
    }

    struct Entry {
        name: String,
        version: String,
        extras: bool,
        origin: Source,
        resolved: Option<String>,
        files: Vec<Artifact>,
        dev: bool,
    }
    let mut entries: Vec<Entry> = Vec::new();
    for p in root.tables("package")? {
        let raw = p.str("name")?;
        let name = canonical_name(raw);
        let version = p.str_opt("version")?.unwrap_or("").to_string();
        let mut files = Vec::new();
        for f in p.tables("files")? {
            let url = f.str_opt("url")?;
            if url.is_some() && !static_urls {
                return Err(err(
                    "static URLs are not allowed in lockfile unless enabled by `pdm lock --static-urls`",
                ));
            }
            let fname = match (f.str_opt("file")?, url) {
                (Some(n), _) => n.to_string(),
                (None, Some(u)) => url_file_name(u),
                (None, None) => return Err(err(format!("{}: needs file or url", f.path))),
            };
            files.push(Artifact {
                name: fname,
                url: url.map(ToString::to_string),
                hash: f.str_opt("hash")?.map(ToString::to_string),
            });
        }
        let mut vcs = None;
        for k in ["git", "hg", "svn", "bzr"] {
            if let Some(u) = p.str_opt(k)? {
                let rev = p.str_opt("revision")?.or(p.str_opt("ref")?);
                vcs = Some(match rev {
                    Some(r) => format!("{k}+{u}@{r}"),
                    None => format!("{k}+{u}"),
                });
            }
        }
        let (origin, resolved) = if let Some(v) = vcs {
            (Source::Git, Some(v))
        } else if let Some(u) = p.str_opt("url")? {
            (Source::Tarball, Some(u.to_string()))
        } else if let Some(path) = p.str_opt("path")? {
            (Source::Local, Some(path.to_string()))
        } else {
            (Source::Registry, None)
        };
        let groups = p.strings("groups")?;
        entries.push(Entry {
            name,
            version,
            extras: !p.strings("extras")?.is_empty(),
            origin,
            resolved,
            files,
            dev: !groups.is_empty() && !groups.contains(&"default"),
        });
    }

    // fold entries for extras into their base entry
    let base: BTreeMap<(String, String, Option<String>), usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.extras)
        .map(|(i, e)| ((e.name.clone(), e.version.clone(), e.resolved.clone()), i))
        .collect();
    let mut keep: Vec<Entry> = Vec::new();
    let mut dev_of: BTreeMap<usize, bool> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.extras) {
        if let Some(&b) = base.get(&(e.name.clone(), e.version.clone(), e.resolved.clone())) {
            // used in a non-dev group through its extras: not dev-only
            let d = dev_of.entry(b).or_insert(entries[b].dev);
            *d = *d && e.dev;
        }
    }
    for (i, e) in entries.into_iter().enumerate() {
        if e.extras && base.contains_key(&(e.name.clone(), e.version.clone(), e.resolved.clone())) {
            continue;
        }
        let dev = dev_of.get(&i).copied().unwrap_or(e.dev);
        keep.push(Entry { dev, ..e });
    }

    let mut count: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for e in &keep {
        *count.entry((&e.name, &e.version)).or_default() += 1;
    }
    let mut packages = Vec::with_capacity(keep.len());
    for e in &keep {
        let base = if e.version.is_empty() {
            e.name.clone()
        } else {
            format!("{}@{}", e.name, e.version)
        };
        let id = if count[&(e.name.as_str(), e.version.as_str())] > 1 {
            format!("{base} ({})", e.resolved.as_deref().unwrap_or("index"))
        } else {
            base
        };
        let install_script = match e.origin {
            Source::Registry => builds_from_source(&e.files),
            Source::Tarball => !is_wheel(&url_file_name(e.resolved.as_deref().unwrap_or(""))),
            _ => true,
        };
        packages.push(Package {
            id,
            name: e.name.clone(),
            version: e.version.clone(),
            resolved: e.resolved.clone(),
            dev: e.dev,
            install_script,
            origin: Some(e.origin),
            files: e.files.clone(),
            ..Package::default()
        });
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Lockfile {
        format: Format::Pdm,
        schema: major * 100 + minor,
        packages,
        declared: Vec::new(),
        records_direct: false,
        records_install_scripts: true,
        hazards: Vec::new(),
        notes,
    })
}
