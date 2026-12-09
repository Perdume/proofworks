//! CLI: `purl <purl> [<purl> ...]`
//!
//! For each argument, prints `<input>\t<canonical>` when it is a valid Package
//! URL, or `<input>\tINVALID: <reason>` otherwise. Exits non-zero if any input
//! is invalid, so it doubles as a batch validator in scripts.

use std::process::ExitCode;

use purl::PackageUrl;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: {} <purl> [<purl> ...]", args[0]);
        return ExitCode::from(2);
    }
    let mut ok = true;
    for s in &args[1..] {
        match PackageUrl::parse(s) {
            Ok(p) => println!("{}\t{}", s, p.canonical()),
            Err(e) => {
                ok = false;
                println!("{}\tINVALID: {}", s, e);
            }
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
