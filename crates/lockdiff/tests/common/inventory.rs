//! lockdiff's reading of an npm lockfile in the oracle's TSV form
//! (research/lockdiff/inventory.js). Shared by tests/oracle.rs and
//! examples/inventory.rs.
//!
//! One sorted line per package (location, name, version, resolved, integrity,
//! flags, link target), then one `!edge` line per dependency declared by the
//! project's own folders (root, workspaces) whose locked version is outside
//! its range. npm's output also lists invalid edges between third-party
//! packages and missing edges; lockdiff does not report those, so
//! [`npm_comparable`] drops them from npm's side before comparing.

#[allow(dead_code)]
pub fn npm_comparable(oracle: &str) -> String {
    let mut s = String::new();
    for line in oracle.lines() {
        if let Some(rest) = line.strip_prefix("!edge\t") {
            let f: Vec<&str> = rest.split('\t').collect();
            if f.len() != 5 || f[4] != "invalid" || f[0].split('/').any(|seg| seg == "node_modules")
            {
                continue;
            }
        }
        s.push_str(line);
        s.push('\n');
    }
    s
}

#[allow(dead_code)]
pub fn tsv(lock: &lockdiff::Lockfile) -> String {
    let mut rows: Vec<String> = lock
        .packages
        .iter()
        .map(|p| {
            let mut f = Vec::new();
            if p.dev {
                f.push("dev");
            }
            if p.optional {
                f.push("optional");
            }
            if p.dev_optional {
                f.push("devOptional");
            }
            if p.peer {
                f.push("peer");
            }
            if p.bundled {
                f.push("inBundle");
            }
            if p.link.is_some() {
                f.push("link");
            }
            if p.install_script {
                f.push("install");
            }
            [
                p.id.as_str(),
                p.name.as_str(),
                p.version.as_str(),
                p.resolved.as_deref().unwrap_or(""),
                p.integrity.as_deref().unwrap_or(""),
                &f.join(","),
                p.link.as_deref().unwrap_or(""),
            ]
            .join("\t")
        })
        .collect();
    rows.sort();
    let mut edges: Vec<String> = lockdiff::range_mismatches(lock)
        .into_iter()
        .map(|((from, name, spec), _)| {
            let kind = lock
                .declared
                .iter()
                .rev()
                .find(|d| d.from == from && d.name == name && d.spec == spec)
                .map(|d| d.kind.name())
                .unwrap_or("");
            format!("!edge\t{from}\t{name}\t{kind}\t{spec}\tinvalid")
        })
        .collect();
    edges.sort();
    rows.extend(edges);
    let mut s = rows.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// lockdiff's reading of a Cargo, Python or Go lockfile in the TSV form the
/// other oracles write (research/lockdiff/{cargo,python,go}): one sorted line
/// per package (name, version, source, the URL hosts it may come from, its
/// hashes, flags), then one `!direct` line per direct dependency.
#[allow(dead_code)]
pub fn pkg_tsv(lock: &lockdiff::Lockfile) -> String {
    let python = lock.format.versioning() == lockdiff::Versioning::Pep440;
    let mut rows: Vec<String> = lock
        .packages
        .iter()
        .filter(|p| p.link.is_none())
        .map(|p| {
            let mut hosts: Vec<String> = p.urls().filter_map(lockdiff::host).collect();
            hosts.sort();
            hosts.dedup();
            let mut hashes: Vec<String> = p
                .integrity
                .iter()
                .flat_map(|i| i.split_whitespace().map(String::from))
                .chain(
                    p.files
                        .iter()
                        .filter_map(|f| Some(format!("{}={}", f.name, f.hash.as_deref()?))),
                )
                .collect();
            hashes.sort();
            let mut f = Vec::new();
            if p.dev {
                f.push("dev");
            }
            if p.optional {
                f.push("optional");
            }
            if p.install_script {
                f.push("install");
            }
            if p.metadata_only {
                f.push("metadata");
            }
            let name = if python {
                lockdiff::format::canonical_name(&p.name)
            } else {
                p.name.clone()
            };
            [
                name.as_str(),
                p.version.as_str(),
                p.source().name(),
                &hosts.join(" "),
                &hashes.join(" "),
                &f.join(","),
            ]
            .join("\t")
        })
        .collect();
    rows.sort();
    let mut direct: Vec<String> = lock
        .declared
        .iter()
        .filter_map(|d| {
            let id = d.resolved_id.as_deref()?;
            let p = lock.packages.iter().find(|p| p.id == id)?;
            let name = if python {
                lockdiff::format::canonical_name(&p.name)
            } else {
                p.name.clone()
            };
            Some(format!("!direct\t{name}\t{}", p.version))
        })
        .collect();
    direct.sort();
    direct.dedup();
    rows.extend(direct);
    let mut s = rows.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}
