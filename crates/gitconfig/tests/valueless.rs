//! Keys git crashes on when they have no value, against git itself.
//!
//! research/gitconfig/valueless/probe.py wrote each of the 1173 keys git
//! documents or its sources name with no `=` to the global config of a
//! fresh fixture (a clone with an origin, a side branch, an alternate, a
//! modified file) and ran 52 commands, on git 2.43 and 2.52.0, keeping the
//! ones git or a child process died of a signal in; fixed.py recorded what
//! git 2.52.0 does instead for the keys only git 2.43 crashes on.
//!
//! lint must report ValuelessCrash for exactly the keys in the records,
//! with no value and only then, and lint::valueless_crash must name every
//! recorded command for its release.

use gitconfig::lint::{Hazard, lint, valueless_crash, valueless_dies};
use std::collections::{BTreeMap, BTreeSet};

const OLD: &str = include_str!("../../../research/gitconfig/valueless/valueless-git-2.43.tsv");
const NEW: &str = include_str!("../../../research/gitconfig/valueless/valueless-git-2.52.tsv");
const FIXED: &str = include_str!("../../../research/gitconfig/valueless/fixed-git-2.52.tsv");
const DIES_OLD: &str = include_str!("../../../research/gitconfig/valueless/dies-git-2.43.tsv");
const DIES_NEW: &str = include_str!("../../../research/gitconfig/valueless/dies-git-2.52.tsv");

/// `[section "sub"]` and the name, for a key as the probe wrote it.
fn config(key: &str, value: Option<&str>) -> String {
    let (sec, rest) = key.split_once('.').unwrap();
    let (sub, name) = match rest.rsplit_once('.') {
        Some((sub, name)) => (Some(sub), name),
        None => (None, rest),
    };
    let header = match sub {
        Some(s) => format!("[{sec} \"{s}\"]"),
        None => format!("[{sec}]"),
    };
    match value {
        Some(v) => format!("{header}\n\t{name} = {v}\n"),
        None => format!("{header}\n\t{name}\n"),
    }
}

fn reported(key: &str, value: Option<&str>) -> bool {
    lint(config(key, value).as_bytes())
        .unwrap()
        .iter()
        .any(|f| f.hazard == Hazard::ValuelessCrash)
}

/// The key git's parser hands lint (section and name in lower case).
fn canonical(key: &str) -> String {
    let (sec, rest) = key.split_once('.').unwrap();
    match rest.rsplit_once('.') {
        Some((sub, name)) => format!("{}.{sub}.{}", sec.to_lowercase(), name.to_lowercase()),
        None => format!("{}.{}", sec.to_lowercase(), rest.to_lowercase()),
    }
}

fn rows(record: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        out.entry(f[0].to_string())
            .or_default()
            .insert(f[1].to_string());
    }
    out
}

#[test]
fn records() {
    let commands: usize = OLD
        .lines()
        .next()
        .and_then(|h| h.split(" x ").nth(1)?.split(' ').next()?.parse().ok())
        .unwrap();
    assert_eq!(commands, 52);
    let (old, new) = (rows(OLD), rows(NEW));
    for (release, recs, every) in [("2.43", &old, true), ("2.52.0", &new, false)] {
        for (key, cmds) in recs {
            assert!(reported(key, None), "git {release}: {key} with no value");
            assert!(!reported(key, Some("x")), "git {release}: {key} = x");
            let c = valueless_crash(canonical(key).as_bytes()).unwrap();
            let (listed, all) = if every {
                (c.git_2_43, c.every_2_43)
            } else {
                (c.git_2_52, c.every_2_52)
            };
            if all {
                assert_eq!(cmds.len(), commands, "{key}");
            } else {
                let listed: BTreeSet<String> = listed.iter().map(|s| s.to_string()).collect();
                assert_eq!(&listed, cmds, "git {release}: {key}");
            }
        }
    }
    // Keys neither release crashes on have no entry.
    for key in old.keys().chain(new.keys()) {
        let c = valueless_crash(canonical(key).as_bytes()).unwrap();
        assert_eq!(
            old.contains_key(key),
            !c.git_2_43.is_empty() || c.every_2_43,
            "{key}"
        );
        assert_eq!(
            new.contains_key(key),
            !c.git_2_52.is_empty() || c.every_2_52,
            "{key}"
        );
    }
    let keys: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    assert_eq!(keys.len(), 108);
    eprintln!(
        "valueless crashes: {} keys crash git 2.43, {} crash git 2.52.0, out of 1173 x {commands} commands",
        old.len(),
        new.len()
    );
}

