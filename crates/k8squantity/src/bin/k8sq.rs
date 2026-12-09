//! `k8sq`: Kubernetes quantities exactly as the API server sees them.
//!
//! ```text
//! k8sq show 1.5Gi 100m 0.05G        what apimachinery makes of each string
//! k8sq canon < values.txt           String() per input line (errors on stderr)
//! k8sq cmp 1Gi 1G                   -1, 0 or 1 (exact numeric order)
//! k8sq sum 250m 0.5 1.25            Add() chain, apimachinery output format
//! k8sq check 1000E +1 0.1n         findings for single values
//! k8sq lint deploy.yaml chart/      flag risky quantity fields in YAML/JSON
//! k8sq oracle parse < lines         differential-test line format (see harness)
//! ```
use k8squantity::lint::{self, Severity};
use k8squantity::{Quantity, harness};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const HELP: &str = "\
k8sq - Kubernetes resource quantities, bit-identical to apimachinery v0.37.3

usage:
  k8sq show <q>...           String(), format, exact value, Value(), MilliValue()
  k8sq canon                 read quantities from stdin, print String() per line
  k8sq cmp <a> <b>           print -1, 0 or 1 (exact numeric comparison)
  k8sq sum <q>...            sum with apimachinery's Add() and print String()
  k8sq check [<q>...]        findings for each value (stdin lines if no args)
  k8sq lint [-w] <path>...   scan .yaml/.yml/.json files for quantity fields
                             (cpu, memory, storage, ephemeral-storage, hugepages-*,
                             requests.*/limits.*, sizeLimit) and report findings;
                             exit 1 on errors (with -w: on warnings too)
  k8sq oracle <mode>         parse|pairs|mul|json differential-test lines on stdin

Put '--' before a quantity that starts with '--'.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success / clean, 1 an invalid quantity or a finding (lint: errors,
with -w warnings too), 2 usage or I/O error
";

fn main() -> ExitCode {
    cli::std_flags(HELP);
    let args = cli::operands(std::env::args().skip(1).collect());
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(HELP);
        cli::usage_error("missing command");
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "show" => show(rest),
        "canon" => canon(),
        "cmp" => cmp(rest),
        "sum" => sum(rest),
        "lint" => lint_cmd(rest),
        "check" => check_cmd(rest),
        "oracle" => oracle(rest),
        "help" => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    }
}

fn show(args: &[String]) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    for a in args {
        match Quantity::parse(a) {
            Ok(q) => {
                let (neg, digits, exp) = q.decimal_parts();
                println!(
                    "{a}\tString()={}\tformat={}\tvalue={}{}e{}\tValue()={}\tMilliValue()={}",
                    q,
                    q.format(),
                    if neg { "-" } else { "" },
                    digits,
                    exp,
                    q.value(),
                    q.milli_value()
                );
            }
            Err(e) => {
                println!("{a}\terror: {e}");
                code = ExitCode::from(1);
            }
        }
    }
    code
}

fn canon() -> ExitCode {
    cli::stdin_or_usage(HELP);
    let stdin = io::stdin();
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut code = ExitCode::SUCCESS;
    for line in stdin.lock().lines() {
        let line = line.unwrap_or_default();
        match Quantity::parse(&line) {
            Ok(q) => {
                let _ = writeln!(out, "{q}");
            }
            Err(e) => {
                let _ = writeln!(out);
                eprintln!("{line:?}: {e}");
                code = ExitCode::from(1);
            }
        }
    }
    code
}

