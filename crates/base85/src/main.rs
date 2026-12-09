//! `base85` CLI: read raw bytes from stdin, write the encoding (or decode).
//!
//! Usage:
//!   base85 a85           Ascii85-encode stdin
//!   base85 a85d          Ascii85-decode stdin
//!   base85 b85           base85/RFC 1924-encode stdin
//!   base85 b85d          base85/RFC 1924-decode stdin
use std::io::{self, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
base85 - Ascii85 and base85 (RFC 1924), byte-exact with Python base64 and Go encoding/ascii85

usage:
  base85 a85     Ascii85-encode standard input
  base85 a85d    Ascii85-decode standard input
  base85 b85     base85 (RFC 1924) encode standard input
  base85 b85d    base85 (RFC 1924) decode standard input

Trailing newlines are ignored when decoding.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 the input does not decode, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let mode = match args.as_slice() {
        [m] if matches!(m.as_str(), "a85" | "a85d" | "b85" | "b85d") => m.clone(),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (a85, a85d, b85 or b85d)")
        }
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let data = cli::read_stdin(USAGE);
    let out = io::stdout();
    let mut out = out.lock();
    match mode.as_str() {
        "a85" => {
            let _ = writeln!(out, "{}", base85::ascii85_encode(&data));
        }
        "b85" => {
            let _ = writeln!(out, "{}", base85::base85_encode(&data));
        }
        _ => {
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
                    eprintln!("base85: decode error: {e:?}");
                    std::process::exit(cli::EXIT_FAIL);
                }
            }
        }
    }
}
