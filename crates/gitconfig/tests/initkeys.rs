//! `core.*` keys git init writes, and platform values, against git itself.
//!
//! research/gitconfig/initkeys/probe.py put one setting at a time in a
//! global config, made a repository with `git init` and with `git clone`,
//! and checked what git did (chmod seen, symbolic link checked out, ...),
//! on git 2.43 and 2.52.0 (Linux). lint::INIT_KEYS must say which keys git
//! writes into every new repository (the global value then changes
//! nothing) and which it leaves alone (the global value applies, and the
//! foreign one changes what git does).

use gitconfig::lint::{INIT_KEYS, init_key, scoped_key};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/initkeys/initkeys-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/initkeys/initkeys-git-2.52.tsv"),
    ),
];

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let rows: Vec<Vec<&str>> = record
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split('\t').collect())
            .collect();
        // Rows come in fours per key: no setting (init, clone), then the
        // global setting (init, clone).
        let (mut written, mut applied) = (Vec::new(), Vec::new());
        for four in rows.chunks(4) {
            let setting = four[2][0];
            let line = setting.strip_prefix("[core] ").unwrap();
            let (name, value) = line.split_once(" = ").unwrap();
            let key = format!("core.{name}");
            for (plain, set) in [(&four[0], &four[2]), (&four[1], &four[3])] {
                assert_eq!(plain[0], "(none)");
                assert_eq!(plain[1], set[1]);
                let made = set[1];
                let own = set[2];
                let same = plain[3] == set[3];
                match init_key(key.as_bytes()) {
                    Some(k) if k.written => {
                        // git writes its own value, and the global one
                        // changes nothing.
                        assert_ne!(own, "-", "git {version}: {key} after {made}");
                        assert!(same, "git {version}: {key} after {made}: {}", set[3]);
                    }
                    Some(k) => {
                        // git writes nothing, and the foreign value applies.
                        let (foreign, _) = k.foreign.unwrap();
                        assert_eq!(own, "-", "git {version}: {key} after {made}");
                        assert_eq!(value, foreign, "{key}");
                        assert!(!same, "git {version}: {key} after {made}: {}", set[3]);
                    }
                    // git also writes core.bare and
                    // core.repositoryFormatVersion, which it reads only
                    // from the repository's own config anyway.
                    None if own != "-" => {
                        assert!(same, "git {version}: {key} after {made}");
                        assert!(scoped_key(key.as_bytes()).is_some(), "{key}");
                    }
                    // core.logAllRefUpdates = false applies (no reflog):
                    // a choice, not a mistake. core.precomposeUnicode does
                    // nothing off macOS.
                    None => {}
                }
            }
            match init_key(key.as_bytes()) {
                Some(k) if k.written => written.push(k.name),
                Some(k) => applied.push(format!("{} ({})", k.name, four[2][3])),
                None => {}
            }
        }
        assert_eq!(
            written.len() + applied.len(),
            INIT_KEYS.len(),
            "git {version}"
        );
        summary.push(format!(
            "git {version}: git init and clone write {} (a global value never applies); a \
             global {} applies",
            written.join(", "),
            applied.join(", ")
        ));
    }
    println!("init keys: {}", summary.join("; "));
}
