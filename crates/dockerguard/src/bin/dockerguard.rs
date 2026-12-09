//! dockerguard command line.
//!
//!   dockerguard lint [--json] [--fail-on error|warning|info|never] FILE...
//!   dockerguard parse [--json] FILE
//!   dockerguard dump FILE...          canonical buildkit-comparable line
//!   dockerguard explain [RULE]
//!
//! Exit status: 0 clean, 1 findings at or above --fail-on (default error) or
//! a file buildkit rejects, 2 usage or I/O error. `-` reads standard input.

use std::io::{Read, Write};
use std::process::exit;

use dockerguard::lint::{self, Severity};
use dockerguard::{Arg, Node};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
dockerguard - Dockerfile parser that matches moby/buildkit byte for byte, and a
linter for Dockerfiles that scanners misread

usage:
  dockerguard lint [--json] [--fail-on LEVEL] FILE...    findings per file
  dockerguard parse [--json] FILE                        the instruction tree
  dockerguard dump FILE...                               canonical buildkit-comparable line
  dockerguard explain [RULE]                             the rules, or one rule

FILE '-' reads standard input.

options:
  --json         lint: one JSON object per file, {\"input\", \"ok\", \"findings\":
                 [{\"rule\", \"code\", \"severity\", \"message\", \"line\"}]}, severity
                 low|medium|high (info|warning|error); parse: the tree as JSON
  --fail-on L    lint exits 1 on a finding at or above L: error (default), warning,
                 info or never (also high, medium, low)
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 clean, 1 a finding at or above --fail-on (or a file buildkit
rejects), 2 usage or I/O error
";

fn read(p: &str) -> Vec<u8> {
    let r = if p == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map(|_| v)
    } else {
        std::fs::read(p)
    };
    r.unwrap_or_else(|e| {
        eprintln!("dockerguard: {p}: {e}");
        exit(2)
    })
}

fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn jb(b: &[u8]) -> String {
    js(&String::from_utf8_lossy(b))
}

fn lint_cmd(args: &[String]) {
    let mut json = false;
    let mut fail_on = Some(Severity::Error);
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--fail-on" => {
                i += 1;
                fail_on = match args.get(i).map(String::as_str) {
                    Some("error" | "high") => Some(Severity::Error),
                    Some("warning" | "medium") => Some(Severity::Warning),
                    Some("info" | "low") => Some(Severity::Info),
                    Some("never") => None,
                    _ => cli::usage_error("--fail-on needs error, warning, info or never"),
                };
            }
            "--" => {
                files.extend(args[i + 1..].iter().cloned());
                break;
            }
            s if s.starts_with("--") => cli::usage_error(format_args!("unknown option '{s}'")),
            s => files.push(s.to_string()),
        }
        i += 1;
    }
    if files.is_empty() {
        cli::usage_error("lint needs a FILE ('-' for standard input)");
    }
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut failed = false;
    for p in &files {
        let rep = lint::lint(&read(p));
        let fails = matches!((fail_on, rep.max_severity()), (Some(t), Some(m)) if m >= t);
        failed |= fails;
        if json {
            let fs: Vec<String> = rep
                .findings
                .iter()
                .map(|f| {
                    let sev = match f.severity {
                        Severity::Error => "high",
                        Severity::Warning => "medium",
                        Severity::Info => "low",
                    };
                    format!(
                        "{{\"rule\":\"dockerguard/{}\",\"code\":\"{}\",\"severity\":\"{sev}\",\"message\":{},\"line\":{}}}",
                        f.rule.name,
                        f.rule.code,
                        js(&f.message),
                        f.line
                    )
                })
                .collect();
            writeln!(out, "{{\"input\":{},\"ok\":{},\"findings\":[{}]}}", js(p), !fails, fs.join(",")).unwrap();
            continue;
        }
        for f in &rep.findings {
            {
                writeln!(
                    out,
                    "{p}:{}: {} {} [{}] {}",
                    f.line,
                    f.severity.as_str(),
                    f.rule.code,
                    f.rule.name,
                    f.message
                )
                .unwrap();
            }
        }
    }
    out.flush().unwrap();
    exit(if failed { 1 } else { 0 })
}

