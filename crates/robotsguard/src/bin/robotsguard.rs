//! robotsguard: may this crawler fetch this URL? Answered the way Googlebot
//! and each CPython `urllib.robotparser` release line answer it.
use std::io::{BufRead, IsTerminal, Read, Write};
use std::process::ExitCode;

use robotsguard::lint::{self, Severity};
use robotsguard::{Answer, Dialect, Options, Why, line_text};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "robotsguard: robots.txt answered the way Googlebot and Python's urllib.robotparser answer it

usage:
  robotsguard check [-a AGENT] [-d DIALECT,...] [--json] [--no-size-limit] ROBOTS URL...
  robotsguard lint  [--json] ROBOTS
  robotsguard dialects
  robotsguard --help | --version

check   For each URL: allowed or disallowed for AGENT (default Googlebot) under
        every dialect, the line that decided, and whether the readers disagree.
        A URL of '-' reads URLs from standard input, one per line.
lint    Lines that Google and Python read differently, or that do not do what
        they look like they do.
dialects
        The readers robotsguard reproduces and the releases each covers.

ROBOTS is a file path, or '-' for standard input.
-d      google, python3.12, python3.13.8, python3.14.1, python3.13.15,
        python3.14.5, python (= python3.13.15), python-legacy (= python3.12),
        or all (default).
--no-size-limit
        Google: read the whole file (Googlebot stops at 500 KiB; the
        google/robotstxt library itself does not).
--json  One JSON object per URL (check) or for the file (lint), each with
        \"input\", \"ok\" and \"findings\".

Exit status: check 0 when every URL is allowed under every chosen dialect,
1 when one is disallowed or a reader fails; lint 0 without warnings, 1 with;
2 for usage errors.";

fn usage_error(msg: &str) -> ExitCode {
    eprintln!("robotsguard: {msg}");
    eprintln!("Try '{} --help'.", cli::invocation());
    ExitCode::from(2)
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn read_robots(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| format!("cannot read standard input: {e}"))?;
        Ok(v)
    } else {
        std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))
    }
}

fn verdict_word(a: &Answer) -> &'static str {
    match a.allowed {
        Some(true) => "allowed",
        Some(false) => "disallowed",
        None => "error",
    }
}

fn explain(a: &Answer, robots: &[u8], agent: &str) -> String {
    let lines = |ls: &[u32]| ls.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    match &a.why {
        Why::Rule => {
            let r = a.rule.as_ref().expect("rule");
            let text = line_text(robots, a.dialect, r.line).map(|t| t.trim().to_string()).unwrap_or_default();
            let mut s = format!("line {}  {}", r.line, text);
            if a.dialect == Dialect::Google && !text.contains(r.pattern.as_str()) && r.pattern.ends_with('$') {
                s.push_str(&format!("  (as {}: Google also allows the directory of an index.htm rule)", r.pattern));
            }
            s
        }
        Why::NoMatchingRule if a.group_lines.is_empty() => "no rule matches".into(),
        Why::NoMatchingRule => format!("no rule matches (group at line {})", lines(&a.group_lines)),
        Why::NamedGroupWithoutMatch => format!(
            "a group names {agent} (line {}) and none of its rules matches; '*' groups do not apply",
            lines(&a.group_lines)
        ),
        Why::NoGroup => format!("no group applies to {agent}"),
        Why::RobotsTxt => "/robots.txt itself is always allowed".into(),
        Why::Error(e) => (*e).into(),
    }
}

