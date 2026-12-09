//! `jsonpatch` CLI: apply a JSON Patch (RFC 6902) or JSON Merge Patch
//! (RFC 7386) to a JSON document.
//!
//! Usage:
//!   jsonpatch patch '<document-json>' '<patch-json>'    # RFC 6902
//!   jsonpatch merge '<document-json>' '<patch-json>'    # RFC 7386
//!
//! Prints the result (compact JSON) on success, or the error on stderr. Exit
//! status is 0 on success, 1 on a patch error, 2 on bad usage.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 || (args[1] != "patch" && args[1] != "merge") {
        eprintln!("usage: jsonpatch <patch|merge> '<document-json>' '<patch-json>'");
        return ExitCode::from(2);
    }
    let result = match args[1].as_str() {
        "patch" => jsonpatch::patch_str(&args[2], &args[3]),
        _ => jsonpatch::merge_patch_str(&args[2], &args[3]),
    };
    match result {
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
