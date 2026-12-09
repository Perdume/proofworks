//! `init.defaultBranch` that is no branch name, against git itself.
//!
//! research/gitconfig/defaultbranch/probe.py set 29 values in a global
//! config and ran `git init`, `git init -b main`, `git clone` (of a
//! repository with a commit, and of an empty one), `git var
//! GIT_DEFAULT_BRANCH`, `git status` and `git fetch`, and in a new
//! repository a commit and `git status`, on git 2.43 and 2.52.0. lint must report BadValue exactly where `git init` died; the
//! CLI quotes git's message.

use gitconfig::lint::{Hazard, lint};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/defaultbranch/defaultbranch-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/defaultbranch/defaultbranch-git-2.52.tsv"),
    ),
];

fn config(value: &str) -> String {
    if value == "(none)" {
        "[init]\n\tdefaultBranch\n".into()
    } else {
        format!("[init]\n\tdefaultBranch = {value}\n")
    }
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let rows: Vec<Vec<&str>> = record
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split('\t').collect())
            .collect();
        let status = |value: &str, cmd: &str| {
            rows.iter()
                .find(|r| r[0] == value && r[1] == cmd)
                .unwrap_or_else(|| panic!("git {version}: no {value} / {cmd}"))
        };
        let mut values: Vec<&str> = rows.iter().map(|r| r[0]).collect();
        values.dedup();
        let (mut refused, mut accepted) = (0, 0);
        for &value in &values {
            let init = status(value, "init");
            let dies = init[2] != "0";
            let found = lint(config(value).as_bytes()).unwrap();
            assert_eq!(
                found.iter().any(|f| f.hazard == Hazard::BadValue),
                dies,
                "git {version}: init.defaultBranch = {value}: {}",
                init[3]
            );
            // The same commands die, with the same message.
            for cmd in ["var GIT_DEFAULT_BRANCH", "init, commit, status"] {
                assert_eq!(
                    status(value, cmd)[2] != "0",
                    dies,
                    "git {version}: {value} {cmd}"
                );
            }
            for cmd in ["clone", "clone empty"] {
                let clone_dies = status(value, cmd)[2] != "0";
                assert_eq!(
                    clone_dies,
                    dies && version == "2.43",
                    "git {version}: {value} {cmd}"
                );
            }
            // The option wins; commands that need no default never mind.
            for cmd in ["init -b main", "status", "fetch"] {
                assert_eq!(status(value, cmd)[2], "0", "git {version}: {value} {cmd}");
            }
            // A branch called HEAD: every later command warns.
            let later = status(value, "init, commit, status");
            assert_eq!(
                later[3] == "warning: refname 'HEAD' is ambiguous.",
                value == "HEAD",
                "git {version}: {value}: {}",
                later[3]
            );
            if value == "(none)" {
                assert!(init[3].contains("missing value for 'init.defaultbranch'"));
            } else if dies {
                assert!(
                    init[3].starts_with("fatal: invalid branch name: init.defaultBranch ="),
                    "{}",
                    init[3]
                );
                refused += 1;
            } else {
                accepted += 1;
            }
        }
        summary.push(format!(
            "git {version}: {refused} of {} values refused by git init{} ({accepted} accepted)",
            values.len(),
            if version == "2.43" {
                " and git clone"
            } else {
                ""
            }
        ));
    }
    println!("default branch: {}", summary.join("; "));
}

#[test]
fn cli_quotes_git() {
    let dir = std::env::temp_dir().join(format!("gitconfig-defaultbranch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config");
    std::fs::write(&file, "[init]\n\tdefaultBranch = foo bar\n").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_gitconfig"))
        .arg("lint")
        .arg(&file)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.ends_with(
            ":2: BadValue: 'foo bar' is no branch name: git init dies (\"invalid branch name: \
             init.defaultBranch = foo bar\"), and so does every git clone on git 2.43 (git 2.52 \
             clones); git init -b NAME still works\n"
        ),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
