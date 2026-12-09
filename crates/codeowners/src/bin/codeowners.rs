//! CLI: resolve CODEOWNERS ownership under both dialects and flag divergence.
//!
//!   codeowners <CODEOWNERS-file> <path> [<path> ...]
//!
//! For each path prints: `<path>\t<github-owners>\t<gitignore-owners>\t<hazard>`.

use std::process::ExitCode;

use codeowners::{Dialect, Hazard, Ruleset};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: {} <CODEOWNERS-file> <path> [<path> ...]", args[0]);
        return ExitCode::from(2);
    }
    let text = match std::fs::read_to_string(&args[1]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error reading {}: {}", args[1], e);
            return ExitCode::from(2);
        }
    };
    let rs = match Ruleset::parse(&text) {
        Ok(rs) => rs,
        Err(e) => {
            eprintln!("parse error at line {}: {}", e.line, e.message);
            return ExitCode::from(2);
        }
    };

    let mut any_divergent = false;
    for path in &args[2..] {
        let gh = rs.owners_string(Dialect::GitHub, path);
        let gi = rs.owners_string(Dialect::Gitignore, path);
        let hazard = match rs.divergence(path) {
            None => "ok",
            Some(Hazard::GithubUnowned) => "github-unowned",
            Some(Hazard::GitignoreUnowned) => "gitignore-unowned",
            Some(Hazard::DifferentOwner) => "different-owner",
        };
        if hazard != "ok" {
            any_divergent = true;
        }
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
