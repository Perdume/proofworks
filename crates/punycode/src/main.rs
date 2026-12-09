//! `punycode` CLI: RFC 3492 transcoding.
//!
//! Usage:
//!   punycode enc        UTF-8 stdin   -> punycode text (stdout)
//!   punycode dec        punycode stdin -> UTF-8 text    (stdout)
//!
//! Trailing newlines on stdin are ignored. A decode error exits non-zero with
//! the reason on stderr.
use std::io::Write;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
punycode - RFC 3492 Punycode (Bootstring), matching CPython and punycode.js

usage:
  punycode enc    encode UTF-8 text from standard input
  punycode dec    decode Punycode from standard input to UTF-8

Trailing newlines on standard input are ignored. Labels are bare Punycode,
without the xn-- prefix.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 the input does not transcode, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let mode = match args.as_slice() {
        [m] if m == "enc" || m == "dec" => m.clone(),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (enc or dec)")
        }
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let input = cli::read_stdin_text(USAGE);
    let input = input.trim_end_matches(['\n', '\r']);
    let r = if mode == "enc" {
        punycode::encode(input)
    } else {
        punycode::decode(input)
    };
    match r {
        Ok(s) => {
            let _ = writeln!(std::io::stdout().lock(), "{s}");
        }
        Err(e) => {
            eprintln!("punycode: {e}");
            std::process::exit(cli::EXIT_FAIL);
        }
    }
}
