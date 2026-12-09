//! `includeIf` conditions git ignores, and `gitdir:` patterns that match no
//! repository with a work tree, against git itself.
//!
//! research/gitconfig/includeif/probe.sh puts each of 545 conditions in
//! `~/.gitconfig` as `[includeIf "<condition>"] path = hit.cfg` and asks
//! three repositories with a work tree (`~/work/proj`, with a remote and
//! branch `master`, `~/work/deep/x/proj`, `~/workother/proj`) and two bare
//! ones (`~/work/bare.git`, `~/work/plainbare`) whether they see the file.
//! The records for git 2.43 and git 2.52.0 are identical.
//!
//! - every condition lint reports as unknown includes nothing anywhere;
//! - every `gitdir:` pattern lint reports includes nothing in the
//!   repositories with a work tree;
//! - every condition that included something in a work tree is not
//!   reported.

use gitconfig::lint::{Hazard, lint};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/includeif/LOG-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/includeif/LOG-git-2.52.tsv"),
    ),
];

const WORK_TREES: [&str; 3] = ["work/proj", "work/deep/x/proj", "workother/proj"];

#[test]
fn conditions_match_git() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut unknown, mut pattern, mut quiet_gitdir, mut total) = (0, 0, 0, 0);
        for line in record.lines() {
            let mut fields = line.split('\t');
            let cond = fields.next().unwrap();
            let hits: Vec<&str> = fields.collect();
            total += 1;
            let text = format!("[includeIf \"{cond}\"]\n\tpath = hit.cfg\n");
            let found: Vec<Hazard> = match lint(text.as_bytes()) {
                Ok(f) => f.into_iter().map(|f| f.hazard).collect(),
                Err(e) => panic!("{cond:?}: {e:?}"),
            };
            let work_tree_hit = hits.iter().any(|h| WORK_TREES.contains(h));
            if found.contains(&Hazard::UnknownCondition) {
                unknown += 1;
                assert!(
                    hits.is_empty(),
                    "git {version}: {cond:?} included in {hits:?}"
                );
            }
            if found.contains(&Hazard::GitdirPattern) {
                pattern += 1;
                assert!(
                    !work_tree_hit,
                    "git {version}: {cond:?} included in {hits:?}"
                );
            }
            if work_tree_hit {
                assert!(
                    !found.contains(&Hazard::UnknownCondition)
                        && !found.contains(&Hazard::GitdirPattern),
                    "git {version}: {cond:?} included in {hits:?}, lint says {found:?}"
                );
            }
            let is_gitdir = cond.starts_with("gitdir:") || cond.starts_with("gitdir/i:");
            if is_gitdir && !work_tree_hit && !found.contains(&Hazard::GitdirPattern) {
                quiet_gitdir += 1;
            }
        }
        assert_eq!(total, 545, "git {version}");
        summary.push(format!(
            "git {version}: {unknown} unknown conditions and {pattern} gitdir: patterns \
             reported, none of them included anywhere git would ({quiet_gitdir} other \
             gitdir: patterns matched no work tree here and are not reported)"
        ));
    }
    println!("includeIf conditions: {}", summary.join("; "));
}

#[test]
fn examples() {
    let found = |cond: &str| -> Vec<Hazard> {
        let text = format!("[includeIf \"{cond}\"]\n\tpath = x\n");
        lint(text.as_bytes())
            .unwrap()
            .into_iter()
            .map(|f| f.hazard)
            .filter(|h| matches!(h, Hazard::UnknownCondition | Hazard::GitdirPattern))
            .collect()
    };
    for ok in [
        "gitdir:~/work/",
        "gitdir:~/work/**",
        "gitdir:~/work/proj/.git",
        "gitdir/i:C:/Work/",
        "gitdir:/srv/git/project.git",
        "gitdir:.git",
        "gitdir:",
        "onbranch:main",
        "hasconfig:remote.*.url:https://github.com/**",
    ] {
        assert_eq!(found(ok), [], "{ok}");
    }
    for bad in [
        "gitdir:~/work",
        "gitdir:~/work/proj",
        "gitdir:~/work/proj/.git/",
        "gitdir:~/work//proj/",
        "gitdir: ~/work/",
        "gitdir:$HOME/work/",
    ] {
        assert_eq!(found(bad), [Hazard::GitdirPattern], "{bad}");
    }
    for bad in [
        "GitDir:~/work/",
        "gitdir :~/work/",
        "hasconfig:remote.origin.url:https://github.com/**",
        "onBranch:main",
    ] {
        assert_eq!(found(bad), [Hazard::UnknownCondition], "{bad}");
    }
}

const ONBRANCH: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/includeif/onbranch-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/includeif/onbranch-git-2.52.tsv"),
    ),
];

/// research/gitconfig/includeif/onbranch.py checked out each of 14 branch
/// names (`main`, `feature/login`, `refs/heads/main`, ...) with 65
/// `onbranch:` patterns in `~/.gitconfig`. Every pattern lint reports
/// includes nothing on a branch whose name does not start with `refs/`,
/// and every pattern that included something on such a branch is not
/// reported.
#[test]
fn onbranch_patterns_match_git() {
    let mut summary = Vec::new();
    for (version, record) in ONBRANCH {
        let (mut reported, mut total, mut quiet) = (0, 0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let mut fields = line.split('\t');
            let hex = fields.next().unwrap();
            let pattern = if hex == "-" {
                Vec::new()
            } else {
                (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect()
            };
            let hits: Vec<&str> = fields.collect();
            total += 1;
            let mut text = b"[includeIf \"onbranch:".to_vec();
            for &c in &pattern {
                if matches!(c, b'"' | b'\\') {
                    text.push(b'\\');
                }
                text.push(c);
            }
            text.extend_from_slice(b"\"]\n\tpath = hit.cfg\n");
            let found = lint(&text).unwrap();
            let flagged = found.iter().any(|f| f.hazard == Hazard::OnbranchPattern);
            let shown = String::from_utf8_lossy(&pattern);
            let ordinary = hits.iter().any(|h| !h.starts_with("refs/"));
            assert!(
                !(flagged && ordinary),
                "git {version}: onbranch:{shown:?} included on {hits:?}"
            );
            reported += flagged as usize;
            quiet += (!flagged && !ordinary) as usize;
        }
        assert_eq!(total, 65, "git {version}");
        summary.push(format!(
            "git {version}: {reported} of {total} onbranch: patterns reported, none included \
             on an ordinary branch ({quiet} others matched none of the 14 branches here)"
        ));
    }
    println!("onbranch patterns: {}", summary.join("; "));
}

#[test]
fn onbranch_examples() {
    let reported = |cond: &str| {
        let text = format!("[includeIf \"{cond}\"]\n\tpath = x\n");
        lint(text.as_bytes())
            .unwrap()
            .iter()
            .any(|f| f.hazard == Hazard::OnbranchPattern)
    };
    for bad in [
        "onbranch:refs/heads/main",
        "onbranch:refs/heads/",
        "onbranch:",
        "onbranch: main",
        "onbranch:main ",
        "onbranch:/main",
        "onbranch:feature//x",
        "onbranch:./main",
        "onbranch:main~1",
    ] {
        assert!(reported(bad), "{bad}");
    }
    for ok in [
        "onbranch:main",
        "onbranch:feature/",
        "onbranch:feature/**",
        "onbranch:[ ]x",
        "onbranch:heads/main",
        "onbranch:origin/main",
        "gitdir:~/refs/",
    ] {
        assert!(!reported(ok), "{ok}");
    }
}
