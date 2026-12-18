// Shared command-line conventions of every proofworks binary (CLI.md).
//
// This file is copied byte for byte into each crate as `src/cli_std.rs` and
// pulled into the binary with `#[path] mod cli;`, so every crate keeps zero
// dependencies. Edit `scripts/cli_std.rs`, then run `scripts/cli-sync.sh`;
// `scripts/cli-conformance.py` fails when a copy drifts.
//
// The same binary source is also compiled into proofkit's library, which
// runs it as a subcommand: `proofkit globdiff ARGS` runs globdiff's `main`
// (crates/proofkit/src/tools.rs). There this file is "hosted": [`args`] and
// [`args_os`] leave out the subcommand word, so the tool sees the arguments
// it sees as its own binary, and the usage text, `--version` and the "Try"
// line of a usage error name `proofkit globdiff`. A tool reads its
// arguments through [`args`] and [`args_os`], never `std::env` directly.
#![allow(dead_code)]

use std::ffi::OsString;
use std::fmt::Display;
use std::io::{IsTerminal, Read};
use std::process::exit;

/// Compiled into a library (proofkit's), not into the tool's own binary:
/// the tool runs as `proofkit <tool> ARGS`.
const HOSTED: bool = option_env!("CARGO_BIN_NAME").is_none();
/// The binary's name, as installed (`proofkit` when hosted).
pub const NAME: &str = match option_env!("CARGO_BIN_NAME") {
    Some(name) => name,
    None => env!("CARGO_PKG_NAME"),
};
/// The crate version, printed by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The program's arguments as `std::env::args_os()` gives them (the program
/// first), without the subcommand word when hosted.
pub fn args_os() -> std::vec::IntoIter<OsString> {
    let mut all: Vec<OsString> = std::env::args_os().collect();
    if HOSTED && all.len() > 1 {
        all.remove(1);
    }
    all.into_iter()
}

/// The program's arguments as `std::env::args()` gives them (the program
/// first), without the subcommand word when hosted. Panics, as
/// `std::env::args()` does, on an argument that is not UTF-8.
pub fn args() -> std::vec::IntoIter<String> {
    let all: Vec<String> =
        args_os().map(|a| a.into_string().unwrap_or_else(|a| panic!("argument is not valid Unicode: {a:?}"))).collect();
    all.into_iter()
}

/// The tool's name, the prefix of its messages: the binary, or the
/// subcommand when hosted (`globdiff`).
pub fn tool() -> String {
    if HOSTED {
        if let Some(word) = std::env::args_os().nth(1) {
            return word.to_string_lossy().into_owned();
        }
    }
    NAME.to_string()
}

/// How a user runs the tool: `globdiff`, or `proofkit globdiff` when hosted.
pub fn invocation() -> String {
    if HOSTED { format!("{NAME} {}", tool()) } else { NAME.to_string() }
}

/// The usage text as the user should read it: when hosted, a line or an
/// example that starts with the tool's name (`  globdiff match ...`,
/// `$ globdiff ...`, `usage: globdiff ...`, `globdiff: ...`) starts with
/// `proofkit globdiff`, and the lines that continue it, indented past the
/// name, move along with it.
pub fn usage_text(usage: &str) -> String {
    if !HOSTED {
        return usage.to_string();
    }
    let (tool, invocation) = (tool(), invocation());
    let gained = " ".repeat(invocation.len() - tool.len());
    let mut out = String::with_capacity(usage.len() + 1024);
    // The least indentation of a line that continues the last renamed line.
    let mut continued: Option<usize> = None;
    for line in usage.split_inclusive('\n') {
        let body = line.trim_start();
        let indent = &line[..line.len() - body.len()];
        let (prompt, rest) = ["$ ", "usage: ", "Usage: "]
            .into_iter()
            .find_map(|p| body.strip_prefix(p).map(|rest| (p, rest)))
            .unwrap_or(("", body));
        let named = rest
            .strip_prefix(tool.as_str())
            .is_some_and(|after| after.is_empty() || after.starts_with([' ', ':', '\n', '\r']));
        if named {
            out.push_str(indent);
            out.push_str(prompt);
            out.push_str(&invocation);
            out.push_str(&rest[tool.len()..]);
            continued = Some(indent.len() + prompt.len() + tool.len() + 1);
        } else if continued.is_some_and(|least| !body.trim_end().is_empty() && indent.len() >= least) {
            out.push_str(&gained);
            out.push_str(line);
        } else {
            out.push_str(line);
            continued = None;
        }
    }
    out
}

/// Success: the input is valid, the check passed, nothing was found.
pub const EXIT_OK: i32 = 0;
/// The answer is "no": the input was rejected, readers disagree, or findings
/// reached the `--fail-on` level.
pub const EXIT_FAIL: i32 = 1;
/// Usage error (unknown command or option, missing argument) or I/O failure.
pub const EXIT_USAGE: i32 = 2;

/// Handles `-h`/`--help` and `-V`/`--version` wherever they appear before
/// `--`, and exits. Call it first, before reading any input.
pub fn std_flags(usage: &str) {
    for a in args_os().skip(1) {
        if a == "--" {
            break;
        }
        if a == "-h" || a == "--help" {
            let usage = usage_text(usage);
            print!("{usage}");
            if !usage.ends_with('\n') {
                println!();
            }
            exit(EXIT_OK);
        }
        if a == "-V" || a == "--version" {
            println!("{} {VERSION}", invocation());
            exit(EXIT_OK);
        }
    }
}

/// Reports a usage error on stderr and exits 2.
pub fn usage_error(msg: impl Display) -> ! {
    eprintln!("{}: {msg}", tool());
    eprintln!("Try '{} --help'.", invocation());
    exit(EXIT_USAGE)
}

