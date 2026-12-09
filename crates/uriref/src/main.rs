//! `uriref` CLI: resolve references against a base.
//!
//! Usage:
//!   uriref <base>      read one reference per line from stdin, print each
//!                      resolved against <base> (RFC 3986 §5.2, strict).
//!
//! If <base> has no scheme (not an absolute URI) the program exits non-zero.
use std::io::{self, BufRead, Write};

fn main() {
    let base = match std::env::args().nth(1) {
        Some(b) => b,
        None => {
            eprintln!("usage: uriref <base>   (references on stdin, one per line)");
            std::process::exit(2);
        }
    };
    if uriref::resolve(&base, "").is_none() {
        eprintln!("uriref: base {base:?} is not an absolute URI (no scheme)");
        std::process::exit(2);
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        match uriref::resolve(&base, &line) {
            Some(r) => {
                let _ = writeln!(out, "{r}");
            }
            None => {
                let _ = writeln!(out, "invalid");
            }
        }
    }
}
