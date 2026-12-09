//! CLI: `spdx <expression> [<expression> ...]`
//!
//! For each argument, prints `<input>\t<canonical-ast>` when it is a valid SPDX
//! license expression, or `<input>\tINVALID` otherwise. Exits non-zero if any
//! input is invalid, so it works as a batch validator for license fields.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: {} <expression> [<expression> ...]", args[0]);
        return ExitCode::from(2);
    }
    let mut ok = true;
    for s in &args[1..] {
        match spdx::parse(s) {
            Ok(e) => println!("{}\t{}", s, e.canonical()),
            Err(_) => {
                ok = false;
                println!("{}\tINVALID", s);
            }
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
