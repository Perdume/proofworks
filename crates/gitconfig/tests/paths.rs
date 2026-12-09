//! Path-valued keys that name nothing, against git itself.
//!
//! research/gitconfig/paths/probe.py ran, for each key git reads as a path,
//! the command that reads it with the key unset, set to a path that exists
//! (the control), and set to paths that do not exist: absolute, relative,
//! behind git 2.52's `:(optional)` prefix, and under `~no-such-user/`, on
//! git 2.43 and 2.52.0.
//!
//! lint::path_key must hold exactly the keys whose control the command read
//! and that it dies on or ignores without a word when the path is missing
//! (not the ones it warns about), with `dies` as recorded; a relative path
//! must be found from the top of the work tree; `optional_crashes` must be
//! the keys where git 2.52.0 crashes on a missing `:(optional)` path.

use gitconfig::lint::{Hazard, lint, path_key};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/paths/paths-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/paths/paths-git-2.52.tsv"),
    ),
];

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut rows, mut dies, mut silent, mut crashes) = (0, 0, 0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let (key, cmd, control, rel, abs, relative, opt, nouser) =
                (f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[8]);
            if cmd.starts_with("commit with .git/hooks") {
                // core.hooksPath naming nothing: .git/hooks does not run.
                assert_eq!(f[9], "git hooks dir did not run", "git {version}");
                assert!(
                    path_key(key.as_bytes())
                        .unwrap()
                        .effect
                        .contains("not even")
                );
                continue;
            }
            rows += 1;
            let k = path_key(key.as_bytes());
            if control != "read" {
                // commit.template with -m: the template is not read.
                assert_eq!(
                    (abs, relative),
                    ("silent", "silent"),
                    "git {version}: {line}"
                );
                continue;
            }
            assert_eq!(rel, "top", "git {version}: {key}");
            assert_eq!(nouser, "dies", "git {version}: {key} with ~no-such-user/");
            assert_eq!(abs, relative, "git {version}: {key}");
            match abs {
                "warns" => assert!(k.is_none(), "git {version}: {key} only warns"),
                "dies" | "silent" => {
                    let k = k.unwrap_or_else(|| panic!("{key} is not in lint::path_key"));
                    assert_eq!(k.dies, abs == "dies", "git {version}: {key}");
                    dies += k.dies as usize;
                    silent += !k.dies as usize;
                }
                other => panic!("git {version}: {key}: {other}"),
            }
            if version == "2.52.0" {
                let k = path_key(key.as_bytes());
                assert_eq!(
                    k.is_some_and(|k| k.optional_crashes),
                    opt == "crashes",
                    "git {version}: {key} = :(optional)<missing> {opt}"
                );
                crashes += (opt == "crashes") as usize;
            } else {
                // Older git takes the prefix for part of the path.
                assert_eq!(opt, abs, "git {version}: {key}");
            }
        }
        summary.push(format!(
            "git {version}: {rows} key/command pairs; {dies} commands die on a missing path, \
             {silent} ignore the setting without a word, every one dies on ~no-such-user/{}",
            if crashes > 0 {
                format!(", {crashes} crash on a missing :(optional) path")
            } else {
                String::new()
            }
        ));
    }
    println!("path keys: {}", summary.join("; "));
}

#[test]
fn optional_prefix() {
    let found = |text: &str| -> Vec<Hazard> {
        lint(text.as_bytes())
            .unwrap()
            .into_iter()
            .map(|f| f.hazard)
            .filter(|&h| h == Hazard::OptionalPath)
            .collect()
    };
    assert_eq!(
        found("[blame]\n\tignoreRevsFile = :(optional).git-blame-ignore-revs\n"),
        [Hazard::OptionalPath]
    );
    assert_eq!(
        found("[core]\n\texcludesFile = :(optional)~/.gitignore\n"),
        [Hazard::OptionalPath]
    );
    assert_eq!(found("[core]\n\texcludesFile = ~/.gitignore\n"), []);
    assert_eq!(found("[user]\n\tname = :(optional)x\n"), []);
}
