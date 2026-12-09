//! merge.tool and diff.tool, against git itself.
//!
//! research/gitconfig/tools/probe.py listed the tools `git mergetool
//! --tool-help` and `git difftool --tool-help` know, ran each listed name
//! and some that are not (typos, other case, `code`) with no tool
//! installed, so git names the program it looked for, and then installed
//! each such program alone as a stub, on git 2.43 and 2.52.0.
//!
//! `lint::TOOLS` must list exactly the tools each release knows, for the
//! command each serves, with the programs git looks for; doctor quotes
//! git's own messages.

use gitconfig::lint::{TOOLS, merge_tool, suggest_tool};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/tools/tools-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/tools/tools-git-2.52.tsv"),
    ),
];

struct Row<'a> {
    diff: bool,
    name: &'a str,
    how: &'a str,
    listed: &'a str,
    first: &'a str,
    ran: &'a str,
}

fn rows(record: &str) -> impl Iterator<Item = Row<'_>> {
    record.lines().filter(|l| !l.starts_with('#')).map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        assert_eq!(f.len(), 7, "{l}");
        Row {
            diff: match f[0] {
                "merge" => false,
                "diff" => true,
                m => panic!("mode {m}"),
            },
            name: f[1],
            how: f[2],
            listed: f[3],
            first: f[5],
            ran: f[6],
        }
    })
}

/// "2.47" <= "2.52.0", as numbers.
fn at_least(version: &str, since: &str) -> bool {
    let parse = |v: &str| -> Vec<u32> { v.split('.').map(|n| n.parse().unwrap()).collect() };
    parse(version) >= parse(since)
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut listed, mut missing, mut programs, mut unknown) = ([0; 2], 0, 0, 0);
        for diff in [false, true] {
            let mode = if diff { "diff" } else { "merge" };
            // The tools --tool-help lists are exactly the ones lint knows
            // for this command and release.
            let mut seen: Vec<&str> = rows(record)
                .filter(|r| r.diff == diff && r.how == "-t" && r.listed == "yes")
                .map(|r| r.name)
                .collect();
            seen.sort_unstable();
            let mut known: Vec<&str> = TOOLS
                .iter()
                .filter(|t| if diff { t.diff } else { t.merge })
                .filter(|t| t.since.is_none_or(|s| at_least(version, s)))
                .map(|t| t.name)
                .collect();
            known.sort_unstable();
            assert_eq!(seen, known, "git {version} {mode}tool --tool-help");
            listed[diff as usize] = seen.len();
            for r in rows(record).filter(|r| r.diff == diff) {
                let tool = merge_tool(r.name.as_bytes())
                    .filter(|t| if diff { t.diff } else { t.merge })
                    .filter(|t| t.since.is_none_or(|s| at_least(version, s)));
                if r.how == "-t" {
                    // With nothing installed, git names the last program
                    // it looked for.
                    let says = format!("The {mode} tool {} is not available as '", r.name);
                    match tool {
                        Some(t) => {
                            let program = r
                                .first
                                .strip_prefix(&says)
                                .and_then(|p| p.strip_suffix('\''))
                                .unwrap_or_else(|| {
                                    panic!("git {version} {mode}tool -t {}: {}", r.name, r.first)
                                });
                            assert_eq!(
                                Some(&program),
                                t.programs_for(diff).last(),
                                "git {version} {mode}tool -t {}",
                                r.name
                            );
                            missing += 1;
                        }
                        None => {
                            assert!(
                                !r.first.starts_with(&says),
                                "git {version} knows {mode}tool {}",
                                r.name
                            );
                            assert_eq!(r.listed, "no");
                            unknown += 1;
                        }
                    }
                } else if let Some(program) = r.how.strip_prefix("program ") {
                    // Any one of the programs will do.
                    let t = tool.unwrap_or_else(|| panic!("{mode}tool {}", r.name));
                    assert!(
                        t.programs_for(diff).contains(&program),
                        "git {version} {mode}tool {} ran {program}",
                        r.name
                    );
                    assert_eq!(r.ran, "ran", "git {version} {mode}tool {}", r.name);
                    programs += 1;
                }
            }
            // Every program lint names was tried alone, for every tool.
            for t in TOOLS
                .iter()
                .filter(|t| if diff { t.diff } else { t.merge })
                .filter(|t| t.since.is_none_or(|s| at_least(version, s)))
            {
                for p in t.programs_for(diff) {
                    assert!(
                        rows(record).any(|r| r.diff == diff
                            && r.name == t.name
                            && r.how.strip_prefix("program ") == Some(p)),
                        "git {version} {mode}tool {} with only {p}",
                        t.name
                    );
                }
            }
        }
        summary.push(format!(
            "git {version}: {} tools for merges and {} for diffs as lint lists them, \
             {missing} of {} naming the program lint expects when it is missing, {programs} \
             runs with one program installed, {unknown} names git refuses",
            listed[0],
            listed[1],
            listed[0] + listed[1]
        ));
    }
    println!("merge tools: {}", summary.join("; "));
}

