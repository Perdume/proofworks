//! `punycode` CLI: RFC 3492 transcoding.
//!
//! Usage:
//!   punycode enc        UTF-8 stdin   -> punycode text (stdout)
//!   punycode dec        punycode stdin -> UTF-8 text    (stdout)
//!
//! Trailing newlines on stdin are ignored. A decode error exits non-zero with
//! the reason on stderr.
use std::io::{Read, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        eprintln!("punycode: stdin is not UTF-8");
        std::process::exit(2);
    }
    let input = input.trim_end_matches(['\n', '\r']);
    let out = std::io::stdout();
    let mut out = out.lock();
    let r = match mode.as_str() {
        "enc" => punycode::encode(input),
        "dec" => punycode::decode(input),
        _ => {
            eprintln!("usage: punycode <enc|dec>  (data on stdin)");
            std::process::exit(2);
        }
    };
    match r {
        Ok(s) => {
            let _ = writeln!(out, "{s}");
        }
        Err(e) => {
            eprintln!("punycode: {e}");
            std::process::exit(1);
        }
    }
}
