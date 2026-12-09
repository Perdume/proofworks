//! `ipcanon` CLI: read one IP address or CIDR prefix per line from stdin, print
//! its canonical form, or `invalid` for lines that do not parse. A line with a
//! `/` is treated as a strict CIDR prefix (host bits must be zero).
use std::io::{self, BufRead, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
ipcanon - strict IPv4/IPv6 parser and RFC 5952 canonical text, matching CPython ipaddress and Go net/netip

usage:
  ipcanon [ADDRESS...]

Prints the canonical form of each IP address or CIDR prefix, or 'invalid'.
A value with '/' is a strict CIDR prefix (host bits must be zero). With no
ADDRESS, reads one value per line from standard input (blank lines skipped).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success (invalid values are reported in the output), 2 usage or I/O error
";

fn canon(s: &str) -> String {
    let result = if s.contains('/') {
        ipcanon::canonical_prefix(s)
    } else {
        ipcanon::canonical(s)
    };
    result.unwrap_or_else(|| "invalid".to_string())
}

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let stdout = io::stdout();
    let mut out = stdout.lock();
    if !args.is_empty() {
        for a in &args {
            let _ = writeln!(out, "{}", canon(a.trim()));
        }
        return;
    }
    cli::stdin_or_usage(USAGE);
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let _ = writeln!(out, "{}", canon(s));
    }
}
