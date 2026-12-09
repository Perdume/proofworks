//! `jsonpatch` CLI: apply a JSON Patch to a JSON document.
//!
//! Usage:
//!   jsonpatch '<document-json>' '<patch-json>'
//!
//! Prints the patched document (compact JSON) on success, or the error on
//! stderr. Exit status is 0 on success, 1 on a patch error, 2 on bad usage.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: jsonpatch '<document-json>' '<patch-json>'");
        return ExitCode::from(2);
    }
    match jsonpatch::patch_str(&args[1], &args[2]) {
        Ok(v) => {
            println!("{}", jsonpatch::to_string(&v));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("patch error: {e:?}");
            ExitCode::from(1)
        }
    }
}
