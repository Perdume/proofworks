//! `base32` CLI: strict RFC 4648 base32 / base32hex.
//!
//! Usage:
//!   base32 enc            raw stdin  -> base32 text  (stdout)
//!   base32 dec            base32 stdin -> raw bytes  (stdout)
//!   base32 hexenc         raw stdin  -> base32hex text
//!   base32 hexdec         base32hex stdin -> raw bytes
//!
//! Decoding is strict (canonical form only); a non-canonical input exits
//! non-zero with the reason on stderr.
use std::io::{Read, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut input = Vec::new();
    if std::io::stdin().read_to_end(&mut input).is_err() {
        eprintln!("base32: cannot read stdin");
        std::process::exit(2);
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    match mode.as_str() {
        "enc" => {
            let _ = writeln!(out, "{}", base32::encode(&input));
        }
        "hexenc" => {
            let _ = writeln!(out, "{}", base32::encode_hex(&input));
        }
        "dec" | "hexdec" => {
            let text = String::from_utf8_lossy(&input);
            let text = text.trim_end_matches(['\n', '\r']);
            let r = if mode == "dec" {
                base32::decode(text)
            } else {
                base32::decode_hex(text)
            };
            match r {
                Ok(bytes) => {
                    let _ = out.write_all(&bytes);
                }
                Err(e) => {
                    eprintln!("base32: {e}");
                    std::process::exit(1);
                }
            }
        }
        _ => {
            eprintln!("usage: base32 <enc|dec|hexenc|hexdec>  (data on stdin)");
            std::process::exit(2);
        }
    }
}
