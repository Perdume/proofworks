//! `gongmun` command line: check and fix Korean public-document notation.
use std::io::{Read, Write};
use std::process::ExitCode;

use gongmun::{
    Options, RULES, amount_hangul, amount_text, check, findings_json, fix_all_with, rules_json,
};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
gongmun - check and fix Korean public-document (공문서) notation

usage:
  gongmun check  [--json] [--colon-both] [--petition] [--fragment] [FILE]
  gongmun fix    [--rules LIST] [--colon-both] [--petition] [--fragment] [FILE]
  gongmun amount NUMBER...
  gongmun rules  [--json]

Reads FILE or standard input (UTF-8). `check` prints one finding per line:
line:column, rule, level, the text, the fix (or -), the reason and its source,
tab-separated, and exits 1 when anything was found. `fix` prints the text with
every mechanical fix applied (LIST: comma-separated rule ids; default all).

options:
  --colon-both   accept `장소 : 본관` (both sides spaced)
  --petition     민원 문서: allow honorifics
  --fragment     the text is not a whole document: no missing-`끝.` report
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 nothing found, 1 check found something, 2 usage or I/O error";

fn read_input(file: Option<&str>) -> Result<String, String> {
    let mut buf = Vec::new();
    match file {
        Some(p) if p != "-" => buf = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?,
        _ => {
            cli::stdin_or_usage(USAGE);
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
        }
    }
    let mut s = String::from_utf8(buf).map_err(|_| String::from("input is not UTF-8"))?;
    if s.starts_with('\u{feff}') {
        s.remove(0);
    }
    Ok(s)
}

fn line_col(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().ok_or(USAGE)?.as_str();
    if cmd == "-h" || cmd == "--help" {
        println!("{USAGE}");
        return Ok(0);
    }
    let mut opts = Options::default();
    let mut json = false;
    let mut rules: Vec<String> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--colon-both" => opts.colon_both_sides = true,
            "--petition" => opts.petition = true,
            "--fragment" => opts.require_end = false,
            "--rules" => {
                i += 1;
                let v = args.get(i).ok_or("--rules needs a value")?;
                for r in v.split(',') {
                    let r = r.trim();
                    if gongmun::rule(r).is_none() {
                        return Err(format!("unknown rule {r}"));
                    }
                    rules.push(r.to_string());
                }
            }
            a if a.starts_with("--") => return Err(format!("unknown option {a}\n{USAGE}")),
            a => rest.push(a.to_string()),
        }
        i += 1;
    }
    let out = std::io::stdout();
    let mut out = out.lock();
    match cmd {
        "check" => {
            let text = read_input(rest.first().map(String::as_str))?;
            let found = check(&text, &opts);
            if json {
                // One line (CLI.md): the shared fields, then the engine's own
                // finding objects (with UTF-16 offsets) under "details".
                let findings: Vec<String> = found
                    .iter()
                    .map(|f| {
                        let (l, c) = line_col(&text, f.span.start);
                        let severity = if f.level.as_str() == "error" { "high" } else { "low" };
                        let base = cli::finding_json(&format!("gongmun/{}", f.rule_id), severity, &f.message);
                        format!(
                            "{},\"line\":{l},\"column\":{c},\"text\":{},\"fix\":{}}}",
                            &base[..base.len() - 1],
                            cli::json_str(&text[f.span.clone()]),
                            f.fix.as_deref().map_or_else(|| String::from("null"), cli::json_str)
                        )
                    })
                    .collect();
                let input = rest.first().map_or("-", String::as_str);
                let details = format!("{{\"details\":{}}}", findings_json(&text, &found));
                writeln!(out, "{}", cli::json_line(input, found.is_empty(), &findings, &details))
                    .map_err(|e| e.to_string())?;
            } else {
                for f in &found {
                    let (l, c) = line_col(&text, f.span.start);
                    let fix = f
                        .fix
                        .as_deref()
                        .map_or_else(|| String::from("-"), |x| format!("{x:?}"));
                    writeln!(
                        out,
                        "{l}:{c}\t{}\t{}\t{:?}\t{fix}\t{}\t[{}]",
                        f.rule_id,
                        f.level.as_str(),
                        &text[f.span.clone()],
                        f.message,
                        f.source
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            Ok(u8::from(!found.is_empty()))
        }
        "fix" => {
            let text = read_input(rest.first().map(String::as_str))?;
            let ids: Vec<&str> = rules.iter().map(String::as_str).collect();
            let fixed = fix_all_with(&text, &ids, &opts);
            out.write_all(fixed.as_bytes()).map_err(|e| e.to_string())?;
            Ok(0)
        }
        "amount" => {
            if rest.is_empty() {
                return Err(String::from("amount needs a number"));
            }
            for a in &rest {
                let digits: String = a.chars().filter(|c| *c != ',' && *c != '_').collect();
                let n: u64 = digits
                    .parse()
                    .map_err(|_| format!("not a whole number of won: {a}"))?;
                writeln!(out, "{}\t{}", amount_text(n), amount_hangul(n))
                    .map_err(|e| e.to_string())?;
            }
            Ok(0)
        }
        "rules" => {
            if json {
                writeln!(out, "{}", rules_json()).map_err(|e| e.to_string())?;
            } else {
                for r in RULES {
                    writeln!(
                        out,
                        "{}\t{}\t{}\t{}",
                        r.id,
                        r.level.as_str(),
                        r.title,
                        r.source
                    )
                    .map_err(|e| e.to_string())?;
                }
                writeln!(out, "# {}\n# {}", gongmun::EDITION, gongmun::GUIDE)
                    .map_err(|e| e.to_string())?;
            }
            Ok(0)
        }
        _ => Err(format!("unknown command {cmd}\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("gongmun: {e}");
            ExitCode::from(2)
        }
    }
}