/// Reports an I/O (or other operational) failure on stderr and exits 2.
pub fn fatal(msg: impl Display) -> ! {
    eprintln!("{}: {msg}", tool());
    exit(EXIT_USAGE)
}

/// Rejects an argument that looks like a long option (`--name`) but is not
/// one this command knows. Use on positional arguments seen before `--`.
pub fn reject_option(arg: &str) {
    if arg.len() > 2 && arg.starts_with("--") {
        usage_error(format_args!("unknown option '{arg}'"));
    }
}

/// Splits arguments at the first `--`: arguments before it are checked with
/// [`reject_option`]; the `--` itself is dropped. Returns every operand.
pub fn operands(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut it = args.into_iter();
    for a in it.by_ref() {
        if a == "--" {
            break;
        }
        reject_option(&a);
        out.push(a);
    }
    out.extend(it);
    out
}

/// The program's arguments split into the boolean long options it knows
/// (`known`, e.g. `["--json"]`) and operands. `--` ends the options; any other
/// `--name` before it is a usage error.
pub fn flags_and_operands(known: &[&str]) -> (Vec<String>, Vec<String>) {
    let (mut flags, mut ops) = (Vec::new(), Vec::new());
    let mut it = args().skip(1);
    while let Some(a) = it.next() {
        if a == "--" {
            ops.extend(it.by_ref());
        } else if known.contains(&a.as_str()) {
            flags.push(a);
        } else {
            reject_option(&a);
            ops.push(a);
        }
    }
    (flags, ops)
}

/// The operands if there are any; otherwise one input per line of standard
/// input (CR before LF dropped, blank lines skipped).
pub fn operands_or_lines(ops: Vec<String>, usage: &str) -> Vec<String> {
    if !ops.is_empty() {
        return ops;
    }
    read_stdin_text(usage)
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// When standard input is a terminal, a program that is about to read its
/// input from it prints the usage on stderr and exits 2 instead of waiting.
pub fn stdin_or_usage(usage: &str) {
    if std::io::stdin().is_terminal() {
        let usage = usage_text(usage);
        eprint!("{usage}");
        if !usage.ends_with('\n') {
            eprintln!();
        }
        exit(EXIT_USAGE);
    }
}

/// Reads all of standard input as bytes (after [`stdin_or_usage`]).
pub fn read_stdin(usage: &str) -> Vec<u8> {
    stdin_or_usage(usage);
    let mut v = Vec::new();
    if let Err(e) = std::io::stdin().lock().read_to_end(&mut v) {
        fatal(format_args!("cannot read standard input: {e}"));
    }
    v
}

/// Reads all of standard input as UTF-8 text (after [`stdin_or_usage`]).
pub fn read_stdin_text(usage: &str) -> String {
    match String::from_utf8(read_stdin(usage)) {
        Ok(s) => s,
        Err(_) => fatal("standard input is not UTF-8"),
    }
}

/// `s` as a JSON string literal.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            // Valid in JSON, but line breaks to JavaScript and Python splitlines().
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                o.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Bytes as a JSON string literal (invalid UTF-8 becomes U+FFFD).
pub fn json_bytes(b: &[u8]) -> String {
    json_str(&String::from_utf8_lossy(b))
}

/// A `CamelCase` name (a `Debug` variant) in `kebab-case`, for rule ids:
/// `LeadingZeroOctal` becomes `leading-zero-octal`.
pub fn kebab(name: &str) -> String {
    let mut o = String::with_capacity(name.len() + 4);
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            if prev_lower {
                o.push('-');
            }
            o.push(c.to_ascii_lowercase());
            prev_lower = false;
        } else {
            o.push(c);
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        }
    }
    o
}

/// One finding as a JSON object, `{"rule", "severity", "message"}`. Severity
/// is `low`, `medium` or `high`; the rule id is `<tool>/<kebab-name>`.
pub fn finding_json(rule: &str, severity: &str, message: &str) -> String {
    format!("{{\"rule\":{},\"severity\":{},\"message\":{}}}", json_str(rule), json_str(severity), json_str(message))
}

/// One `--json` line for one input: `{"input", "ok", "findings": [...]}`
/// followed by the fields of `report`, a JSON object (`{}` or empty for none).
/// `findings` are [`finding_json`] objects. A report that already has an
/// `input`, `ok` or `findings` field must not be passed here.
pub fn json_line(input: &str, ok: bool, findings: &[String], report: &str) -> String {
    let head = format!("{{\"input\":{},\"ok\":{ok},\"findings\":[{}]", json_str(input), findings.join(","));
    let body = report.trim();
    let rest = body.strip_prefix('{').map(str::trim_start).unwrap_or("}");
    if rest.starts_with('}') { format!("{head}}}") } else { format!("{head},{rest}") }
}

/// [`json_line`] for a run that turns several inputs into one result (a diff
/// of two files, a merge of many): `input` is the array of the inputs.
pub fn json_line_all(inputs: &[String], ok: bool, findings: &[String], report: &str) -> String {
    let one = json_line("", ok, findings, report);
    let list: Vec<String> = inputs.iter().map(|i| json_str(i)).collect();
    format!("{{\"input\":[{}]{}", list.join(","), &one["{\"input\":\"\"".len()..])
}

/// A finding with extra fields: `extra` is the inside of a JSON object
/// (`"line":3,"file":"a.csv"`), appended after `message`.
pub fn finding_with(rule: &str, severity: &str, message: &str, extra: &str) -> String {
    let f = finding_json(rule, severity, message);
    if extra.trim().is_empty() { f } else { format!("{},{extra}}}", &f[..f.len() - 1]) }
}
