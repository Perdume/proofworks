//! `cbor` CLI: decode a hex-encoded CBOR item and print its diagnostic
//! notation, or re-encode it in Core Deterministic form.
//!
//! Usage:
//!   cbor diag  <hex>   # print diagnostic notation of the decoded item
//!   cbor canon <hex>   # print the deterministic re-encoding as hex
//!
//! Exit status is 0 on success, 1 on a decode error, 2 on bad usage.

use std::process::ExitCode;

fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    let nib = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut i = 0;
    while i < b.len() {
        out.push((nib(b[i])? << 4) | nib(b[i + 1])?);
        i += 2;
    }
    Some(out)
}

fn to_hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for byte in b {
        s.push_str(&format!("{byte:02x}"));
    }
    s
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: cbor <diag|canon> <hex>");
        return ExitCode::from(2);
    }
    let bytes = match from_hex(&args[2]) {
        Some(b) => b,
        None => {
            eprintln!("invalid hex");
            return ExitCode::from(2);
        }
    };
    match cbor::decode(&bytes) {
        Ok(v) => {
            match args[1].as_str() {
                "diag" => println!("{}", cbor::diagnostic(&v)),
                "canon" => println!("{}", to_hex(&cbor::encode(&v))),
                other => {
                    eprintln!("unknown command {other:?} (want diag or canon)");
                    return ExitCode::from(2);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("decode error: {e:?}");
            ExitCode::from(1)
        }
    }
}
