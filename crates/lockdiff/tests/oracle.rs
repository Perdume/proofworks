//! lockdiff against npm 12 itself (research/lockdiff/gen.py):
//!
//! * every committed lockfile is read exactly as Arborist's loadVirtual reads
//!   it: same packages, locations, versions, resolved URLs, integrity, dev /
//!   optional / devOptional / peer / inBundle flags, links, install scripts,
//!   and the same invalid root and workspace edges;
//! * the change list between fixture pairs equals the one computed with npm's
//!   own node-semver (research/lockdiff/changes.js).

#[path = "common/inventory.rs"]
mod inventory;

use std::collections::BTreeMap;
use std::fs;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn lock(set: &str, name: &str) -> lockdiff::Lockfile {
    let bytes = fs::read(format!("{DATA}/{set}/{name}.json")).unwrap();
    lockdiff::parse_named("package-lock.json", &bytes)
        .unwrap_or_else(|e| panic!("{set}/{name}: {e}"))
}

fn first_difference(want: &str, got: &str) -> String {
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    for i in 0..w.len().max(g.len()) {
        if w.get(i) != g.get(i) {
            return format!(
                "line {}:\n  npm:      {:?}\n  lockdiff: {:?}",
                i + 1,
                w.get(i),
                g.get(i)
            );
        }
    }
    String::from("(identical)")
}

#[test]
fn inventories_match_npm() {
    let mut checked = 0;
    let mut bad = Vec::new();
    for set in ["npm", "signals"] {
        let mut names: Vec<String> = fs::read_dir(format!("{DATA}/{set}"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|f| f.strip_suffix(".json").map(String::from))
            .collect();
        names.sort();
        for name in names {
            let want = inventory::npm_comparable(&read(&format!("{DATA}/oracle/{set}/{name}.tsv")));
            let got = inventory::tsv(&lock(set, &name));
            if want != got {
                bad.push(format!("{set}/{name}: {}", first_difference(&want, &got)));
            }
            checked += 1;
        }
    }
    assert!(checked >= 25, "only {checked} lockfiles found");
    assert!(
        bad.is_empty(),
        "{} of {checked} lockfiles read differently from npm:\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("inventories: {checked}/{checked} identical to npm 12");
}

fn change_rows(id: &str, r: &lockdiff::Report) -> Vec<String> {
    let mut rows: Vec<String> = r
        .changes
        .iter()
        .map(|c| {
            [
                id,
                c.kind.name(),
                &c.name,
                c.from.as_deref().unwrap_or(""),
                c.to.as_deref().unwrap_or(""),
                c.level.map(|l| l.name()).unwrap_or(""),
                if c.breaking { "true" } else { "false" },
            ]
            .join("\t")
        })
        .collect();
    rows.sort();
    rows
}

#[test]
fn changes_match_node_semver() {
    let mut want: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let text = read(&format!("{DATA}/changes.tsv"));
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let id = line.split('\t').next().unwrap();
        want.entry(id.to_string())
            .or_default()
            .push(line.to_string());
    }
    // gen.py's pair list; a pair with no change has no rows
    let pairs = [
        "basic-v1>basic-v2",
        "basic-v2>basic-v3",
        "basic-v1>basic-v3",
        "basic-old-v3>basic-v3",
        "basic-v3>basic-old-v3",
        "basic-v1>basic-old-v3",
        "sources-v1>sources-v3",
        "sources-v2>sources-v3",
        "workspaces-v1>workspaces-v3",
        "workspaces-v2>workspaces-v3",
        "peers-v1>peers-v3",
        "peers-v2>peers-v3",
        "basic-v3>sources-v3",
        "sources-v3>workspaces-v3",
        "workspaces-v3>peers-v3",
        "peers-v3>basic-old-v3",
        "basic-v1>workspaces-v1",
        "sources-v2>peers-v2",
    ];
    for id in want.keys() {
        assert!(
            pairs.contains(&id.as_str()),
            "changes.tsv has pair {id} that this test does not know"
        );
    }
    let mut total = 0;
    for id in pairs {
        let (b, a) = id.split_once('>').unwrap();
        let report = lockdiff::diff(&lock("npm", b), &lock("npm", a));
        let got = change_rows(id, &report);
        let mut w = want.get(id).cloned().unwrap_or_default();
        w.sort();
        assert_eq!(w, got, "{id}: change list differs from node-semver's");
        assert_eq!(report.changes.len(), got.len());
        total += got.len();
    }
    assert!(total >= 150, "only {total} changes compared");
    println!(
        "changes: {total} identical to node-semver over {} fixture pairs",
        pairs.len()
    );
}

/// Rewriting the same project's lockfile with another npm raises no signal,
/// and changes nothing where both npm versions install the same tree.
/// npm 6 (v1) installs neither workspaces nor peer dependencies, and npm 8
/// (v2) does not record the name of the `local` link target (npm 12 does:
/// `local-dir`), so those pairs do show real changes.
#[test]
fn same_project_across_lockfile_versions() {
    for p in ["basic", "sources", "workspaces", "peers"] {
        for (b, a) in [
            ("v1", "v2"),
            ("v2", "v3"),
            ("v1", "v3"),
            ("v3", "v1"),
            ("v3", "v2"),
        ] {
            let r = lockdiff::diff(
                &lock("npm", &format!("{p}-{b}")),
                &lock("npm", &format!("{p}-{a}")),
            );
            assert!(r.signals.is_empty(), "{p} {b}->{a}: {:?}", r.signals);
            let same_tree = p == "basic" || (p != "sources" && b != "v1" && a != "v1");
            if same_tree {
                assert!(r.changes.is_empty(), "{p} {b}->{a}: {:?}", r.changes);
            }
        }
    }
}
