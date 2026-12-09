//! `floatparse` CLI: strict-parse a float string, or detect cross-parser
//! divergence hazards.
//!
//!   floatparse parse  '0x1p4'     # strict; prints the canonical f64 or the error
//!   floatparse detect '1.5abc'    # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use std::io::Read;

use floatparse::{hazards, parse_strict};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: floatparse parse|detect <string>");
        std::process::exit(2);
    }
    let cmd = args[0].as_str();
    let s = if args.len() > 1 {
        args[1].clone()
    } else {
        let mut b = String::new();
        std::io::stdin().read_to_string(&mut b).ok();
        b.trim_end_matches(['\n', '\r']).to_string()
    };
    match cmd {
        "parse" => match parse_strict(s.as_bytes()) {
            Ok(v) => println!("{v}"),
            Err(e) => {
                println!("ERROR: {e:?}");
                std::process::exit(1);
            }
        },
        "detect" => {
            let hz = hazards(s.as_bytes());
            if hz.is_empty() {
                println!("ok: no cross-parser divergence (Go/Python/Node/C agree)");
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
