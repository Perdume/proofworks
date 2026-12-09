//! `mimeword` CLI: decode RFC 2047 header values from stdin (one per line).
//!
//! Each input line is decoded; every segment is printed as
//! `<charset-or-->\t<decoded-bytes, UTF-8 lossy>`.
use std::io::{self, BufRead, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
mimeword - RFC 2047 encoded-word decoder, matching Python email.header.decode_header

usage:
  mimeword [decode]

Reads one header value per line from standard input. For each value, prints
one line per segment, CHARSET<TAB>TEXT (charset '-' for unencoded text, text
as UTF-8 with invalid bytes replaced), or 'error: REASON', then a line '--'.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success (errors are reported in the output), 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    match args.as_slice() {
        [] => {}
        [m] if m == "decode" => {}
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    }
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    let out = io::stdout();
    let mut out = out.lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        match mimeword::decode_header(line.as_bytes()) {
            Ok(segs) => {
                for s in segs {
                    let cs = s.charset.as_deref().unwrap_or("-");
                    let _ = writeln!(out, "{cs}\t{}", String::from_utf8_lossy(&s.bytes));
                }
            }
            Err(e) => {
                let _ = writeln!(out, "error: {e:?}");
            }
        }
        let _ = writeln!(out, "--");
    }
}
