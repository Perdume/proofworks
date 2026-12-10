//! dotenv-canon: check, lint and format `.env` files so that every loader reads them alike.
//!
//! Exit status: 0 clean, 1 findings (violations, disagreements, files that would change),
//! 2 usage or I/O error.

use std::io::{Read, Write};
use std::process::ExitCode;

use dotenv_canon::canon::{is_any_space, is_control};
use dotenv_canon::format::{Disagreement, FormatError, disagreement};
use dotenv_canon::{Dialect, Loader, Rule, check, format};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
dotenv-canon - a .env grammar that six popular loaders read the same way

usage: dotenv-canon <command> [options] [FILE...]      (FILE `-` or none: standard input)

  check FILE...                  report every construct the six loaders may read differently
  lint [--only D,D] FILE...      report the keys the loaders actually read differently
  fmt [--from D] [--write | --check] FILE...
                                 rewrite in the portable grammar, keeping what the loaders
                                 read (with --from D: what loader D reads)
  read --dialect D FILE          print the variables loader D sets
  explain [RULE]                 describe a rule (code like V03 or name), or list them all

loaders (D): python (python-dotenv 1.2.4), npm (dotenv 18.0.10), node (Node.js 22 --env-file),
godotenv (1.5.1), compose (Docker Compose, compose-go 2.17.0), dotenvy (0.15.7)

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 clean, 1 findings, 2 usage or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("dotenv-canon: {e}");
            ExitCode::from(2)
        }
    }
}

/// A value shown with every character that is hard to see escaped.
fn show(v: &str) -> String {
    let mut s = String::from("\"");
    for c in v.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            ' ' => s.push(' '),
            c if is_control(c) || is_any_space(c) || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}') => {
                s.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

fn read_input(path: &str) -> Result<String, String> {
    let bytes = if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut b = Vec::new();
        std::io::stdin().read_to_end(&mut b).map_err(|e| format!("standard input: {e}"))?;
        b
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))?
    };
    String::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 (every loader modelled here reads UTF-8)"))
}

fn dialects(list: &str) -> Result<Vec<Dialect>, String> {
    list.split(',')
        .map(|d| {
            Dialect::from_id(d.trim())
                .ok_or_else(|| format!("unknown loader `{d}`; one of python, npm, node, godotenv, compose, dotenvy"))
        })
        .collect()
}

struct Opts {
    files: Vec<String>,
    only: Vec<Dialect>,
    from: Option<Dialect>,
    write: bool,
    check: bool,
}

fn opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { files: Vec::new(), only: Vec::new(), from: None, write: false, check: false };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--only" => o.only = dialects(&value("--only")?)?,
            "--from" | "--dialect" => {
                let v = value(a)?;
                o.from = Some(Dialect::from_id(&v).ok_or_else(|| format!("unknown loader `{v}`"))?);
            }
            "--write" | "-w" => o.write = true,
            "--check" => o.check = true,
            "--" => o.files.extend(it.by_ref().cloned()),
            s if s.starts_with("--") => cli::usage_error(format_args!("unknown option '{s}'")),
            s => o.files.push(s.to_string()),
        }
    }
    if o.files.is_empty() {
        o.files.push("-".to_string());
    }
    Ok(o)
}

fn run(args: &[String]) -> Result<bool, String> {
    let Some(cmd) = args.first() else { cli::usage_error("missing command") };
    let rest = &args[1..];
    match cmd.as_str() {
        "check" => cmd_check(opts(rest)?),
        "lint" => cmd_lint(opts(rest)?),
        "fmt" => cmd_fmt(opts(rest)?),
        "read" => cmd_read(opts(rest)?),
        "explain" => cmd_explain(rest),
        "help" => {
            print!("{}", cli::usage_text(USAGE));
            Ok(true)
        }
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    }
}

fn cmd_check(o: Opts) -> Result<bool, String> {
    let mut clean = true;
    for path in &o.files {
        let text = read_input(path)?;
        for v in check(&text) {
            clean = false;
            println!("{path}:{}:{}: {} {}: {}", v.line, v.column, v.rule.code(), v.rule.name(), v.rule.summary());
        }
    }
    Ok(clean)
}

/// A load that did not end in variables: the loader's own failure, or a file beyond what
/// the model follows, which says nothing about the loader.
fn failure(d: Dialect, e: &str) -> String {
    if dotenv_canon::dialect::is_model_limit(e) {
        format!("{} is not modelled on this file: {e}", d.id())
    } else {
        format!("{} fails: {e}", d.id())
    }
}