#[test]
fn fixed_in_2_52() {
    let new = rows(NEW);
    let mut n = 0;
    for line in FIXED.lines().filter(|l| !l.starts_with('#')) {
        let (key, what) = line.split_once('\t').unwrap();
        assert!(!new.contains_key(key), "{key}");
        let c = valueless_crash(canonical(key).as_bytes()).unwrap();
        assert_eq!(c.git_2_52_instead, what, "{key}");
        assert!(c.git_2_52.is_empty() && !c.every_2_52, "{key}");
        n += 1;
    }
    assert_eq!(n, 87);
}

#[test]
fn examples() {
    // git 2.52.0 crashes in git status with a valueless tagOpt or
    // followRemoteHEAD; any subsection matches.
    for key in [
        "remote.upstream.tagOpt",
        "remote.origin.followRemoteHEAD",
        "remotes.all",
    ] {
        assert!(reported(key, None), "{key}");
        assert!(!reported(key, Some("--no-tags")), "{key}");
    }
    let c = valueless_crash(b"remote.upstream.followremotehead").unwrap();
    assert!(c.git_2_52.contains(&"status") && c.git_2_43.is_empty());
    // Every trace2 key stops every git 2.43 command.
    let c = valueless_crash(b"trace2.normaltarget").unwrap();
    assert!(c.every_2_43 && !c.every_2_52);
    assert!(c.git_2_52_instead.starts_with("dies: "));
    // Booleans with no value are true, not a crash.
    for key in ["core.bare", "user.useConfigOnly", "color.ui", "fetch.prune"] {
        assert!(!reported(key, None), "{key}");
    }
}

/// The rows of a dies.py record where git's message names the key: the
/// key died on its missing value, not on what it does when true.
fn dies(record: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (key, cmd, msg) = (f[0], f[1], f.get(3).copied().unwrap_or(""));
        let looks_like_key = key.split_once('.').is_some_and(|(s, _)| {
            s.starts_with(|c: char| c.is_ascii_alphabetic())
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
        if looks_like_key && msg.to_lowercase().contains(&key.to_lowercase()) {
            out.entry(key.to_string())
                .or_default()
                .insert(cmd.to_string());
        }
    }
    out
}

#[test]
fn dies_records() {
    let (old, new) = (dies(DIES_OLD), dies(DIES_NEW));
    let mut both = 0;
    for (release, recs, is_old) in [("2.43", &old, true), ("2.52.0", &new, false)] {
        for (key, cmds) in recs {
            let text = config(key, None);
            let found = lint(text.as_bytes()).unwrap();
            assert!(
                found
                    .iter()
                    .any(|f| matches!(f.hazard, Hazard::BadValue | Hazard::ValuelessCrash)),
                "git {release}: {key} with no value"
            );
            let d = valueless_dies(canonical(key).as_bytes()).unwrap();
            let (listed, all) = if is_old {
                (d.git_2_43, d.every_2_43)
            } else {
                (d.git_2_52, d.every_2_52)
            };
            if !all {
                let listed: BTreeSet<String> = listed.iter().map(|s| s.to_string()).collect();
                assert_eq!(&listed, cmds, "git {release}: {key}");
            }
        }
    }
    for key in old.keys() {
        both += usize::from(new.contains_key(key));
    }
    eprintln!(
        "valueless dies: {} keys stop git 2.43 with no value, {} stop git 2.52.0 ({both} both), \
         each reported (BadValue, or ValuelessCrash where some release crashes)",
        old.len(),
        new.len()
    );
}