fn cmp(args: &[String]) -> ExitCode {
    if args.len() != 2 {
        cli::usage_error("cmp needs two quantities");
    }
    match (Quantity::parse(&args[0]), Quantity::parse(&args[1])) {
        (Ok(a), Ok(b)) => {
            println!("{}", a.cmp(&b) as i8);
            ExitCode::SUCCESS
        }
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn sum(args: &[String]) -> ExitCode {
    let mut acc = Quantity::default();
    for a in args {
        match Quantity::parse(a) {
            Ok(q) => match acc.try_add(&q) {
                Ok(s) => acc = s,
                Err(e) => {
                    eprintln!("error: {e:?}");
                    return ExitCode::from(1);
                }
            },
            Err(e) => {
                eprintln!("{a:?}: {e}");
                return ExitCode::from(1);
            }
        }
    }
    println!("{acc}");
    ExitCode::SUCCESS
}

fn oracle(args: &[String]) -> ExitCode {
    let Some(mode) = args.first() else {
        cli::usage_error("oracle needs parse, pairs, mul or json");
    };
    let mut input = String::new();
    cli::stdin_or_usage(HELP);
    if io::stdin().read_to_string(&mut input).is_err() {
        eprintln!("stdin is not UTF-8 (escape non-ASCII bytes as \\xHH)");
        return ExitCode::from(2);
    }
    print!("{}", harness::run(mode, &input));
    ExitCode::SUCCESS
}

// ---------------------------------------------------------------- lint

fn check_cmd(args: &[String]) -> ExitCode {
    let values: Vec<String> =
        if args.is_empty() { cli::operands_or_lines(Vec::new(), HELP) } else { args.to_vec() };
    let mut worst = Severity::Info;
    for v in &values {
        let findings = lint::check(v);
        if findings.is_empty() {
            println!("{v:?}\tok");
        }
        for f in findings {
            worst = worst.max(f.severity());
            println!("{v:?}\t{}\t{}\t{f}", f.severity(), f.code());
        }
    }
    if worst == Severity::Error { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn is_quantity_key(k: &str) -> bool {
    let k = k.trim_matches(|c| c == '"' || c == '\'');
    let base = k.strip_prefix("requests.").or_else(|| k.strip_prefix("limits.")).unwrap_or(k);
    matches!(base, "cpu" | "memory" | "storage" | "ephemeral-storage" | "sizeLimit")
        || base.starts_with("hugepages-")
        || k.starts_with("requests.")
        || k.starts_with("limits.")
}

/// Pull `key: value` / `"key": "value"` pairs out of one YAML or JSON line.
fn scan_line(line: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = line;
    while let Some(colon) = rest.find(':') {
        let key_part = &rest[..colon];
        let key = key_part
            .rsplit(|c: char| c == '{' || c == ',' || c == '-' && false || c.is_whitespace())
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .trim_start_matches('-');
        let after = rest[colon + 1..].trim_start();
        let (value, consumed) = if let Some(q) = after.strip_prefix('"') {
            match q.find('"') {
                Some(end) => (q[..end].to_string(), colon + 1 + (rest[colon + 1..].len() - after.len()) + end + 2),
                None => break,
            }
        } else if let Some(q) = after.strip_prefix('\'') {
            match q.find('\'') {
                Some(end) => (q[..end].to_string(), colon + 1 + (rest[colon + 1..].len() - after.len()) + end + 2),
                None => break,
            }
        } else {
            let end =
                after.find(|c: char| c == ',' || c == '}' || c == '#' || c.is_whitespace()).unwrap_or(after.len());
            (after[..end].to_string(), colon + 1 + (rest[colon + 1..].len() - after.len()) + end)
        };
        if is_quantity_key(key) && !value.is_empty() && !value.starts_with('{') && !value.starts_with('$') {
            found.push((key.trim_matches('"').to_string(), value));
        }
        rest = &rest[consumed.min(rest.len())..];
    }
    found
}

fn walk(p: &Path, files: &mut Vec<PathBuf>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort();
            for e in entries {
                walk(&e, files);
            }
        }
    } else if matches!(p.extension().and_then(|e| e.to_str()), Some("yaml" | "yml" | "json")) {
        files.push(p.to_path_buf());
    }
}

fn lint_cmd(args: &[String]) -> ExitCode {
    let strict = args.iter().any(|a| a == "-w");
    let mut files = Vec::new();
    for a in args.iter().filter(|a| *a != "-w") {
        let p = Path::new(a);
        if p.is_file() {
            files.push(p.to_path_buf());
        } else {
            walk(p, &mut files);
        }
    }
    let mut worst = Severity::Info;
    let mut count = 0usize;
    for f in &files {
        let Ok(text) = std::fs::read_to_string(f) else { continue };
        for (no, line) in text.lines().enumerate() {
            for (key, value) in scan_line(line) {
                count += 1;
                for finding in lint::check(&value) {
                    if finding.severity() == Severity::Info {
                        continue;
                    }
                    worst = worst.max(finding.severity());
                    println!(
                        "{}:{}: {} [{}] {}: {:?}: {}",
                        f.display(),
                        no + 1,
                        finding.severity(),
                        finding.code(),
                        key,
                        value,
                        finding
                    );
                }
            }
        }
    }
    eprintln!("k8sq lint: {} files, {} quantity fields", files.len(), count);
    let fail = worst == Severity::Error || (strict && worst == Severity::Warning);
    if fail { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
