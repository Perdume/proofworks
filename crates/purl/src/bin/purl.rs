//! CLI: `purl <purl> [<purl> ...]`
//!
//! For each argument, prints `<input>\t<canonical>` when it is a valid Package
//! URL, or `<input>\tINVALID: <reason>` otherwise. Exits non-zero if any input
//! is invalid, so it doubles as a batch validator in scripts.

use std::process::ExitCode;

use purl::PackageUrl;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
purl - Package URL (purl) validator and canonicalizer, byte-exact with
packageurl-go v0.1.7 (the Syft/Grype implementation)

usage:
  purl [--json] [PURL...]

For each PURL prints PURL<TAB>CANONICAL, or PURL<TAB>INVALID: REASON.
Without PURL, reads one per line from standard input (blank lines skipped).

options:
  --json         print one JSON object per PURL: {\"input\", \"ok\", \"canonical\" | \"error\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every PURL is valid, 1 at least one is invalid, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    let mut ok = true;
    for s in cli::operands_or_lines(ops, USAGE) {
        match PackageUrl::parse(&s) {
            Ok(p) if json => println!(
                "{{\"input\":{},\"ok\":true,\"canonical\":{}}}",
                cli::json_str(&s),
                cli::json_str(&p.canonical())
            ),
            Ok(p) => println!("{}\t{}", s, p.canonical()),
            Err(e) => {
                ok = false;
                if json {
                    println!("{{\"input\":{},\"ok\":false,\"error\":{}}}", cli::json_str(&s), cli::json_str(&e.to_string()));
                } else {
                    println!("{}\tINVALID: {}", s, e);
                }
            }
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