fn answer_json(a: &Answer, robots: &[u8]) -> String {
    let mut s = format!(
        "{{\"dialect\":{},\"covers\":{},\"allowed\":{},",
        json_str(a.dialect.name()),
        json_str(a.dialect.covers()),
        a.allowed.map_or("null".to_string(), |b| b.to_string())
    );
    let why = match &a.why {
        Why::Rule => "rule",
        Why::NoMatchingRule => "no_matching_rule",
        Why::NamedGroupWithoutMatch => "named_group_without_match",
        Why::NoGroup => "no_group",
        Why::RobotsTxt => "robots_txt",
        Why::Error(_) => "error",
    };
    s.push_str(&format!("\"why\":{}", json_str(why)));
    if let Why::Error(e) = &a.why {
        s.push_str(&format!(",\"error\":{}", json_str(e)));
    }
    if let Some(r) = &a.rule {
        let text = line_text(robots, a.dialect, r.line).map(|t| t.trim().to_string()).unwrap_or_default();
        s.push_str(&format!(
            ",\"line\":{},\"rule\":{},\"rule_allows\":{},\"pattern\":{}",
            r.line,
            json_str(&text),
            r.allow,
            json_str(&r.pattern)
        ));
    }
    s.push_str(&format!(
        ",\"group_lines\":[{}],\"compared\":{}",
        a.group_lines.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","),
        json_str(&a.compared)
    ));
    if a.dialect == Dialect::Google {
        s.push_str(&format!(",\"truncated\":{}", a.truncated));
    } else {
        s.push_str(&format!(
            ",\"crawl_delay\":{},\"request_rate\":{}",
            a.crawl_delay.as_deref().map_or("null".to_string(), |d| d.to_string()),
            a.request_rate.as_deref().map_or("null".to_string(), json_str)
        ));
    }
    s.push('}');
    s
}

