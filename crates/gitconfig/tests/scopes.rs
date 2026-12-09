//! Keys git reads only from some of its config files, against git itself.
//!
//! research/gitconfig/scopes/probe.py set each key in one place at a time
//! (the system, global, repository and worktree config, a file each of
//! them includes, `git -c`, `GIT_CONFIG_COUNT`) and ran a command whose
//! result shows whether git used it, on git 2.43 and 2.52.0.
//!
//! lint::scoped_key must hold every recorded key but the ordinary one, and
//! its places must be exactly where git 2.52.0 used it; git 2.43 differs
//! only where the key says so.

use gitconfig::lint::{Place, SCOPED_KEYS, scoped_key};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/scopes/scopes-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/scopes/scopes-git-2.52.tsv"),
    ),
];

#[test]
fn records() {
    let mut covered = Vec::new();
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let mut header = record.lines().next().unwrap();
        header = header.split("for each of ").nth(1).unwrap();
        let places: Vec<&str> = header.split(':').next().unwrap().split(", ").collect();
        assert_eq!(places.len(), Place::ALL.len(), "{header}");
        let (mut rows, mut ignored) = (0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let (key, what, got) = (f[0], f[2], &f[3..]);
            assert_eq!(got.len(), Place::ALL.len(), "{line}");
            let Some(k) = scoped_key(key.as_bytes()) else {
                // The ordinary key, for comparison: used everywhere.
                assert!(got.iter().all(|g| *g == "used"), "git {version}: {line}");
                continue;
            };
            covered.push(k.name);
            rows += 1;
            for (place, g) in Place::ALL.iter().zip(got) {
                if *g == "-" {
                    continue;
                }
                let expect = k.read_from.contains(place);
                let older = version == "2.43"
                    && !k.git_2_43.is_empty()
                    && what.contains("again")
                    && matches!(place, Place::Local | Place::LocalInclude);
                assert_eq!(
                    *g == "used",
                    expect || older,
                    "git {version}: {key} ({what}) in {place:?}"
                );
                ignored += usize::from(*g == "ignored");
            }
        }
        summary.push(format!(
            "git {version}: {rows} cases, {ignored} places where git ignored the key"
        ));
    }
    for k in &SCOPED_KEYS {
        assert!(covered.contains(&k.name), "{} has no record", k.name);
    }
    eprintln!("scoped keys: {}", summary.join("; "));
}

#[test]
fn names() {
    for key in [
        "safe.directory",
        "SAFE.Directory",
        "trace2.eventtarget",
        "extensions.objectformat",
    ] {
        assert!(scoped_key(key.as_bytes()).is_some(), "{key}");
    }
    for key in [
        "safe",
        "trace2.",
        "trace2.x.y",
        "extensions",
        "core.bareX",
        "user.name",
    ] {
        assert!(scoped_key(key.as_bytes()).is_none(), "{key}");
    }
}
