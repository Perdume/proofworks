//! `uriref` CLI: resolve references against a base.
//!
//! Usage:
//!   uriref <base>      read one reference per line from stdin, print each
//!                      resolved against <base> (RFC 3986 §5.2, strict).
//!
//! If <base> has no scheme (not an absolute URI) the program exits non-zero.
use std::io::{self, BufRead, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
uriref - RFC 3986 reference resolution (section 5.2, strict), matching Go net/url

usage:
  uriref BASE [REFERENCE...]

Resolves each REFERENCE against BASE, which must be an absolute URI, and
prints the result, or 'invalid'. With no REFERENCE, reads one reference per
line from standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 2 usage error (including a BASE without a scheme) or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let Some(base) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing BASE")
    };
    if uriref::resolve(base, "").is_none() {
        cli::usage_error(format_args!("base {base:?} is not an absolute URI (no scheme)"));
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut emit = |r: &str| {
        let s = uriref::resolve(base, r).unwrap_or_else(|| "invalid".to_string());
        let _ = writeln!(out, "{s}");
    };
    if args.len() > 1 {
        args[1..].iter().for_each(|r| emit(r));
        return;
    }
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        emit(&line);
    }
}
