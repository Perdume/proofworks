//! `yamlguard`: YAML 1.2 checker, event printer and JSON converter.

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use yamlguard::{Error, Limits, Parser, input, json, load_with_limits, to_test_events};

const USAGE: &str = "yamlguard - YAML 1.2 parser that passes the whole yaml-test-suite

usage:
  yamlguard check [--json] [FILE...]   fail if a file is not valid YAML 1.2
  yamlguard events [FILE]              parse events in yaml-test-suite format
  yamlguard json [--pretty] [FILE]     each document as JSON (YAML 1.2 core schema)

options:
  --max-depth N              deepest collection nesting (default 512)
  --max-alias-expansion N    most nodes aliases may expand to in `json`
                             (default 1000000; stops \"billion laughs\")
  -h, --help                 this help
  -V, --version              version

No FILE or `-` reads standard input. Input may be UTF-8, UTF-16 or UTF-32
(detected as YAML 1.2 section 5.2 says). `check --json` prints one JSON
object per file. Exit status: 0 valid, 1 invalid YAML (or not convertible to
JSON), 2 usage or I/O error.";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("yamlguard: {msg}");
    eprintln!("Try 'yamlguard --help'.");
    ExitCode::from(2)
}

struct Opts {
    json: bool,
    pretty: bool,
    limits: Limits,
    files: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { json: false, pretty: false, limits: Limits::default(), files: Vec::new() };
    let mut i = 0;
    let mut only_files = false;
    while i < args.len() {
        let a = args[i].as_str();
        if only_files || a == "-" || !a.starts_with('-') {
            o.files.push(a.to_string());
        } else {
            match a {
                "--" => only_files = true,
                "--json" => o.json = true,
                "--pretty" => o.pretty = true,
                "--max-depth" | "--max-alias-expansion" => {
                    i += 1;
                    let v = args.get(i).ok_or_else(|| format!("{a} needs a number"))?;
                    let n: u64 = v.parse().map_err(|_| format!("{a}: {v:?} is not a number"))?;
                    if n == 0 {
                        return Err(format!("{a} must be at least 1"));
                    }
                    if a == "--max-depth" {
                        o.limits.max_depth = n.min(1 << 20) as usize;
                    } else {
                        o.limits.max_alias_expansion = n;
                    }
                }
                _ => return Err(format!("unknown option {a}")),
            }
        }
        i += 1;
    }
    if o.files.is_empty() {
        o.files.push("-".to_string());
    }
    Ok(o)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin().read_to_end(&mut buf).map_err(|e| format!("standard input: {e}"))?;
        Ok(buf)
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))
    }
}

fn label(path: &str) -> &str {
    if path == "-" { "<stdin>" } else { path }
}

fn error_json(path: &str, e: Option<&Error>) -> String {
    let mut s = String::from("{\"file\":");
    json::quote(label(path), &mut s);
    match e {
        None => s.push_str(",\"ok\":true}"),
        Some(e) => {
            s.push_str(&format!(
                ",\"ok\":false,\"error\":{{\"kind\":\"{}\",\"line\":{},\"column\":{},\"offset\":{},\"message\":",
                e.kind.code(),
                e.mark.line + 1,
                e.mark.column + 1,
                e.mark.index
            ));
            json::quote(&e.message, &mut s);
            s.push_str("}}");
        }
    }
    s
}

fn text_of(bytes: &[u8]) -> Result<String, Error> {
    input::decode(bytes)
}

/// Parse to the end (events only) and return the first error.
fn validate(bytes: &[u8], limits: &Limits) -> Result<(), Error> {
    let text = text_of(bytes)?;
    let mut p = Parser::with_limits(&text, limits)?;
    while let Some(ev) = p.next_event() {
        ev?;
    }
    // aliases must name earlier anchors: composing checks that
    load_with_limits(&text, limits).map(|_| ())
}

fn run(cmd: &str, o: &Opts) -> Result<bool, String> {
    let mut out = std::io::stdout().lock();
    let mut ok = true;
    match cmd {
        "check" => {
            for f in &o.files {
                let bytes = read(f)?;
                let r = validate(&bytes, &o.limits);
                if o.json {
                    writeln!(out, "{}", error_json(f, r.as_ref().err())).map_err(|e| e.to_string())?;
                } else if let Err(e) = &r {
                    writeln!(out, "{}:{}: {}", label(f), e.mark, e.message).map_err(|e| e.to_string())?;
                }
                ok &= r.is_ok();
            }
        }
        "events" | "json" => {
            let f = &o.files[0];
            let bytes = read(f)?;
            let r = (|| -> Result<String, Error> {
                let text = text_of(&bytes)?;
                if cmd == "events" {
                    let events: Result<Vec<_>, Error> = Parser::with_limits(&text, &o.limits)?.collect();
                    Ok(to_test_events(&events?))
                } else {
                    let mut s = String::new();
                    for d in load_with_limits(&text, &o.limits)? {
                        s.push_str(&json::to_json(&d, if o.pretty { 2 } else { 0 }, &o.limits)?);
                        s.push('\n');
                    }
                    Ok(s)
                }
            })();
            match r {
                Ok(s) => out.write_all(s.as_bytes()).map_err(|e| e.to_string())?,
                Err(e) => {
                    eprintln!("{}:{}: {}", label(f), e.mark, e.message);
                    ok = false;
                }
            }
        }
        _ => unreachable!(),
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(ok)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        if std::io::stdin().is_terminal() {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        return usage_error("missing command (check, events or json)");
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        "-V" | "--version" => {
            println!("yamlguard {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        "check" | "events" | "json" => {}
        _ => return usage_error(&format!("unknown command {cmd:?}")),
    }
    let rest = &args[1..];
    if rest.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let o = match parse_opts(rest) {
        Ok(o) => o,
        Err(m) => return usage_error(&m),
    };
    if cmd != "check" && o.files.len() != 1 {
        return usage_error(&format!("{cmd} takes one file"));
    }
    if o.files.iter().all(|f| f == "-") && std::io::stdin().is_terminal() {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match run(cmd, &o) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(m) => {
            eprintln!("yamlguard: {m}");
            ExitCode::from(2)
        }
    }
}
