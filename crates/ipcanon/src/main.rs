//! `ipcanon` CLI: read one IP address or CIDR prefix per line from stdin, print
//! its canonical form, or `invalid` for lines that do not parse. A line with a
//! `/` is treated as a strict CIDR prefix (host bits must be zero).
use std::io::{self, BufRead, Write};

fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let result = if s.contains('/') {
            ipcanon::canonical_prefix(s)
        } else {
            ipcanon::canonical(s)
        };
        match result {
            Some(c) => {
                let _ = writeln!(out, "{c}");
            }
            None => {
                let _ = writeln!(out, "invalid");
            }
        }
    }
}
