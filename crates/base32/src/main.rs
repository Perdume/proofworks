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
use std::io::Write;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
base32 - strict RFC 4648 base32 and base32hex (canonical form only)

usage:
  base32 enc       encode standard input as base32
  base32 dec       decode base32 from standard input
  base32 hexenc    encode standard input as base32hex
  base32 hexdec    decode base32hex from standard input

Decoding accepts only the canonical form: non-canonical padding or non-zero
trailing bits are rejected. Trailing newlines are ignored when decoding.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 the input is not canonical base32, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let mode = match args.as_slice() {
        [m] if matches!(m.as_str(), "enc" | "dec" | "hexenc" | "hexdec") => m.clone(),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (enc, dec, hexenc or hexdec)")
        }
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let input = cli::read_stdin(USAGE);
    let out = std::io::stdout();
    let mut out = out.lock();
    match mode.as_str() {
        "enc" => {
            let _ = writeln!(out, "{}", base32::encode(&input));
        }
        "hexenc" => {
            let _ = writeln!(out, "{}", base32::encode_hex(&input));
        }
        _ => {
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
                    std::process::exit(cli::EXIT_FAIL);
                }
            }
        }
    }
}
