//! `yamlguard`: YAML 1.2 checker, event printer and JSON converter.

use std::io::Write;
use std::process::ExitCode;

use yamlguard::{Error, Limits, Parser, input, json, load_with_limits, to_test_events};

#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
yamlguard - YAML 1.2 parser that passes the whole yaml-test-suite

usage:
  yamlguard check [--json] [FILE...]   fail if a file is not valid YAML 1.2
  yamlguard events [FILE]              parse events in yaml-test-suite format
  yamlguard json [--pretty] [FILE]     each document as JSON (YAML 1.2 core schema)

options:
  --json                     check: one JSON line per file, {\"input\", \"ok\",
                             \"findings\": [], \"documents\"}, or when the file
                             is rejected {..., \"error\", \"kind\", \"line\",
                             \"column\", \"offset\"}
  --pretty                   json: indent by two spaces
  --max-depth N              deepest collection nesting (default 512)
  --max-alias-expansion N    most nodes aliases may expand to in `json`
                             (default 1000000; stops \"billion laughs\")
  -h, --help                 this help
  -V, --version              version

No FILE or `-` reads standard input. Input may be UTF-8, UTF-16 or UTF-32
(detected as YAML 1.2 section 5.2 says). Errors are FILE:LINE:COLUMN: message.

exit status: 0 valid, 1 invalid YAML (or `json`: not convertible to JSON),
2 usage or I/O error
";

struct Opts {
    json: bool,
    pretty: bool,
    limits: Limits,
    files: Vec<String>,
}

fn number(a: &str, v: Option<&String>) -> u64 {
    let Some(v) = v else { cli::usage_error(format_args!("{a} needs a number")) };
    match v.parse::<u64>() {
        Ok(n) if n > 0 => n,
        _ => cli::usage_error(format_args!("{a}: '{v}' is not a positive number")),
    }
}

fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts { json: false, pretty: false, limits: Limits::default(), files: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--" => {
                o.files.extend(args[i + 1..].iter().cloned());
                break;
            }
            "--json" => o.json = true,
            "--pretty" => o.pretty = true,
            "--max-depth" => {
                i += 1;
                o.limits.max_depth = number(a, args.get(i)).min(1 << 20) as usize;
            }
            "--max-alias-expansion" => {
                i += 1;
                o.limits.max_alias_expansion = number(a, args.get(i));
            }
            _ if a.len() > 1 && a.starts_with('-') => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => o.files.push(a.to_string()),
        }
        i += 1;
    }
    if o.files.is_empty() {
        o.files.push("-".to_string());
    }
    o
}

fn read(path: &str) -> Vec<u8> {
    if path == "-" {
        return cli::read_stdin(USAGE);
    }
    match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => cli::fatal(format_args!("{path}: {e}")),
    }
}

/// Parse to the end and compose (which checks that aliases name earlier
/// anchors); the number of documents, or the first error.
fn validate(bytes: &[u8], limits: &Limits) -> Result<usize, Error> {
    let text = input::decode(bytes)?;
    let mut p = Parser::with_limits(&text, limits)?;
    while let Some(ev) = p.next_event() {
        ev?;
    }
    load_with_limits(&text, limits).map(|d| d.len())
}

fn json_report(path: &str, r: &Result<usize, Error>) -> String {
    match r {
        Ok(n) => cli::json_line(path, true, &[], &format!("{{\"documents\":{n}}}")),
        Err(e) => cli::json_line(
            path,
            false,
            &[],
            &format!(
                "{{\"error\":{},\"kind\":\"{}\",\"line\":{},\"column\":{},\"offset\":{}}}",
                cli::json_str(&e.message),
                e.kind.code(),
                e.mark.line + 1,
                e.mark.column + 1,
                e.mark.index
            ),
        ),
    }
}

fn convert(cmd: &str, bytes: &[u8], o: &Opts) -> Result<String, Error> {
    let text = input::decode(bytes)?;
    if cmd == "events" {
        let events: Result<Vec<_>, Error> = Parser::with_limits(&text, &o.limits)?.collect();
        return Ok(to_test_events(&events?));
    }
    let mut s = String::new();
    for d in load_with_limits(&text, &o.limits)? {
        s.push_str(&json::to_json(&d, if o.pretty { 2 } else { 0 }, &o.limits)?);
        s.push('\n');
    }
    Ok(s)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (check, events or json)");
    };
    if !matches!(cmd, "check" | "events" | "json") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let o = parse_opts(&args[1..]);
    if cmd != "check" && o.files.len() != 1 {
        cli::usage_error(format_args!("{cmd} takes one file"));
    }
    let mut out = std::io::stdout().lock();
    let mut emit = |s: &str| {
        if let Err(e) = out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
            cli::fatal(format_args!("standard output: {e}"));
        }
    };
    let mut ok = true;
    if cmd == "check" {
        for f in &o.files {
            let r = validate(&read(f), &o.limits);
            if o.json {
                emit(&format!("{}\n", json_report(f, &r)));
            } else if let Err(e) = &r {
                emit(&format!("{f}:{}: {}\n", e.mark, e.message));
            }
            ok &= r.is_ok();
        }
    } else {
        let f = &o.files[0];
        match convert(cmd, &read(f), &o) {
            Ok(s) => emit(&s),
            Err(e) => {
                eprintln!("{f}:{}: {}", e.mark, e.message);
                ok = false;
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}
