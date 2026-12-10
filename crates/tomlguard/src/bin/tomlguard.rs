//! tomlguard command-line tool.

use std::io::{Read, Write};
use std::process::ExitCode;
use std::string::{String, ToString};
use std::vec::Vec;
use std::{eprintln, format, print, println};

use tomlguard::{Rule, Version, downgrade, json, lint, parse_bytes, parse_detect};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
tomlguard - spec-exact TOML 1.0/1.1 parser with version pinning, a 1.1-to-1.0
downgrader and a cross-parser portability lint

usage: tomlguard <command> [options] [FILE...]   (no FILE or - reads stdin)

commands:
  check [--toml 1.0|1.1] FILE...    validate; exit 1 if any file is invalid (default 1.1)
  version FILE...                   lowest TOML version that accepts each file, and why
  lint [--allow RULE]... FILE...    portability findings; exit 1 if any is not allowed
  downgrade FILE                    print the file rewritten as TOML 1.0 (same meaning)
  json [--toml V] [--tagged] FILE   print the document as JSON
  decode [--toml V]                 toml-test decoder: TOML on stdin, tagged JSON on stdout
  rules                             list lint rules

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 valid / clean, 1 a file is invalid or has a lint finding,
2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("tomlguard: {msg}");
            ExitCode::from(2)
        }
    }
}

struct Opts {
    version: Version,
    tagged: bool,
    allow: Vec<Rule>,
    files: Vec<String>,
}

fn opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { version: Version::LATEST, tagged: false, allow: Vec::new(), files: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--toml" => {
                i += 1;
                let v = args.get(i).ok_or("--toml needs a version")?;
                o.version = Version::from_name(v).ok_or_else(|| format!("unknown TOML version {v:?} (use 1.0 or 1.1)"))?;
            }
            "--tagged" => o.tagged = true,
            "--allow" => {
                i += 1;
                let r = args.get(i).ok_or("--allow needs a rule")?;
                o.allow.push(Rule::from_code(r).ok_or_else(|| format!("unknown rule {r:?} (see `tomlguard rules`)"))?);
            }
            "--" => {
                o.files.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ if a.starts_with("--") => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => o.files.push(a.to_string()),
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
        cli::stdin_or_usage(USAGE);
        let mut buf = Vec::new();
        std::io::stdin().read_to_end(&mut buf).map_err(|e| format!("stdin: {e}"))?;
        Ok(buf)
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    if !matches!(cmd.as_str(), "check" | "version" | "lint" | "downgrade" | "json" | "decode" | "rules" | "help") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let o = opts(&args[1..])?;
    let mut failed = false;
    match cmd.as_str() {
        "check" => {
            for f in &o.files {
                match parse_bytes(&read(f)?, o.version) {
                    Ok(_) => {}
                    Err(e) => {
                        println!("{f}:{e}");
                        failed = true;
                    }
                }
            }
        }
        "version" => {
            for f in &o.files {
                let bytes = read(f)?;
                let text = match tomlguard::parse_bytes(&bytes, Version::LATEST) {
                    Ok(_) => std::str::from_utf8(&bytes).map_err(|e| e.to_string())?,
                    Err(e) => {
                        println!("{f}:{e}");
                        failed = true;
                        continue;
                    }
                };
                let d = parse_detect(text).map_err(|e| e.to_string())?;
                println!("{f}: TOML {}", d.min_version);
                for u in &d.features {
                    println!("{f}:{}:{}: {} ({}, TOML {})", u.line, u.column, u.feature.describe(), u.feature.code(), u.feature.since());
                }
            }
        }
        "lint" => {
            for f in &o.files {
                let bytes = read(f)?;
                let text = match std::str::from_utf8(&bytes) {
                    Ok(t) => t,
                    Err(_) => {
                        println!("{f}:{}", parse_bytes(&bytes, Version::LATEST).unwrap_err());
                        failed = true;
                        continue;
                    }
                };
                match lint(text) {
                    Ok(findings) => {
                        for x in findings {
                            if o.allow.contains(&x.rule) {
                                continue;
                            }
                            println!("{f}:{}:{}: {}: {}", x.line, x.column, x.rule.code(), x.rule.message());
                            failed = true;
                        }
                    }
                    Err(e) => {
                        println!("{f}:{e}");
                        failed = true;
                    }
                }
            }
        }
        "downgrade" => {
            if o.files.len() != 1 {
                return Err("downgrade takes one file".to_string());
            }
            let f = &o.files[0];
            let bytes = read(f)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| format!("{f}: not UTF-8"))?;
            match downgrade(text) {
                Ok(d) => {
                    std::io::stdout().write_all(d.text.as_bytes()).map_err(|e| e.to_string())?;
                    if !d.rewritten.is_empty() {
                        eprintln!("tomlguard: {f}: rewrote {} TOML 1.1 construct(s)", d.rewritten.len());
                    }
                    for c in &d.dropped_comments {
                        eprintln!("tomlguard: {f}: dropped comment inside an inline table: {c}");
                    }
                }
                Err(e) => {
                    eprintln!("{f}:{e}");
                    failed = true;
                }
            }
        }
        "json" | "decode" => {
            if o.files.len() != 1 {
                return Err(format!("{cmd} takes one input"));
            }
            match parse_bytes(&read(&o.files[0])?, o.version) {
                Ok(t) => {
                    let out = if o.tagged || cmd == "decode" { json::tagged(&t) } else { json::plain(&t) };
                    println!("{out}");
                }
                Err(e) => {
                    eprintln!("{}:{e}", o.files[0]);
                    failed = true;
                }
            }
        }
        "rules" => {
            for r in Rule::ALL {
                println!("{:28} {}", r.code(), r.message());
            }
        }
        "help" => print!("{}", cli::usage_text(USAGE)),
        _ => unreachable!("command checked above"),
    }
    Ok(if failed { ExitCode::from(1) } else { ExitCode::SUCCESS })
}
