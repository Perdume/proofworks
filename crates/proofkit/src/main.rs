//! The `proofkit` binary: a thin shell around [`proofkit::cli::run`].

#![forbid(unsafe_code)]

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.into_string() {
            Ok(arg) => args.push(arg),
            Err(_) => {
                eprintln!("proofkit: arguments must be UTF-8; pass other bytes on standard input");
                return ExitCode::from(proofkit::cli::EXIT_USAGE);
            }
        }
    }
    let tty = io::stdout().is_terminal();
    let color = tty && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) && std::env::var_os("TERM").is_none_or(|v| v != "dumb");
    let terminal = proofkit::cli::Terminal { stdin_tty: io::stdin().is_terminal(), tty, color };
    let mut out = io::BufWriter::new(io::stdout().lock());
    let code = proofkit::cli::run(&args, &mut io::stdin().lock(), &mut out, &mut io::stderr().lock(), &terminal);
    // A reader that went away (`| head`) is not our failure.
    let _ = out.flush();
    ExitCode::from(code)
}
