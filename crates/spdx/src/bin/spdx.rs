//! CLI: `spdx [--infix] <expression> [<expression> ...]`
//!
//! For each argument, prints `<input>\t<canonical-ast>` when it is a valid SPDX
//! license expression, or `<input>\tINVALID` otherwise. With `--infix` the
//! second column is the canonical infix form instead (`MIT OR Apache-2.0`).
//! Exits non-zero if any input is invalid, so it works as a batch validator
//! for license fields.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    let infix = args.get(1).is_some_and(|a| a == "--infix");
    if infix {
        args.remove(1);
    }
    if args.len() < 2 {
        eprintln!("usage: {} [--infix] <expression> [<expression> ...]", args[0]);
        return ExitCode::from(2);
    }
    let mut ok = true;
    for s in &args[1..] {
        match spdx::parse(s) {
            Ok(e) => println!("{}\t{}", s, if infix { e.infix() } else { e.canonical() }),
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
