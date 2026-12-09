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

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
jsonpatch - RFC 6902 JSON Patch and RFC 7386 JSON Merge Patch

usage:
  jsonpatch patch DOCUMENT PATCH    apply a JSON Patch (RFC 6902)
  jsonpatch merge DOCUMENT PATCH    apply a JSON Merge Patch (RFC 7386)

DOCUMENT and PATCH are JSON texts; '-' reads one of them from standard input.
Prints the patched document as compact JSON.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 invalid JSON or the patch does not apply, 2 usage or I/O error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let [cmd, doc, patch] = args.as_slice() else {
        if args.is_empty() {
            cli::stdin_or_usage(USAGE);
        }
        cli::usage_error("want: patch|merge DOCUMENT PATCH");
    };
    if cmd != "patch" && cmd != "merge" {
        cli::usage_error(format_args!("unknown command '{cmd}' (want patch or merge)"));
    }
    if doc == "-" && patch == "-" {
        cli::usage_error("only one of DOCUMENT and PATCH can be '-'");
    }
    let take = |s: &String| if s == "-" { cli::read_stdin_text(USAGE) } else { s.clone() };
    let (doc, patch) = (take(doc), take(patch));
    let result = if cmd == "patch" {
        jsonpatch::patch_str(&doc, &patch)
    } else {
        jsonpatch::merge_patch_str(&doc, &patch)
    };
    match result {
        Ok(v) => {
            println!("{}", jsonpatch::to_string(&v));
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("jsonpatch: patch error: {e:?}");
            ExitCode::from(1)
        }
    }
}
