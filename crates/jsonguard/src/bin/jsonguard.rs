//! `jsonguard` CLI: strict-parse a JSON document, or detect cross-parser
//! divergence hazards.
//!
//!   jsonguard parse  '{"n": 1}'      # strict RFC 8259; prints OK or the error
//!   jsonguard detect '{"n": 1e999}'  # prints hazards, exit 1 if any
//!
//! With no document argument, reads all of stdin.

use std::io::Read;

use jsonguard::{hazards, parse};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: jsonguard parse|detect <json>");
        std::process::exit(2);
    }
    let cmd = args[0].as_str();
    let doc = if args.len() > 1 {
        args[1].clone().into_bytes()
    } else {
        let mut b = Vec::new();
        std::io::stdin().read_to_end(&mut b).ok();
        b
    };
    match cmd {
        "parse" => match parse(&doc) {
            Ok(_) => println!("OK: valid JSON (RFC 8259)"),
            Err(e) => {
                println!("ERROR: {:?} at byte {}", e.kind, e.pos);
                std::process::exit(1);
            }
        },
        "detect" => {
            let hz = hazards(&doc);
            if hz.is_empty() {
                println!("ok: no cross-parser divergence (Go/Python/Node agree)");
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