fn node_json(n: &Node) -> String {
    let args: Vec<String> = n
        .args
        .iter()
        .map(|a| match a {
            Arg::Word(w) => jb(w),
            Arg::Sub(c) => node_json(c),
        })
        .collect();
    let flags: Vec<String> = n.flags.iter().map(|f| jb(f)).collect();
    let hd: Vec<String> = n
        .heredocs
        .iter()
        .map(|h| {
            format!(
                "{{\"name\":{},\"fd\":{},\"expand\":{},\"chomp\":{},\"content\":{}}}",
                jb(&h.name),
                h.file_descriptor,
                h.expand,
                h.chomp,
                jb(&h.content)
            )
        })
        .collect();
    format!(
        "{{\"instruction\":{},\"resolved\":{},\"start_line\":{},\"end_line\":{},\"flags\":[{}],\"args\":[{}],\"json\":{},\"heredocs\":[{}],\"original\":{}}}",
        jb(&n.value),
        dockerguard::resolve_command(&n.value)
            .map_or("null".to_string(), |c| js(&c.to_ascii_uppercase())),
        n.start_line,
        n.end_line,
        flags.join(","),
        args.join(","),
        n.json,
        hd.join(","),
        jb(&n.original)
    )
}

fn node_text(n: &Node, indent: &str, out: &mut impl Write) {
    let kw = dockerguard::resolve_command(&n.value)
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or_else(|| format!("?{}", String::from_utf8_lossy(&n.value)));
    let mut line = format!("{indent}{:>4} {kw}", n.start_line);
    for f in &n.flags {
        line.push(' ');
        line.push_str(&String::from_utf8_lossy(f));
    }
    if n.json {
        line.push_str(" (exec form)");
    }
    writeln!(out, "{line}").unwrap();
    for a in &n.args {
        match a {
            Arg::Word(w) => writeln!(out, "{indent}       arg {}", jb(w)).unwrap(),
            Arg::Sub(c) => node_text(c, &format!("{indent}    "), out),
        }
    }
    for h in &n.heredocs {
        let lines = h.content.iter().filter(|&&b| b == b'\n').count();
        writeln!(
            out,
            "{indent}       heredoc {} ({} lines){}",
            jb(&h.name),
            lines,
            if h.chomp { " <<-" } else { "" }
        )
        .unwrap();
    }
}

fn parse_cmd(args: &[String]) {
    let (json, file) = match args {
        [f] => (false, f),
        [j, f] if j == "--json" => (true, f),
        _ => cli::usage_error("want: parse [--json] FILE"),
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    match dockerguard::parse(&read(file)) {
        Ok(df) => {
            if json {
                let ns: Vec<String> = df.children.iter().map(node_json).collect();
                writeln!(
                    out,
                    "{{\"input\":{},\"ok\":true,\"escape\":{},\"instructions\":[{}]}}",
                    js(file),
                    js(&(df.escape_token as char).to_string()),
                    ns.join(",")
                )
                .unwrap();
            } else {
                for n in &df.children {
                    node_text(n, "", &mut out);
                }
            }
        }
        Err(e) => {
            out.flush().unwrap();
            eprintln!(
                "{file}:{}: {}",
                e.start_line,
                String::from_utf8_lossy(&e.message)
            );
            exit(1)
        }
    }
}

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
    }
    match args.first().map(String::as_str) {
        Some("lint") => lint_cmd(&args[1..]),
        Some("parse") => parse_cmd(&args[1..]),
        Some("dump") if args.len() > 1 => {
            let mut out = std::io::BufWriter::new(std::io::stdout().lock());
            for p in &args[1..] {
                let mut line = dockerguard::dump::canonical(&dockerguard::parse(&read(p)));
                line.push(b'\n');
                out.write_all(&line).unwrap();
            }
        }
        Some("explain") => {
            let want = args.get(1);
            for r in lint::RULES {
                if want.is_none_or(|w| w == r.code || w == r.name) {
                    println!("{} {}\n    {}\n", r.code, r.name, r.summary);
                }
            }
        }
        Some("dump") => cli::usage_error("dump needs a FILE"),
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => cli::usage_error("missing command (lint, parse, dump or explain)"),
    }
}
