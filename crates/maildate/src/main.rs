//! `maildate` CLI.
//!
//! Usage (one value per line on stdin):
//!   maildate parse    RFC 5322 Date: -> Unix timestamp (or `invalid`)
//!   maildate canon     RFC 5322 Date: -> canonical UTC date-time (or `invalid`)
//!   maildate format    Unix timestamps -> RFC 5322 date-time (UTC)
use std::io::{self, BufRead, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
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
            "format" => match line.trim().parse::<i64>() {
                Ok(t) => maildate::format(t),
                Err(_) => "invalid".into(),
            },
            _ => {
                eprintln!("usage: maildate <parse|canon|format>  (one per line on stdin)");
                std::process::exit(2);
            }
        };
        let _ = writeln!(out, "{s}");
    }
}
