//! CLI: resolve CODEOWNERS ownership under both dialects and flag divergence.
//!
//!   codeowners <CODEOWNERS-file> <path> [<path> ...]
//!
//! For each path prints: `<path>\t<github-owners>\t<gitignore-owners>\t<hazard>`.

use std::process::ExitCode;

use codeowners::{Dialect, Hazard, Ruleset};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
codeowners - CODEOWNERS ownership under both the GitHub and the gitignore
dialect, flagging paths where they disagree (silent review-gate gaps)

usage:
  codeowners [--json] CODEOWNERS-FILE [PATH...]

For each PATH prints PATH<TAB>GITHUB-OWNERS<TAB>GITIGNORE-OWNERS<TAB>HAZARD,
where HAZARD is ok, github-unowned, gitignore-unowned or different-owner.
Without PATH, reads one per line from standard input (blank lines skipped).

options:
  --json         print one JSON object per path: {\"input\", \"ok\", \"github\",
                 \"gitignore\", \"findings\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the dialects agree on every path, 1 they disagree on one or the
file does not parse, 2 usage or I/O error
";

fn owners_json(o: &[String]) -> String {
    let v: Vec<String> = o.iter().map(|s| cli::json_str(s)).collect();
    format!("[{}]", v.join(","))
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, mut ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    if ops.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing CODEOWNERS-FILE");
    }
    let file = ops.remove(0);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => cli::fatal(format_args!("{file}: {e}")),
    };
    let rs = match Ruleset::parse(&text) {
        Ok(rs) => rs,
        Err(e) => {
            eprintln!("codeowners: {file}:{}: {}", e.line, e.message);
            return ExitCode::from(1);
        }
    };

    let mut any_divergent = false;
    for path in cli::operands_or_lines(ops, USAGE) {
        let hazard = match rs.divergence(&path) {
            None => "ok",
            Some(Hazard::GithubUnowned) => "github-unowned",
            Some(Hazard::GitignoreUnowned) => "gitignore-unowned",
            Some(Hazard::DifferentOwner) => "different-owner",
        };
        if hazard != "ok" {
            any_divergent = true;
        }
        if json {
            let findings = if hazard == "ok" {
                String::new()
            } else {
                let msg = match hazard {
                    "github-unowned" => "GitHub assigns no owner, the gitignore dialect does",
                    "gitignore-unowned" => "the gitignore dialect assigns no owner, GitHub does",
                    _ => "GitHub and the gitignore dialect assign different owners",
                };
                cli::finding_json(&format!("codeowners/{hazard}"), "medium", msg)
            };
            println!(
                "{{\"input\":{},\"ok\":{},\"github\":{},\"gitignore\":{},\"findings\":[{findings}]}}",
                cli::json_str(&path),
                hazard == "ok",
                owners_json(rs.owners(Dialect::GitHub, &path)),
                owners_json(rs.owners(Dialect::Gitignore, &path)),
            );
            continue;
        }
        let gh = rs.owners_string(Dialect::GitHub, &path);
        let gi = rs.owners_string(Dialect::Gitignore, &path);
        println!(
            "{}\t{}\t{}\t{}",
            path,
            if gh.is_empty() { "(none)" } else { &gh },
            if gi.is_empty() { "(none)" } else { &gi },
            hazard
        );
    }
    if any_divergent {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
