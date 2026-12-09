//! `httpdate` CLI.
//!
//! Usage:
//!   httpdate parse    HTTP dates on stdin -> Unix timestamp (or `invalid`)
//!   httpdate canon     HTTP dates on stdin -> canonical IMF-fixdate (or `invalid`)
//!   httpdate format    Unix timestamps on stdin -> IMF-fixdate
use std::io::{self, BufRead, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
httpdate - RFC 9110 HTTP-date parser and formatter, matching Go net/http.ParseTime

usage:
  httpdate parse     HTTP dates -> Unix timestamp, or 'invalid'
  httpdate canon     HTTP dates -> canonical IMF-fixdate, or 'invalid'
  httpdate format    Unix timestamps -> IMF-fixdate, or 'invalid'

Reads one value per line from standard input and prints one line per value.
All three HTTP-date forms are read: IMF-fixdate, RFC 850 and asctime.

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
            "parse" => match httpdate::parse(line) {
                Some(t) => t.to_string(),
                None => "invalid".into(),
            },
            "canon" => httpdate::canonical(line).unwrap_or_else(|| "invalid".into()),
            _ => match line.trim().parse::<i64>() {
                Ok(t) => httpdate::format(t),
                Err(_) => "invalid".into(),
            },
        };
        let _ = writeln!(out, "{s}");
    }
}
