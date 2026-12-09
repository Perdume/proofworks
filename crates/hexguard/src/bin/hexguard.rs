//! `hexguard` CLI: strict-decode a hex string, or detect cross-decoder hazards.
//!
//!   hexguard decode 'deadbeef'    # strict; prints bytes as hex, or the error
//!   hexguard detect 'dead beef'   # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use std::io::Read;

use hexguard::{decode_strict, hazards};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: hexguard decode|detect <string>");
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
        "decode" => match decode_strict(s.as_bytes()) {
            Ok(bytes) => {
                let mut hexed = String::with_capacity(bytes.len() * 2);
                for b in bytes {
                    hexed.push_str(&format!("{b:02x}"));
                }
                println!("{hexed}");
            }
            Err(e) => {
                println!("ERROR: {e:?}");
                std::process::exit(1);
            }
        },
        "detect" => {
            let hz = hazards(s.as_bytes());
            if hz.is_empty() {
                println!("ok: no cross-decoder divergence (Go/Python/Node agree)");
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