/// What git says about a configured tool it does not know, and that it
/// then guesses one (vimdiff here) or stops.
#[test]
fn configured_unknown_tool() {
    let (_, record) = RECORDS[1];
    let row = |diff: bool, how: &str| {
        rows(record)
            .find(|r| r.diff == diff && r.name == "vimdif" && r.how == how)
            .unwrap()
    };
    for (diff, mode) in [(false, "merge"), (true, "diff")] {
        // git difftool falls back to merge.tool, and names diff.tool.
        let r = row(diff, "merge.tool");
        assert_eq!(
            r.first,
            format!("git config option {mode}.tool set to unknown tool: vimdif")
        );
        let r = row(diff, "merge.tool, vim and vimdiff installed");
        assert_eq!(r.ran, "ran");
    }
    // git mergetool never reads diff.tool.
    assert!(
        row(false, "diff.tool")
            .first
            .contains("'merge.tool' is not configured")
    );
    assert_eq!(suggest_tool(b"vimdif"), Some("vimdiff"));
    assert_eq!(suggest_tool(b"VIMDIFF"), Some("vimdiff"));
    assert_eq!(suggest_tool(b"vimdiff"), None);
}

/// A user-defined tool: `mergetool.<tool>.cmd` serves both commands,
/// `difftool.<tool>.cmd` only git difftool; `mergetool.<tool>.path`
/// replaces the program in both, `difftool.<tool>.path` only in git
/// difftool.
#[test]
fn user_defined_tools() {
    for (version, record) in RECORDS {
        let get = |diff: bool, name: &str, how: &str| {
            rows(record)
                .find(|r| r.diff == diff && r.name == name && r.how == how)
                .unwrap_or_else(|| panic!("git {version} {diff} {name} {how}"))
        };
        let merge_cmd = "-t mergetool.code.cmd=ctl-tool $MERGED";
        let diff_cmd = "-t difftool.code.cmd=ctl-tool $LOCAL $REMOTE";
        assert_eq!(get(false, "code", merge_cmd).ran, "ran");
        assert_eq!(get(true, "code", merge_cmd).ran, "ran");
        assert_eq!(get(true, "code", diff_cmd).ran, "ran");
        assert_eq!(get(false, "code", diff_cmd).ran, "-");
        let path =
            |diff: bool, key: &str| get(diff, "meld", &format!("-t {key}=/no/such/meld")).first;
        assert!(path(false, "mergetool.meld.path").ends_with("'/no/such/meld'"));
        assert!(path(true, "mergetool.meld.path").ends_with("'/no/such/meld'"));
        assert!(path(true, "difftool.meld.path").ends_with("'/no/such/meld'"));
        assert!(path(false, "difftool.meld.path").ends_with("as 'meld'"));
    }
}
