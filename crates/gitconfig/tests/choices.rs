//! Values git checks against a list of words, against git itself.
//!
//! research/gitconfig/enums/battery.py set every documented key that is not
//! a boolean or number key (research/gitconfig/typed) or a color to
//! `nonsense` in 50 everyday commands; probe.py then tried, at each key a
//! command died on, the words of its documentation, git's boolean words,
//! numbers, the shapes open-ended values take, made-up words, case
//! variants, lists, and the string literals near every accepted word in the
//! git 2.52.0 sources until no new one was accepted. gen.py keeps the keys
//! whose accepted values are a list of words (src/lint/choices.rs).
//!
//! Here lint must report BadValue exactly for the values git rejected, on
//! every probe of every kept key, except where git 2.43 and 2.52.0 disagree:
//! there lint reports the value, as the release that rejects it dies.

use std::collections::{BTreeMap, BTreeSet};

use gitconfig::lint::{Hazard, lint, suggest_value};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/enums/probe-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/enums/probe-git-2.52.tsv"),
    ),
];
const TABLE: &str = include_str!("../src/lint/choices.rs");

/// `key = value` (no `=` for `None`) in a config file, quoted.
fn file(key: &str, value: Option<&str>) -> String {
    let parts: Vec<&str> = key.split('.').collect();
    let (sec, name) = (parts[0], parts[parts.len() - 1]);
    let header = if parts.len() > 2 {
        format!("[{sec} \"{}\"]", parts[1..parts.len() - 1].join("."))
    } else {
        format!("[{sec}]")
    };
    match value {
        None => format!("{header}\n\t{name}\n"),
        Some(v) => {
            let v = v.replace('\\', "\\\\").replace('"', "\\\"");
            format!("{header}\n\t{name} = \"{v}\"\n")
        }
    }
}

fn reported(key: &str, value: Option<&str>) -> bool {
    lint(file(key, value).as_bytes())
        .unwrap()
        .iter()
        .any(|f| f.hazard == Hazard::BadValue)
}

/// The table's keys, with `*` for any subsection.
fn table_keys() -> BTreeSet<String> {
    TABLE
        .lines()
        .filter_map(|l| l.trim().strip_prefix("key: b\""))
        .map(|l| l.trim_end_matches("\",").to_string())
        .collect()
}

fn norm(key: &str) -> String {
    let p: Vec<&str> = key.split('.').collect();
    let (sec, name) = (
        p[0].to_ascii_lowercase(),
        p[p.len() - 1].to_ascii_lowercase(),
    );
    if p.len() > 2 {
        format!("{sec}.*.{name}")
    } else {
        format!("{sec}.{name}")
    }
}

type Probes = BTreeMap<(String, Option<String>), bool>;

fn probes(record: &str) -> Probes {
    let mut out = BTreeMap::new();
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let value = match f[2] {
            "-" => None,
            "\"\"" => Some(String::new()),
            hex => Some(
                String::from_utf8(
                    (0..hex.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                        .collect(),
                )
                .unwrap(),
            ),
        };
        out.insert((f[0].to_string(), value), f[3] == "1");
    }
    out
}

#[test]
fn lint_matches_git() {
    let keys = table_keys();
    let all: Vec<(&str, Probes)> = RECORDS.iter().map(|(v, r)| (*v, probes(r))).collect();
    let mut summary = Vec::new();
    for (version, probes) in &all {
        let (mut agree, mut rejected, mut older_or_newer, mut other_commands) = (0, 0, 0, 0);
        let mut seen_keys = BTreeSet::new();
        for ((key, value), &git_rejects) in probes {
            if !keys.contains(&norm(key)) {
                continue;
            }
            seen_keys.insert(norm(key));
            let lint_reports = reported(key, value.as_deref());
            if lint_reports == git_rejects {
                agree += 1;
                rejected += usize::from(git_rejects);
                continue;
            }
            // A key some other command dies on with no value
            // (research/gitconfig/valueless: `diff.renames` with no value is
            // true to git log and stops git merge).
            if value.is_none()
                && lint_reports
                && gitconfig::lint::valueless_dies(norm(key).as_bytes()).is_some()
            {
                other_commands += 1;
                continue;
            }
            // Only where the other release rejects it.
            let other_rejects = all
                .iter()
                .any(|(v, p)| v != version && p.get(&(key.clone(), value.clone())) == Some(&true));
            assert!(
                lint_reports && !git_rejects && other_rejects,
                "git {version}: {key} = {value:?}: git rejects: {git_rejects}, lint reports: \
                 {lint_reports}"
            );
            older_or_newer += 1;
        }
        assert!(agree > 5000, "git {version}: {agree}");
        summary.push(format!(
            "git {version}: lint agrees on {agree} probes of {} keys ({rejected} rejected), \
             and reports {older_or_newer} that only the other release rejects and \
             {other_commands} with no value that other commands die on",
            seen_keys.len()
        ));
    }
    println!("choice values: {}", summary.join("; "));
}

#[test]
fn examples() {
    for (key, value) in [
        ("push.default", "currnet"),
        ("push.default", "Simple"),
        ("merge.conflictStyle", "zdiff"),
        ("status.showUntrackedFiles", "nromal"),
        ("branch.main.rebase", "merge"),
        ("pull.rebase", "preserve-merges"),
        ("advice.detachedHead", "flase"),
        ("diff.colorMovedWS", "ignore-space-change,nonsense"),
        ("column.ui", "auto,nonsense"),
        ("fetch.output", "short"),
    ] {
        assert!(reported(key, Some(value)), "{key} = {value}");
    }
    for (key, value) in [
        ("push.default", "simple"),
        ("diff.algorithm", "Histogram"),
        ("diff.colorMoved", "zebra"),
        ("diff.colorMoved", "dimmed-zebra"),
        ("diff.colorMoved", "true"),
        (
            "diff.colorMovedWS",
            "ignore-space-change,ignore-space-at-eol",
        ),
        ("column.ui", "auto,dense"),
        ("column.ui", "auto dense"),
        ("pull.rebase", "merges"),
        ("branch.main.rebase", "interactive"),
        ("advice.detachedHead", "false"),
        ("log.diffMerges", "first-parent"),
        ("remote.origin.prune", "true"),
        ("protocol.allow", "Never"),
    ] {
        assert!(!reported(key, Some(value)), "{key} = {value}");
    }
    assert_eq!(suggest_value(b"push.default", b"currnet"), Some("current"));
    assert_eq!(
        suggest_value(b"status.showUntrackedFiles", b"nromal"),
        Some("normal")
    );
    assert_eq!(
        suggest_value(b"branch.main.rebase", b"merge"),
        Some("merges")
    );
    assert_eq!(
        suggest_value(b"advice.detachedHead", b"flase"),
        Some("false")
    );
    assert_eq!(suggest_value(b"push.default", b"zzzzzz"), None);
}
