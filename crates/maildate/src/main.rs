//! `maildate` CLI.
//!
//! Usage (one value per line on stdin):
//!   maildate parse    RFC 5322 Date: -> Unix timestamp (or `invalid`)
//!   maildate canon     RFC 5322 Date: -> canonical UTC date-time (or `invalid`)
//!   maildate format    Unix timestamps -> RFC 5322 date-time (UTC)
use std::io::{self, BufRead, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
maildate - RFC 5322 email Date: parser, matching Python email.utils

usage:
  maildate parse     Date: values -> Unix timestamp, or 'invalid'
  maildate canon     Date: values -> canonical UTC date-time, or 'invalid'
  maildate format    Unix timestamps -> RFC 5322 date-time (UTC), or 'invalid'

Reads one value per line from standard input and prints one line per value.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success (invalid values are reported in the output), 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let mode = match args.as_slice() {
        [m] if matches!(m.as_str(), "parse" | "canon" | "format") => m.clone(),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (parse, canon or format)")
        }
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    };
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim_end_matches(['\r', '\n']);
        let s = match mode.as_str() {
            "parse" => match maildate::parse(line) {
                Some(t) => t.to_string(),
                None => "invalid".into(),
            },
            "canon" => maildate::canonical(line).unwrap_or_else(|| "invalid".into()),
            _ => match line.trim().parse::<i64>() {
                Ok(t) => maildate::format(t),
                Err(_) => "invalid".into(),
            },
        };
        let _ = writeln!(out, "{s}");
    }
}
