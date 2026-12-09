//! `ipcanon` CLI: read one IP address per line from stdin, print its RFC 5952
//! canonical form, or `invalid` for lines that do not parse.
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
        match ipcanon::canonical(s) {
            Some(c) => {
                let _ = writeln!(out, "{c}");
            }
            None => {
                let _ = writeln!(out, "invalid");
            }
        }
    }
}
