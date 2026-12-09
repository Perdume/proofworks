//! `mimeword` CLI: decode RFC 2047 header values from stdin (one per line).
//!
//! Each input line is decoded; every segment is printed as
//! `<charset-or-->\t<decoded-bytes, UTF-8 lossy>`.
use std::io::{self, BufRead, Write};

fn main() {
    let stdin = io::stdin();
    let out = io::stdout();
    let mut out = out.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        match mimeword::decode_header(line.as_bytes()) {
            Ok(segs) => {
                for s in segs {
                    let cs = s.charset.as_deref().unwrap_or("-");
                    let _ = writeln!(out, "{cs}\t{}", String::from_utf8_lossy(&s.bytes));
                }
            }
            Err(e) => {
                let _ = writeln!(out, "error: {e:?}");
            }
        }
        let _ = writeln!(out, "--");
    }
}
