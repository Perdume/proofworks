//! Prints, for each hex-encoded document on stdin, the same tab-separated
//! fields as research/hclguard/oracle/oracle.go.txt. Used by the differential
//! scripts in research/hclguard/.
use std::io::{BufRead, Write};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let src = unhex(line.unwrap().trim());
        writeln!(out, "{}", hclguard::canon::oracle_line(&src)).unwrap();
    }
}
