//! `qprint` CLI: quoted-printable encode/decode of stdin (raw bytes).
//!
//! Usage:
//!   qprint enc           encode stdin (text mode, quotetabs=off)
//!   qprint enc-tabs      encode, quoting spaces and tabs
//!   qprint enc-header    encode in RFC 2047 "Q" header mode (space -> _)
//!   qprint enc-binary    encode in binary mode (\r and \n encoded)
//!   qprint dec           decode stdin
//!   qprint dec-header    decode in header mode (_ -> space)
use std::io::{self, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
qprint - quoted-printable (RFC 2045), byte-exact with Python binascii b2a_qp/a2b_qp

usage:
  qprint enc           encode standard input (text mode)
  qprint enc-tabs      encode, also quoting spaces and tabs
  qprint enc-header    encode in RFC 2047 \"Q\" header mode (space becomes _)
  qprint enc-binary    encode in binary mode (CR and LF encoded)
  qprint dec           decode standard input
  qprint dec-header    decode in header mode (_ becomes space)

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 2 usage or I/O error
";

const MODES: [&str; 6] = ["enc", "enc-tabs", "enc-header", "enc-binary", "dec", "dec-header"];

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let mode = match args.as_slice() {
        [m] if MODES.contains(&m.as_str()) => m.clone(),
        [] => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (enc, enc-tabs, enc-header, enc-binary, dec or dec-header)")
        }
        [m] => cli::usage_error(format_args!("unknown command '{m}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let data = cli::read_stdin(USAGE);
    let out = match mode.as_str() {
        "enc" => qprint::encode(&data, false, true, false),
        "enc-tabs" => qprint::encode(&data, true, true, false),
        "enc-header" => qprint::encode(&data, false, true, true),
        "enc-binary" => qprint::encode(&data, false, false, false),
        "dec" => qprint::decode(&data, false),
        _ => qprint::decode(&data, true),
    };
    let _ = io::stdout().lock().write_all(&out);
}
