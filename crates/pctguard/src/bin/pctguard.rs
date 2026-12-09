//! `pctguard` CLI: strict percent-decode, or detect cross-decoder hazards.
//!
//!   pctguard decode '%2e%2e%2f'   # strict; prints decoded bytes as %XX-safe text or error
//!   pctguard detect '%C0%80'      # prints hazards, exit 1 if any
//!
//! With no argument, reads one line from stdin.

use std::io::Read;

use pctguard::{decode_strict, hazards};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: pctguard decode|detect <string>");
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
            Ok(bytes) => match String::from_utf8(bytes.clone()) {
                Ok(text) => println!("{text}"),
                Err(_) => {
                    // not UTF-8: show as hex so the bytes are unambiguous
                    let mut h = String::new();
                    for b in bytes {
                        h.push_str(&format!("{b:02x}"));
                    }
                    println!("(non-UTF-8 bytes) {h}");
                }
            },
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
