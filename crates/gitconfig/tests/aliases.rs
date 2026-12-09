//! Aliases git never runs, against git itself.
//!
//! research/gitconfig/aliases/probe.py set `alias.NAME = !echo ALIAS` for
//! every built-in command, every program in git's exec path and on PATH,
//! git's deprecated commands and ten everyday alias names, and recorded
//! whether `git NAME` ran the alias, on git 2.43 and 2.52.0. gen.py turned
//! the built-in commands into src/lint/commands.rs.
//!
//! Here lint must report ShadowedAlias for every built-in command whose
//! alias some release never runs, except the commands the newest release
//! deprecated (it runs the alias, so that people keep the name), and for no
//! name that git ran as an alias. Programs outside git are doctor's
//! (tests/doctor.rs).

use std::collections::BTreeMap;

use gitconfig::lint::{Hazard, lint};

const RECORDS: [&str; 2] = [
    include_str!("../../../research/gitconfig/aliases/aliases-git-2.43.tsv"),
    include_str!("../../../research/gitconfig/aliases/aliases-git-2.52.tsv"),
];

fn shadowed(name: &str) -> bool {
    let file = format!("[alias]\n\t{name} = log --oneline\n");
    let found = lint(file.as_bytes()).expect("parses");
    found.iter().any(|f| f.hazard == Hazard::ShadowedAlias)
}

#[test]
fn records() {
    // name -> (origin, ran) on each release, oldest first
    let mut runs: BTreeMap<&str, [Option<(&str, &str)>; 2]> = BTreeMap::new();
    for (i, record) in RECORDS.iter().enumerate() {
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let mut cols = line.split('\t');
            let (name, origin, ran) = (
                cols.next().unwrap(),
                cols.next().unwrap(),
                cols.next().unwrap(),
            );
            runs.entry(name).or_default()[i] = Some((origin, ran));
        }
    }
    let (mut tested, mut flagged, mut builtin, mut aliases) = (0, 0, 0, 0);
    for (name, seen) in &runs {
        // `archimport.perl` and the like (a source tree's exec path) cannot
        // be written as an `[alias]` variable.
        if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            continue;
        }
        tested += 1;
        let newest_runs_alias = matches!(seen[1], Some((_, "alias")));
        let some_builtin = seen
            .iter()
            .flatten()
            .any(|&(o, r)| o == "builtin" && r == "command");
        let want = some_builtin && !newest_runs_alias;
        let got = shadowed(name);
        assert_eq!(got, want, "alias.{name}: {seen:?}");
        flagged += got as usize;
        builtin += some_builtin as usize;
        aliases += seen.iter().flatten().all(|&(_, r)| r == "alias") as usize;
    }
    assert!(flagged >= 144 && aliases >= 10, "{flagged} {aliases}");
    println!(
        "aliases: {tested} names on git 2.43 and 2.52.0; {flagged} built-in commands reported, \
         {} deprecated ones not, {aliases} names that ran as aliases on both not reported",
        builtin - flagged
    );
}

#[test]
fn examples() {
    for name in [
        "status", "log", "commit", "repo", "refs", "replay", "help", "version",
    ] {
        assert!(shadowed(name), "{name}");
    }
    // Upper case in the name is folded like any key name.
    assert!(shadowed("Status"));
    for name in [
        "st",
        "co",
        "lg",
        "whatchanged",
        "pack-redundant",
        "statusx",
        "mergetool",
    ] {
        assert!(!shadowed(name), "{name}");
    }
    // A subsection is part of the alias name (`git status.x`): no command.
    let found = lint(b"[alias \"status\"]\n\tx = log\n").unwrap();
    assert!(found.iter().all(|f| f.hazard != Hazard::ShadowedAlias));
}
