//! Alias values git cannot run, against git itself.
//!
//! research/gitconfig/aliasdefs/probe.py wrote 147 sets of `alias.*`
//! entries to a repository's config (quoting, every global option git
//! takes at the start of an alias, empty values, recursion, loops, chains,
//! case) and ran `git <name>`, on git 2.43 and 2.52.0. `lint::alias_run`
//! must give git's exit status and message wherever it says git stops, and
//! say nothing where git runs a command.

use gitconfig::lint::{AliasFailure, Hazard, alias_run, lint};

const RECORDS: [(&str, bool, &str); 2] = [
    (
        "2.43",
        true,
        include_str!("../../../research/gitconfig/aliasdefs/aliasdefs-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        false,
        include_str!("../../../research/gitconfig/aliasdefs/aliasdefs-git-2.52.tsv"),
    ),
];

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(b).unwrap()
}

fn quote(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// git's messages that mean "stopped while expanding the alias".
const STOPS: &[&str] = &[
    "fatal: bad alias.",
    "fatal: alias '",
    "unknown option: ",
    "fatal: empty alias for ",
    "fatal: recursive alias: ",
    "fatal: alias loop detected",
    "fatal: while expanding alias",
];

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, older, tsv) in RECORDS {
        let (mut cases, mut stops, mut runs) = (0, 0, 0);
        for line in tsv.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let aliases: Vec<(String, String)> = f[0]
                .split(';')
                .map(|p| {
                    let (n, v) = p.split_once('=').unwrap();
                    (unhex(n), unhex(v))
                })
                .collect();
            let run = unhex(f[1]);
            let status: i32 = f[2].parse().unwrap();
            let err: Vec<String> = f[4]
                .split(',')
                .filter(|x| !x.is_empty())
                .map(unhex)
                .collect();
            let lookup = |n: &[u8]| {
                aliases
                    .iter()
                    .rev()
                    .find(|(k, _)| k.as_bytes().eq_ignore_ascii_case(n))
                    .map(|(_, v)| v.as_bytes())
            };
            let what = format!("git {version}: {aliases:?} run {run}: {status} {err:?}");
            cases += 1;
            match alias_run(lookup, run.as_bytes(), older) {
                Some(r) => {
                    stops += 1;
                    assert_eq!(r.exit_code(), status, "{what}");
                    let msg = r.message(run.as_bytes());
                    let chdir = matches!(&r.failure, AliasFailure::ChangesEnvironment(o) if o == b"-C")
                        && err
                            .first()
                            .is_some_and(|e| e.starts_with("fatal: cannot change to"));
                    if matches!(r.failure, AliasFailure::Query(_)) {
                        assert!(err.is_empty(), "{what}");
                    } else {
                        assert!(
                            chdir || err.iter().any(|e| e.starts_with(&msg)),
                            "{what}\n  model: {msg}"
                        );
                    }
                }
                None => {
                    runs += 1;
                    assert!(
                        !err.iter().any(|e| STOPS.iter().any(|s| e.starts_with(s))),
                        "{what}\n  model: runs"
                    );
                }
            }
            // lint reports the alias run when, and only when, git stops on
            // it (in a file holding these aliases).
            let text: String = aliases
                .iter()
                .map(|(n, v)| format!("[alias]\n\t{n} = {}\n", quote(v)))
                .collect();
            if !older {
                let bad = lint(text.as_bytes()).unwrap().iter().any(|x| {
                    x.hazard == Hazard::BadAlias && {
                        let entry = &aliases[(x.line - 1) / 2];
                        entry.0.eq_ignore_ascii_case(&run)
                    }
                });
                assert_eq!(
                    bad,
                    alias_run(lookup, run.as_bytes(), false).is_some(),
                    "{what}"
                );
            }
        }
        summary.push(format!(
            "git {version}: {cases} cases, {stops} stopped as predicted, {runs} ran"
        ));
    }
    eprintln!("alias values: {}", summary.join("; "));
}

#[test]
fn splitting() {
    use gitconfig::lint::split_cmdline;
    let w = |v: &str| {
        split_cmdline(v.as_bytes()).map(|w| {
            w.into_iter()
                .map(|x| String::from_utf8(x).unwrap())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(w("log  --oneline").unwrap(), ["log", "--oneline"]);
    assert_eq!(w(" log").unwrap(), ["", "log"]);
    assert_eq!(w("log \"a b\" 'c\\d'").unwrap(), ["log", "a b", "c\\d"]);
    assert_eq!(w("log a\\ b").unwrap(), ["log", "a b"]);
    assert_eq!(w("").unwrap(), [""]);
    assert_eq!(w("log 'x").unwrap_err(), "unclosed quote");
    assert_eq!(w("log x\\").unwrap_err(), "cmdline ends with \\");
}
