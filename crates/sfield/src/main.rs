//! `sfield` CLI: parse an HTTP Structured Field value and print its canonical
//! form, or report a parse error.
//!
//! Usage:
//!   sfield <item|list|dict> '<field value>'
//!
//! Exit status is 0 on a valid value, 1 on a parse error, 2 on bad usage.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: sfield <item|list|dict> '<field value>'");
        return ExitCode::from(2);
    }
    let input = args[2].as_str();
    let canonical = match args[1].as_str() {
        "item" => sfield::parse_item(input).and_then(|v| sfield::serialize_item(&v)),
        "list" => sfield::parse_list(input).and_then(|v| sfield::serialize_list(&v)),
        "dict" | "dictionary" => {
            sfield::parse_dictionary(input).and_then(|v| sfield::serialize_dictionary(&v))
        }
        other => {
            eprintln!("unknown field type {other:?} (want item, list or dict)");
            return ExitCode::from(2);
        }
    };
    match canonical {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("parse error: {e:?}");
            ExitCode::from(1)
        }
    }
}