fn print_disagreement(path: &str, d: &Disagreement, among: &[Dialect]) {
    let names = |pick: &dyn Fn(usize) -> bool| -> String {
        Dialect::ALL.iter().enumerate().filter(|(i, _)| pick(*i)).map(|(_, d)| d.id()).collect::<Vec<_>>().join(", ")
    };
    // a loader whose model stopped at a limit has no reading to show
    let followed = |i: usize| !d.errors[i].is_some_and(dotenv_canon::dialect::is_model_limit);
    let used = |i: usize| (among.is_empty() || among.contains(&Dialect::ALL[i])) && followed(i);
    for (i, e) in d.errors.iter().enumerate() {
        if let Some(e) = e {
            println!("{path}: {}", failure(Dialect::ALL[i], e));
        }
    }
    for s in &d.keys {
        println!("{path}: {} is read {} ways:", s.key, {
            let mut vs: Vec<&Option<String>> = (0..6).filter(|&i| used(i)).map(|i| &s.values[i]).collect();
            vs.sort();
            vs.dedup();
            vs.len()
        });
        let mut seen: Vec<&Option<String>> = Vec::new();
        for i in (0..6).filter(|&i| used(i)) {
            let v = &s.values[i];
            if seen.contains(&v) {
                continue;
            }
            seen.push(v);
            let shown = v.as_deref().map(show).unwrap_or_else(|| "(not set)".to_string());
            println!("    {shown:<24} {}", names(&|j| used(j) && s.values[j] == *v));
        }
    }
}

fn cmd_lint(o: Opts) -> Result<bool, String> {
    let mut loader = Loader::new();
    let mut clean = true;
    for path in &o.files {
        let text = read_input(path)?;
        let loads = loader.load_all(&text);
        let d = disagreement(&loads, &o.only);
        if !d.is_empty() {
            clean = false;
            print_disagreement(path, &d, &o.only);
        }
    }
    Ok(clean)
}

fn cmd_fmt(o: Opts) -> Result<bool, String> {
    if o.write && o.files.iter().any(|f| f == "-") {
        return Err("--write needs a file, not standard input".to_string());
    }
    let mut loader = Loader::new();
    let mut clean = true;
    for path in &o.files {
        let text = read_input(path)?;
        match format(&mut loader, &text, o.from) {
            Ok(f) => {
                for (line, note) in &f.notes {
                    eprintln!("{path}:{line}: {note}");
                }
                let changed = f.text != text;
                if o.check {
                    if changed {
                        clean = false;
                        println!("{path}: not in canonical form");
                    }
                } else if o.write {
                    if changed {
                        std::fs::write(path, &f.text).map_err(|e| format!("{path}: {e}"))?;
                        eprintln!("{path}: rewritten");
                    }
                } else {
                    std::io::stdout().write_all(f.text.as_bytes()).map_err(|e| e.to_string())?;
                }
            }
            Err(e) => {
                clean = false;
                match e {
                    FormatError::Disagree(d) => {
                        print_disagreement(path, &d, &[]);
                        eprintln!("{path}: the loaders read this file differently; choose one with --from LOADER");
                    }
                    FormatError::LoaderFails(d, e) if dotenv_canon::dialect::is_model_limit(e) => {
                        eprintln!("{path}: {}", failure(d, e))
                    }
                    FormatError::LoaderFails(d, e) => eprintln!("{path}: {} fails on this file: {e}", d.id()),
                    FormatError::BadKey(k) => {
                        eprintln!(
                            "{path}: the key {} has no portable spelling (keys are [A-Za-z_][A-Za-z0-9_.]*, not __proto__)",
                            show(&k)
                        )
                    }
                    FormatError::Unrepresentable { key, reason } => {
                        eprintln!("{path}: the value of {key} has no portable spelling: {reason}")
                    }
                    FormatError::SelfCheck(e) => return Err(format!("{path}: internal error, please report: {e}")),
                }
            }
        }
    }
    Ok(clean)
}

fn cmd_read(o: Opts) -> Result<bool, String> {
    let d = o.from.ok_or("read needs --dialect LOADER")?;
    let mut loader = Loader::new();
    let mut clean = true;
    for path in &o.files {
        let text = read_input(path)?;
        let l = loader.load(d, &text);
        for (k, v) in &l.vars {
            println!("{k}={}", show(v));
        }
        if let Some(e) = l.error {
            clean = false;
            eprintln!("{path}: {}", failure(d, e));
        }
    }
    Ok(clean)
}

fn cmd_explain(args: &[String]) -> Result<bool, String> {
    let Some(name) = args.first() else {
        for r in Rule::ALL {
            println!("{} {:<27} {}", r.code(), r.name(), r.summary());
        }
        return Ok(true);
    };
    let r = Rule::from_code(name)
        .or_else(|| Rule::ALL.into_iter().find(|r| r.name() == name))
        .ok_or_else(|| format!("unknown rule `{name}`; `dotenv-canon explain` lists them"))?;
    println!("{} {}\n\n{}\n\nexample: {}\n", r.code(), r.name(), r.summary(), show(r.example()));
    let mut loader = Loader::new();
    let loads = loader.load_all(r.example());
    for (d, l) in Dialect::ALL.iter().zip(&loads) {
        let vars: Vec<String> = l.vars.iter().map(|(k, v)| format!("{k}={}", show(v))).collect();
        let err = l.error.map(|e| format!("  (fails: {e})")).unwrap_or_default();
        println!("  {:<36} {}{err}", d.version(), vars.join(" "));
    }
    Ok(true)
}
