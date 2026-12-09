//! `qsguard` CLI: parse a query string under a chosen policy, or detect
//! HTTP-parameter-pollution hazards.
//!
//!   qsguard parse  [--policy strict|go|python|node] 'a=1&b=2'
//!   qsguard detect 'a=1;b=2'
//!
//! With no query argument, reads one line from stdin.

use std::io::Read;
use qsguard::{diverges, hazards, parse, to_string_lossy, Policy};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: qsguard parse|detect [--policy strict|go|python|node] <query>");
        std::process::exit(2);
    }
    let cmd = args[0].as_str();
    let mut policy = Policy::strict();
    let mut query: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--policy" => {
                i += 1;
                policy = match args.get(i).map(|s| s.as_str()) {
                    Some("go") => Policy::go(),
                    Some("python") => Policy::python(),
                    Some("node") => Policy::node(),
                    Some("strict") | None => Policy::strict(),
                    Some(other) => {
                        eprintln!("unknown policy: {other}");
                        std::process::exit(2);
                    }
                };
            }
            other => query = Some(other.to_string()),
        }
        i += 1;
    }
    let q = query.unwrap_or_else(|| {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).ok();
        s.trim_end_matches(['\n', '\r']).to_string()
    });
    let qb = q.as_bytes();
    match cmd {
        "parse" => {
            let p = parse(qb, policy);
            if p.rejected_semicolon {
                println!("# note: a segment was rejected for containing ';'");
            }
            for (k, v) in &p.pairs {
                println!("{}\t{}", to_string_lossy(k), to_string_lossy(v));
            }
        }
        "detect" => {
            let hz = hazards(qb);
            if hz.is_empty() {
                println!("ok: no HPP divergence (Go/Python/Node agree: {})", !diverges(qb));
            } else {
                for h in hz {
                    println!("HAZARD\t{h:?}");
                }
                std::process::exit(1);
            }
        }
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    }
}
