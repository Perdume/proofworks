//! The `proofkit` binary: a thin shell around [`proofkit::cli::run`], and
//! around [`proofkit::tools::run`] for `proofkit <tool> ARGS`.

#![forbid(unsafe_code)]

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

/// The stack the command line runs on. The main thread's own is 8 MiB on
/// Linux and macOS and 1 MiB on Windows; with one size everywhere, a file
/// that is checked on one system is checked on every other.
const STACK_BYTES: usize = 64 << 20;

fn main() -> ExitCode {
    // `proofkit globdiff ARGS`: a developer tool of the workspace, run as its
    // own binary would run (same arguments, output and exit status, on the
    // main thread).
    if let Some(name) = std::env::args_os().nth(1).and_then(|word| word.into_string().ok()) {
        if let Some(code) = proofkit::tools::run(&name) {
            return code;
        }
    }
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
    let run = move || {
        let tty = io::stdout().is_terminal();
        let color = tty && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) && std::env::var_os("TERM").is_none_or(|v| v != "dumb");
        // Claude Code names the project of an MCP server it starts.
        let project_dir = std::env::var("CLAUDE_PROJECT_DIR").ok().filter(|dir| !dir.is_empty());
        let terminal = proofkit::cli::Terminal { stdin_tty: io::stdin().is_terminal(), tty, color, project_dir };
        let mut out = io::BufWriter::new(io::stdout().lock());
        let code = proofkit::cli::run(&args, &mut io::stdin().lock(), &mut out, &mut io::stderr().lock(), &terminal);
        // A reader that went away (`| head`) is not our failure.
        let _ = out.flush();
        code
    };
    match std::thread::Builder::new().stack_size(STACK_BYTES).spawn(run) {
        // A panic has already printed its message; 101 is what Rust exits with for one.
        Ok(thread) => ExitCode::from(thread.join().unwrap_or(101)),
        Err(error) => {
            eprintln!("proofkit: cannot start: {error}");
            ExitCode::from(proofkit::cli::EXIT_USAGE)
        }
    }
}
