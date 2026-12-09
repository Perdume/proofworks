//! `cbor` CLI: decode a hex-encoded CBOR item and print its diagnostic
//! notation, or re-encode it in Core Deterministic form.
//!
//! Usage:
//!   cbor diag  <hex>   # print diagnostic notation of the decoded item
//!   cbor canon <hex>   # print the deterministic re-encoding as hex
//!
//! Exit status is 0 on success, 1 on bad hex or a decode error, 2 on bad usage.

use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
cbor - CBOR (RFC 8949) decoder and Core Deterministic encoder

usage:
  cbor diag [HEX]     print the diagnostic notation of the decoded item
  cbor canon [HEX]    print the Core Deterministic re-encoding as hex

HEX is one CBOR data item in hex. Without HEX, the hex is read from standard
input (surrounding whitespace ignored).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 invalid hex or CBOR, 2 usage or I/O error
";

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
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let (cmd, hex) = match args.as_slice() {
        [c, h] => (c.as_str(), h.clone()),
        [c] => (c.as_str(), String::from_utf8_lossy(&cli::read_stdin(USAGE)).into_owned()),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (diag or canon)")
        }
        _ => cli::usage_error("too many arguments"),
    };
    if cmd != "diag" && cmd != "canon" {
        cli::usage_error(format_args!("unknown command '{cmd}' (want diag or canon)"));
    }
    let Some(bytes) = from_hex(&hex) else {
        eprintln!("cbor: invalid hex");
        return ExitCode::from(1);
    };
    match cbor::decode(&bytes) {
        Ok(v) => {
            if cmd == "diag" {
                println!("{}", cbor::diagnostic(&v));
            } else {
                println!("{}", to_hex(&cbor::encode(&v)));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("cbor: decode error: {e:?}");
            ExitCode::from(1)
        }
    }
}
