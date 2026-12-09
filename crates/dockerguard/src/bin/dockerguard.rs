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

fn usage() -> ! {
    eprintln!(
        "usage:\n  dockerguard lint [--json] [--fail-on error|warning|info|never] FILE...\n  dockerguard parse [--json] FILE\n  dockerguard dump FILE...\n  dockerguard explain [RULE]"
    );
    exit(2)
}

fn read(p: &str) -> Vec<u8> {
    let r = if p == "-" {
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
                    Some("error") => Some(Severity::Error),
                    Some("warning") => Some(Severity::Warning),
                    Some("info") => Some(Severity::Info),
                    Some("never") => None,
                    _ => usage(),
                };
            }
            s if s.starts_with("--") => usage(),
            s => files.push(s.to_string()),
        }
        i += 1;
    }
    if files.is_empty() {
        usage();
    }
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut failed = false;
    if json {
        out.write_all(b"[").unwrap();
    }
    let mut first = true;
    for p in &files {
        let rep = lint::lint(&read(p));
        if let (Some(t), Some(m)) = (fail_on, rep.max_severity()) {
            failed |= m >= t;
        }
        for f in &rep.findings {
            if json {
                if !first {
                    out.write_all(b",").unwrap();
                }
                first = false;
                write!(
                    out,
                    "\n{{\"file\":{},\"line\":{},\"rule\":\"{}\",\"name\":\"{}\",\"severity\":\"{}\",\"message\":{}}}",
                    js(p),
                    f.line,
                    f.rule.code,
                    f.rule.name,
                    f.severity.as_str(),
                    js(&f.message)
                )
                .unwrap();
            } else {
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
    if json {
        out.write_all(b"\n]\n").unwrap();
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
        _ => usage(),
    };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    match dockerguard::parse(&read(file)) {
        Ok(df) => {
            if json {
                let ns: Vec<String> = df.children.iter().map(node_json).collect();
                writeln!(
                    out,
                    "{{\"escape\":{},\"instructions\":[{}]}}",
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
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        _ => usage(),
    }
}
