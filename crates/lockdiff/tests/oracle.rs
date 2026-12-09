//! lockdiff against the package managers themselves (research/lockdiff/gen.py):
//!
//! * every committed lockfile is read exactly as its package manager reads
//!   it: npm 12's Arborist loadVirtual for package-lock.json (same packages,
//!   locations, versions, resolved URLs, integrity, dev / optional /
//!   devOptional / peer / inBundle flags, links, install scripts), Yarn 1's
//!   Lockfile and Yarn 4's Project for yarn.lock, pnpm 10's and pnpm 8's
//!   readWantedLockfile for pnpm-lock.yaml; and the same invalid edges of the
//!   project's own declarations;
//! * the change list between fixture pairs (one package manager, or moving a
//!   project from one to another) equals the one computed with npm's own
//!   node-semver (research/lockdiff/changes.js).

#[path = "common/inventory.rs"]
mod inventory;

use std::collections::BTreeMap;
use std::fs;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// `set/file`, the format told by the content (the fixtures are not named
/// like lockfiles).
fn lock(path: &str) -> lockdiff::Lockfile {
    let bytes = fs::read(format!("{DATA}/{path}")).unwrap();
    lockdiff::parse_named(path, &bytes).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A changes.tsv pair side: `set/name` (an unqualified name is in npm/).
fn fixture(name: &str) -> lockdiff::Lockfile {
    let (set, stem) = name.split_once('/').unwrap_or(("npm", name));
    let ext = match set {
        "yarn" => "lock",
        "pnpm" => "yaml",
        _ => "json",
    };
    lock(&format!("{set}/{stem}.{ext}"))
}

fn first_difference(want: &str, got: &str) -> String {
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    for i in 0..w.len().max(g.len()) {
        if w.get(i) != g.get(i) {
            return format!(
                "line {}:\n  package manager: {:?}\n  lockdiff:        {:?}",
                i + 1,
                w.get(i),
                g.get(i)
            );
        }
    }
    String::from("(identical)")
}

#[test]
fn inventories_match_the_package_managers() {
    let mut checked = BTreeMap::new();
    let mut bad = Vec::new();
    for set in ["npm", "yarn", "pnpm", "signals"] {
        let mut files: Vec<String> = fs::read_dir(format!("{DATA}/{set}"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|f| [".json", ".lock", ".yaml"].iter().any(|x| f.ends_with(x)))
            .collect();
        files.sort();
        for file in files {
            let (stem, ext) = file.rsplit_once('.').unwrap();
            let oracle = read(&format!("{DATA}/oracle/{set}/{stem}.tsv"));
            // npm also lists invalid edges between third-party packages
            let want = if ext == "json" {
                inventory::npm_comparable(&oracle)
            } else {
                oracle
            };
            let lock = lock(&format!("{set}/{file}"));
            let got = inventory::tsv(&lock);
            if want != got {
                bad.push(format!("{set}/{file}: {}", first_difference(&want, &got)));
            }
            *checked.entry(lock.format.name()).or_insert(0) += 1;
        }
    }
    let total: usize = checked.values().sum();
    assert!(total >= 80, "only {total} lockfiles found");
    assert!(
        bad.is_empty(),
        "{} of {total} lockfiles read differently from their package manager:\n{}",
        bad.len(),
        bad.join("\n")
    );
    println!("inventories: {total}/{total} identical to the package managers ({checked:?})");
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
        "yarn/basic-old-yarn1>yarn/basic-yarn1",
        "yarn/basic-old-berry3>yarn/basic-berry3",
        "yarn/basic-old-berry4>yarn/basic-berry4",
        "yarn/basic-berry3>yarn/basic-berry4",
        "yarn/workspaces-yarn1>yarn/workspaces-berry4",
        "yarn/sources-berry3>yarn/sources-berry4",
        "pnpm/basic-old-pnpm8>pnpm/basic-pnpm8",
        "pnpm/basic-old-pnpm10>pnpm/basic-pnpm10",
        "pnpm/basic-pnpm7>pnpm/basic-pnpm12",
        "pnpm/peers-pnpm8>pnpm/peers-pnpm10",
        "pnpm/workspaces-pnpm7>pnpm/workspaces-pnpm10",
        "pnpm/sources-pnpm8>pnpm/sources-pnpm10",
        "npm/basic-v3>yarn/basic-yarn1",
        "yarn/basic-yarn1>pnpm/basic-pnpm10",
        "pnpm/basic-pnpm10>yarn/basic-berry4",
        "npm/peers-v3>pnpm/peers-pnpm10",
        "npm/sources-v3>yarn/sources-berry4",
        "yarn/workspaces-berry4>pnpm/workspaces-pnpm10",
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
        let report = lockdiff::diff(&fixture(b), &fixture(a));
        let got = change_rows(id, &report);
        let mut w = want.get(id).cloned().unwrap_or_default();
        w.sort();
        assert_eq!(w, got, "{id}: change list differs from node-semver's");
        assert_eq!(report.changes.len(), got.len());
        total += got.len();
    }
    assert!(total >= 200, "only {total} changes compared");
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
            let r = lockdiff::diff(&fixture(&format!("{p}-{b}")), &fixture(&format!("{p}-{a}")));
            assert!(r.signals.is_empty(), "{p} {b}->{a}: {:?}", r.signals);
            let same_tree = p == "basic" || (p != "sources" && b != "v1" && a != "v1");
            if same_tree {
                assert!(r.changes.is_empty(), "{p} {b}->{a}: {:?}", r.changes);
            }
        }
    }
}

/// Moving a project between package managers (or lockfile versions of one)
/// raises no signal: the same packages are read from every format, Yarn 2+
/// conditional packages carry no checksum by design, npm's hasInstallScript and
/// pnpm's requiresBuild are not compared, and a git commit is the same however
/// it is spelled. The `sources` project is the exception: pnpm 7/8 and Yarn
/// 2+ record abbrev's annotated-tag object where the others record the commit
/// it points to, and some formats leave the local directory out, so only
/// non-registry-source is allowed there.
#[test]
fn same_project_across_package_managers() {
    let files = [
        "npm/{p}-v3.json",
        "yarn/{p}-yarn1.lock",
        "yarn/{p}-berry3.lock",
        "yarn/{p}-berry4.lock",
        "pnpm/{p}-pnpm7.yaml",
        "pnpm/{p}-pnpm8.yaml",
        "pnpm/{p}-pnpm10.yaml",
        "pnpm/{p}-pnpm12.yaml",
    ];
    let mut pairs = 0;
    for p in ["basic", "basic-old", "sources", "workspaces", "peers"] {
        let locks: Vec<(String, lockdiff::Lockfile)> = files
            .iter()
            .map(|f| f.replace("{p}", p))
            .filter(|f| std::path::Path::new(&format!("{DATA}/{f}")).exists())
            .map(|f| {
                let l = lock(&f);
                (f, l)
            })
            .collect();
        for (fb, b) in &locks {
            for (fa, a) in &locks {
                if fa == fb {
                    continue;
                }
                let r = lockdiff::diff(b, a);
                let unexpected: Vec<_> = r
                    .signals
                    .iter()
                    .filter(|s| {
                        !(p == "sources" && s.kind == lockdiff::SignalKind::NonRegistrySource)
                    })
                    .collect();
                assert!(unexpected.is_empty(), "{fb} -> {fa}: {unexpected:#?}");
                pairs += 1;
            }
        }
    }
    assert!(pairs >= 250, "{pairs}");
    println!(
        "across package managers: {pairs} pairs of one project raise no signal (sources: only non-registry-source)"
    );
}
