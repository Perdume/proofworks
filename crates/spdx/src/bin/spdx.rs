//! CLI: `spdx [--infix] [--json] [<expression> ...]`
//!
//! For each argument, prints `<input>\t<canonical-ast>` when it is a valid SPDX
//! license expression, or `<input>\tINVALID` otherwise. With `--infix` the
//! second column is the canonical infix form instead (`MIT OR Apache-2.0`).
//! Exits non-zero if any input is invalid, so it works as a batch validator
//! for license fields.

use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
spdx - SPDX license-expression validator, byte-exact with npm
spdx-expression-parse v5.0.0 (the validator npm uses for package.json)

usage:
  spdx [--infix] [--json] [EXPRESSION...]

For each EXPRESSION prints EXPRESSION<TAB>CANONICAL-AST, or
EXPRESSION<TAB>INVALID. Without EXPRESSION, reads one per line from standard
input (blank lines skipped).

options:
  --infix        print the canonical infix form (MIT OR Apache-2.0) instead of the AST
  --json         print one JSON object per expression:
                 {\"input\", \"ok\", \"canonical\", \"infix\" | \"error\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every expression is valid, 1 at least one is invalid, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&["--json", "--infix"]);
    let json = flags.iter().any(|f| f == "--json");
    let infix = flags.iter().any(|f| f == "--infix");
    let mut ok = true;
    for s in cli::operands_or_lines(ops, USAGE) {
        match spdx::parse(&s) {
            Ok(e) if json => println!(
                "{{\"input\":{},\"ok\":true,\"canonical\":{},\"infix\":{}}}",
                cli::json_str(&s),
                cli::json_str(&e.canonical()),
                cli::json_str(&e.infix())
            ),
            Ok(e) => println!("{}\t{}", s, if infix { e.infix() } else { e.canonical() }),
            Err(e) => {
                ok = false;
                if json {
                    println!("{{\"input\":{},\"ok\":false,\"error\":{}}}", cli::json_str(&s), cli::json_str(&e.to_string()));
                } else {
                    println!("{}\tINVALID", s);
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
