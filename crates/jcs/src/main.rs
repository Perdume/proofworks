//! `jcs` CLI: read a JSON document from the argument (or stdin) and print its
//! RFC 8785 canonical form. Exit 0 on success, 1 for a document that has none,
//! 2 on usage.

use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
jcs - RFC 8785 JSON Canonicalization Scheme (official test vectors pass)

usage:
  jcs [JSON]

Prints the canonical form of the JSON document: sorted keys (UTF-16 order),
ECMAScript number formatting, no insignificant whitespace. Without JSON, the
document is read from standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

A document has no canonical form, and nothing is printed, when it is not
JSON, when it holds what the scheme's data model (I-JSON) has no place for (a
number outside the doubles, a surrogate without its pair, an object that names
a member twice), or when it is nested deeper than 128 levels.

exit status: 0 success, 1 the document has no canonical form, 2 usage or
I/O error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let input = match args.as_slice() {
        [doc] => doc.clone(),
        [] => cli::read_stdin_text(USAGE),
        _ => cli::usage_error("too many arguments (quote the JSON document)"),
    };
    match jcs::canonicalize(&input) {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("jcs: no canonical form: {e}");
            ExitCode::from(1)
        }
    }
}
