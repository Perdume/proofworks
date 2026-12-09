//! Runs oracle-format cases (JSON Lines on stdin) through the engine and prints the
//! results in the oracle's format: `cargo run --example replay < cases.jsonl`.
#[path = "../tests/support/json.rs"]
mod json;
#[path = "../tests/support/cases.rs"]
mod cases;

use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let line = line.expect("stdin");
        if line.trim().is_empty() {
            continue;
        }
        let case = json::parse(&line).expect("case");
        let id = case.str("id");
        let o = cases::run(&case);
        writeln!(out, "{}", cases::result_line(&id, &o)).unwrap();
    }
}
