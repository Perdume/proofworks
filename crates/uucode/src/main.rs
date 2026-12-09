//! Tiny CLI around the `uucode` crate.
//!
//!   uucode encode [name]   read bytes from stdin, write a uuencode file
//!   uucode decode          read a uuencode file from stdin, write the bytes

use std::io::{self, Read, Write};

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();

    match mode.as_str() {
        "encode" | "enc" | "e" => {
            let name = args.next().unwrap_or_else(|| "-".to_string());
            let mut data = Vec::new();
            if io::stdin().read_to_end(&mut data).is_err() {
                eprintln!("uucode: could not read stdin");
                std::process::exit(2);
            }
            let text = uucode::uuencode(&data, 0o644, &name, false);
            let _ = io::stdout().write_all(text.as_bytes());
        }
        "decode" | "dec" | "d" => {
            let mut text = String::new();
            if io::stdin().read_to_string(&mut text).is_err() {
                eprintln!("uucode: could not read stdin");
                std::process::exit(2);
            }
            match uucode::uudecode(&text) {
                Ok(f) => {
                    let _ = io::stdout().write_all(&f.data);
                }
                Err(e) => {
                    eprintln!("uucode: decode error: {e:?}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: uucode <encode [name]|decode>   (bytes on stdin)");
            std::process::exit(2);
        }
    }
}
