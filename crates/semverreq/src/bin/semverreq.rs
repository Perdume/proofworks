//! CLI: `semverreq <range> <version> [<version> ...]`
//!
//! Prints `<version>\t<satisfies>` for each version against the npm range, and
//! exits non-zero if the range is invalid.

use std::process::ExitCode;

use semverreq::{satisfies, valid_range};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: {} <range> <version> [<version> ...]", args[0]);
        return ExitCode::from(2);
    }
    let range = &args[1];
    if !valid_range(range) {
        eprintln!("invalid range: {}", range);
        return ExitCode::from(2);
    }
    for v in &args[2..] {
        println!("{}\t{}", v, satisfies(v, range));
    }
    ExitCode::SUCCESS
}
