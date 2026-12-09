// Shared command-line conventions of every proofworks binary (CLI.md).
//
// This file is copied byte for byte into each crate as `src/cli_std.rs` and
// pulled into the binary with `#[path] mod cli;`, so every crate keeps zero
// dependencies. Edit `scripts/cli_std.rs`, then run `scripts/cli-sync.sh`;
// `scripts/cli-conformance.py` fails when a copy drifts.
#![allow(dead_code)]

use std::fmt::Display;
use std::io::{IsTerminal, Read};
use std::process::exit;

/// The binary's name, as installed.
pub const NAME: &str = env!("CARGO_BIN_NAME");
/// The crate version, printed by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
    for a in std::env::args_os().skip(1) {
        if a == "--" {
            break;
        }
        if a == "-h" || a == "--help" {
            print!("{usage}");
            if !usage.ends_with('\n') {
                println!();
            }
            exit(EXIT_OK);
        }
        if a == "-V" || a == "--version" {
            println!("{NAME} {VERSION}");
            exit(EXIT_OK);
        }
    }
}

/// Reports a usage error on stderr and exits 2.
pub fn usage_error(msg: impl Display) -> ! {
    eprintln!("{NAME}: {msg}");
    eprintln!("Try '{NAME} --help'.");
    exit(EXIT_USAGE)
}

/// Reports an I/O (or other operational) failure on stderr and exits 2.
pub fn fatal(msg: impl Display) -> ! {
    eprintln!("{NAME}: {msg}");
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
    let mut it = std::env::args().skip(1);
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
    format!(
        "{{\"rule\":{},\"severity\":{},\"message\":{}}}",
        json_str(rule),
        json_str(severity),
        json_str(message)
    )
}

/// One `--json` line for one input: `{"input", "ok", "findings": [...]}`
/// followed by the fields of `report`, a JSON object (`{}` or empty for none).
/// `findings` are [`finding_json`] objects. A report that already has an
/// `input`, `ok` or `findings` field must not be passed here.
pub fn json_line(input: &str, ok: bool, findings: &[String], report: &str) -> String {
    let head = format!(
        "{{\"input\":{},\"ok\":{ok},\"findings\":[{}]",
        json_str(input),
        findings.join(",")
    );
    let body = report.trim();
    let rest = body.strip_prefix('{').map(str::trim_start).unwrap_or("}");
    if rest.starts_with('}') {
        format!("{head}}}")
    } else {
        format!("{head},{rest}")
    }
}

/// [`json_line`] for a run that turns several inputs into one result (a diff
/// of two files, a merge of many): `input` is the array of the inputs.
pub fn json_line_all(inputs: &[String], ok: bool, findings: &[String], report: &str) -> String {
    let one = json_line("", ok, findings, report);
    let list: Vec<String> = inputs.iter().map(|i| json_str(i)).collect();
    format!(
        "{{\"input\":[{}]{}",
        list.join(","),
        &one["{\"input\":\"\"".len()..]
    )
}

/// A finding with extra fields: `extra` is the inside of a JSON object
/// (`"line":3,"file":"a.csv"`), appended after `message`.
pub fn finding_with(rule: &str, severity: &str, message: &str, extra: &str) -> String {
    let f = finding_json(rule, severity, message);
    if extra.trim().is_empty() {
        f
    } else {
        format!("{},{extra}}}", &f[..f.len() - 1])
    }
}
