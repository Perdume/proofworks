//! `base85` CLI: read raw bytes from stdin, write the encoding (or decode).
//!
//! Usage:
//!   base85 a85           Ascii85-encode stdin
//!   base85 a85d          Ascii85-decode stdin
//!   base85 b85           base85/RFC 1924-encode stdin
//!   base85 b85d          base85/RFC 1924-decode stdin
use std::io::{self, Read, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut data = Vec::new();
    if io::stdin().read_to_end(&mut data).is_err() {
        std::process::exit(1);
    }
    let out = io::stdout();
    let mut out = out.lock();
    match mode.as_str() {
        "a85" => {
            let _ = writeln!(out, "{}", base85::ascii85_encode(&data));
        }
        "b85" => {
            let _ = writeln!(out, "{}", base85::base85_encode(&data));
        }
        "a85d" | "b85d" => {
            let text = String::from_utf8_lossy(&data);
            let text = text.trim_end_matches(['\r', '\n']);
            let res = if mode == "a85d" {
                base85::ascii85_decode(text)
            } else {
                base85::base85_decode(text)
            };
            match res {
                Ok(bytes) => {
                    let _ = out.write_all(&bytes);
                }
                Err(e) => {
                    eprintln!("decode error: {e:?}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: base85 <a85|a85d|b85|b85d>  (bytes on stdin)");
            std::process::exit(2);
        }
    }
}