fn cmd_check(args: &[String]) -> ExitCode {
    let mut agent = "Googlebot".to_string();
    let mut dialects: Vec<Dialect> = Dialect::ALL.to_vec();
    let mut json = false;
    let mut opts = Options::default();
    let mut pos: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "-a" | "--agent" => {
                i += 1;
                let Some(v) = args.get(i) else { return usage_error("-a needs a user-agent") };
                agent = v.clone();
            }
            "-d" | "--dialect" => {
                i += 1;
                let Some(v) = args.get(i) else { return usage_error("-d needs a dialect") };
                if v == "all" {
                    dialects = Dialect::ALL.to_vec();
                } else {
                    dialects.clear();
                    for name in v.split(',') {
                        match Dialect::from_name(name.trim()) {
                            Some(d) if !dialects.contains(&d) => dialects.push(d),
                            Some(_) => {}
                            None => {
                                return usage_error(&format!("unknown dialect '{name}' (see 'robotsguard dialects')"));
                            }
                        }
                    }
                }
            }
            "--json" => json = true,
            "--no-size-limit" => opts.googlebot_size_limit = false,
            s if s.starts_with('-') && s != "-" => return usage_error(&format!("unknown option '{s}'")),
            _ => pos.push(a.clone()),
        }
        i += 1;
    }
    if pos.len() < 2 {
        return usage_error("check needs ROBOTS and at least one URL");
    }
    let robots = match read_robots(&pos[0]) {
        Ok(b) => b,
        Err(e) => return usage_error(&e),
    };
    let mut urls: Vec<String> = Vec::new();
    for u in &pos[1..] {
        if u == "-" {
            if pos[0] == "-" {
                return usage_error("ROBOTS and URLs cannot both come from standard input");
            }
            if std::io::stdin().is_terminal() {
                return usage_error("URL '-' reads URLs from standard input, which is a terminal");
            }
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { return usage_error("standard input is not UTF-8") };
                let line = line.trim_end_matches('\r');
                if !line.trim().is_empty() {
                    urls.push(line.to_string());
                }
            }
        } else {
            urls.push(u.clone());
        }
    }
    // Parse once per dialect.
    let google_lines = {
        let truncated = opts.googlebot_size_limit && robots.len() > robotsguard::google::GOOGLEBOT_MAX_BYTES;
        let body = if truncated { &robots[..robotsguard::google::GOOGLEBOT_MAX_BYTES] } else { &robots[..] };
        (robotsguard::google::parse(body), truncated)
    };
    let parsed: Vec<(Dialect, Option<robotsguard::python::Parsed>)> = dialects
        .iter()
        .map(|&d| match d {
            Dialect::Google => (d, None),
            Dialect::Python(v) => (d, Some(robotsguard::python::parse(&robots, v))),
        })
        .collect();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut all_allowed = true;
    for url in &urls {
        let answers: Vec<Answer> = parsed
            .iter()
            .map(|(d, p)| match (d, p) {
                (Dialect::Google, _) => robotsguard::answer_google(&google_lines.0, &agent, url, google_lines.1),
                (_, Some(p)) => robotsguard::answer_python(p, &agent, url),
                _ => unreachable!(),
            })
            .collect();
        let agree = answers.windows(2).all(|w| w[0].allowed == w[1].allowed);
        if answers.iter().any(|a| a.allowed != Some(true)) {
            all_allowed = false;
        }
        if json {
            // One line per URL (CLI.md): disallowed or failed readers and a
            // disagreement between readers are its findings.
            let mut found: Vec<String> = Vec::new();
            for a in &answers {
                let (rule, severity, msg) = match a.allowed {
                    Some(true) => continue,
                    Some(false) => ("robotsguard/disallowed", "medium", format!("{} disallows it for {agent}", a.dialect.name())),
                    None => ("robotsguard/reader-fails", "high", format!("{} cannot answer: {}", a.dialect.name(), explain(a, &robots, &agent))),
                };
                found.push(cli::finding_json(rule, severity, &msg));
            }
            if !agree {
                found.push(cli::finding_json("robotsguard/readers-disagree", "high", "the readers do not agree on this URL"));
            }
            let body = answers.iter().map(|a| answer_json(a, &robots)).collect::<Vec<_>>().join(",");
            let report = format!(
                "{{\"url\":{},\"agent\":{},\"agree\":{agree},\"answers\":[{body}]}}",
                json_str(url),
                json_str(&agent)
            );
            let ok = answers.iter().all(|a| a.allowed == Some(true));
            let _ = writeln!(out, "{}", cli::json_line(url, ok, &found, &report));
            continue;
        }
        let _ = writeln!(out, "{url}  (user-agent: {agent})");
        let width = answers.iter().map(|a| a.dialect.name().len()).max().unwrap_or(6);
        for a in &answers {
            let _ = writeln!(
                out,
                "  {:<width$}  {:<10}  {}",
                a.dialect.name(),
                verdict_word(a),
                explain(a, &robots, &agent)
            );
        }
        if answers.iter().any(|a| a.truncated) {
            let _ = writeln!(
                out,
                "  note: Googlebot reads only the first 500 KiB of this file (--no-size-limit reads it all)"
            );
        }
        if !agree {
            let _ = writeln!(out, "  readers disagree");
        }
    }
    if all_allowed { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn cmd_lint(args: &[String]) -> ExitCode {
    let mut json = false;
    let mut pos = Vec::new();
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            s if s.starts_with('-') && s != "-" => return usage_error(&format!("unknown option '{s}'")),
            _ => pos.push(a.clone()),
        }
    }
    if pos.len() != 1 {
        return usage_error("lint needs exactly one ROBOTS file");
    }
    let robots = match read_robots(&pos[0]) {
        Ok(b) => b,
        Err(e) => return usage_error(&e),
    };
    let name = if pos[0] == "-" { "<stdin>" } else { pos[0].as_str() };
    let findings = lint::lint(&robots);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    if json {
        // One line for the file (CLI.md): warning -> medium, note -> low.
        let found: Vec<String> = findings
            .iter()
            .map(|f| {
                let severity = if f.severity == Severity::Warning { "medium" } else { "low" };
                let base = cli::finding_json(&format!("robotsguard/{}", f.id), severity, &f.message);
                format!("{},\"line\":{}}}", &base[..base.len() - 1], f.line)
            })
            .collect();
        let ok = !findings.iter().any(|f| f.severity == Severity::Warning);
        let _ = writeln!(out, "{}", cli::json_line(&pos[0], ok, &found, "{}"));
    }
    for f in findings.iter().filter(|_| !json) {
        let _ = writeln!(out, "{name}:{}: {} [{}] {}", f.line, f.severity.name(), f.id, f.message);
    }
    if !json {
        let w = findings.iter().filter(|f| f.severity == Severity::Warning).count();
        let _ = writeln!(out, "{name}: {} warning(s), {} note(s)", w, findings.len() - w);
    }
    if findings.iter().any(|f| f.severity == Severity::Warning) { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", cli::usage_text(USAGE));
        return ExitCode::from(2);
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            println!("{}", cli::usage_text(USAGE));
            ExitCode::SUCCESS
        }
        "-V" | "--version" => {
            println!("{} {}", cli::invocation(), cli::VERSION);
            ExitCode::SUCCESS
        }
        "check" => cmd_check(&args[1..]),
        "lint" => cmd_lint(&args[1..]),
        "dialects" => {
            for d in Dialect::ALL {
                println!("{:<14} {}", d.name(), d.covers());
            }
            ExitCode::SUCCESS
        }
        other => usage_error(&format!("unknown command '{other}'")),
    }
}
