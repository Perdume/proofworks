//! Tiny CLI around the `uucode` crate.
//!
//!   uucode encode [name]   read bytes from stdin, write a uuencode file
//!   uucode decode          read a uuencode file from stdin, write the bytes

use std::io::{self, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
uucode - uuencode and uudecode, byte-exact with Python binascii b2a_uu/a2b_uu

usage:
  uucode encode [NAME]    uuencode standard input as a begin/end file (mode 644)
  uucode decode           decode a uuencode file from standard input

NAME is the file name written on the begin line (default -).
enc, e, dec and d are short forms of the commands.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 the input does not decode, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let Some(mode) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (encode or decode)")
    };

    match mode.as_str() {
        "encode" | "enc" | "e" => {
            if args.len() > 2 {
                cli::usage_error("too many arguments");
            }
            let name = args.get(1).map_or("-", String::as_str);
            let data = cli::read_stdin(USAGE);
            let text = uucode::uuencode(&data, 0o644, name, false);
            let _ = io::stdout().write_all(text.as_bytes());
        }
        "decode" | "dec" | "d" => {
            if args.len() > 1 {
                cli::usage_error("too many arguments");
            }
            let text = cli::read_stdin_text(USAGE);
            match uucode::uudecode(&text) {
                Ok(f) => {
                    let _ = io::stdout().write_all(&f.data);
                }
                Err(e) => {
                    eprintln!("uucode: decode error: {e:?}");
                    std::process::exit(cli::EXIT_FAIL);
                }
            }
        }
        m => cli::usage_error(format_args!("unknown command '{m}'")),
    }
}
