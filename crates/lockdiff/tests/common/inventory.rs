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
