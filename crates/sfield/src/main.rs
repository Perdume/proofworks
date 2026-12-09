//! `sfield` CLI: parse an HTTP Structured Field value and print its canonical
//! form, or report a parse error.
//!
//! Usage:
//!   sfield <item|list|dict> '<field value>'
//!
//! Exit status is 0 on a valid value, 1 on a parse error, 2 on bad usage.

use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
sfield - HTTP Structured Field Values (RFC 8941), official httpwg suite passes

usage:
  sfield item VALUE    parse an Item and print its canonical serialization
  sfield list VALUE    parse a List
  sfield dict VALUE    parse a Dictionary (also: dictionary)

Without VALUE, one field value is read from standard input (a trailing
newline is ignored).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 valid value, 1 parse error, 2 usage or I/O error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let (kind, input) = match args.as_slice() {
        [k, v] => (k.as_str(), v.clone()),
        [k] => {
            let s = cli::read_stdin_text(USAGE);
            (k.as_str(), s.trim_end_matches(['\n', '\r']).to_string())
        }
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing field type (item, list or dict)")
        }
        _ => cli::usage_error("too many arguments (quote the field value)"),
    };
    let canonical = match kind {
        "item" => sfield::parse_item(&input).and_then(|v| sfield::serialize_item(&v)),
        "list" => sfield::parse_list(&input).and_then(|v| sfield::serialize_list(&v)),
        "dict" | "dictionary" => {
            sfield::parse_dictionary(&input).and_then(|v| sfield::serialize_dictionary(&v))
        }
        other => cli::usage_error(format_args!("unknown field type '{other}' (want item, list or dict)")),
    };
    match canonical {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("sfield: parse error: {e:?}");
            ExitCode::from(1)
        }
    }
}
