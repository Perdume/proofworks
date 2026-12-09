//! `httpdate` CLI.
//!
//! Usage:
//!   httpdate parse    HTTP dates on stdin -> Unix timestamp (or `invalid`)
//!   httpdate canon     HTTP dates on stdin -> canonical IMF-fixdate (or `invalid`)
//!   httpdate format    Unix timestamps on stdin -> IMF-fixdate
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
            "parse" => match httpdate::parse(line) {
                Some(t) => t.to_string(),
                None => "invalid".into(),
            },
            "canon" => httpdate::canonical(line).unwrap_or_else(|| "invalid".into()),
            "format" => match line.trim().parse::<i64>() {
                Ok(t) => httpdate::format(t),
                Err(_) => "invalid".into(),
            },
            _ => {
                eprintln!("usage: httpdate <parse|canon|format>  (one per line on stdin)");
                std::process::exit(2);
            }
        };
        let _ = writeln!(out, "{s}");
    }
}
