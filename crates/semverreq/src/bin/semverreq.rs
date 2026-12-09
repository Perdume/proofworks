//! CLI: `semverreq <range> <version> [<version> ...]`
//!
//! Prints `<version>\t<satisfies>` for each version against the npm range.
//! Exit status: 0 when every version satisfies the range, 1 when one does not
//! or the range is invalid, 2 on bad usage.

use std::process::ExitCode;

use semverreq::{satisfies, valid_range};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
semverreq - npm semver range matching, exactly as node-semver satisfies()
(^, ~, x-ranges, hyphen ranges, ||, and node's prerelease rule)

usage:
  semverreq [--json] RANGE [VERSION...]

Prints VERSION<TAB>true|false for each VERSION. Without VERSION, reads one
per line from standard input (blank lines skipped).

options:
  --json         print one JSON object per version: {\"input\", \"ok\", \"range\"};
                 ok is whether it satisfies RANGE
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every VERSION satisfies RANGE, 1 one does not or RANGE is
invalid, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, mut ops) = cli::flags_and_operands(&["--json"]);
    let json = !flags.is_empty();
    if ops.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing RANGE");
    }
    let range = ops.remove(0);
    if !valid_range(&range) {
        eprintln!("semverreq: invalid range: {range}");
        return ExitCode::from(1);
    }
    let mut all = true;
    for v in cli::operands_or_lines(ops, USAGE) {
        let ok = satisfies(&v, &range);
        all &= ok;
        if json {
            println!("{{\"input\":{},\"ok\":{ok},\"range\":{}}}", cli::json_str(&v), cli::json_str(&range));
        } else {
            println!("{v}\t{ok}");
        }
    }
    if all {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
