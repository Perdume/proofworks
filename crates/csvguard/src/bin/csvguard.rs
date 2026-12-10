//! `csvguard`: check, lint, format and read CSV the way eight popular readers do.
use csvguard::{Dialect, FormatOptions, Profile, Rule, check, format, lint_summary, parse};
use std::io::{self, Read, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
csvguard - CSV that every reader reads the same way

usage:
  csvguard check [--strict] [FILE...]   list where files leave the portable profile
  csvguard lint [--strict] [FILE]       show how each of eight readers reads the file
  csvguard fmt [--strict] [--crlf] [--pad] [--lf-values] [--force] [-o OUT] [FILE]
                                        rewrite the file so every reader reads it alike
  csvguard read [--reader ID] [FILE]    print rows as JSON lines (RFC 4180, or as a reader does)
  csvguard explain [CODE]               list the rules, or explain one
  csvguard readers                      list the modelled readers

FILE '-' or no FILE reads standard input.
--strict  also forbid what the default profile allows: empty unquoted fields (Ruby reads
          nil), a final line break (papaparse adds a row), one-column files (papaparse
          reports UndetectableDelimiter)
--pad        fill short rows with empty values
--lf-values  turn CRLF and CR inside values into LF (changes the data; Go drops those CRs)
--force      format a file that breaks RFC 4180, as RFC 4180 (and Python) read it

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 fine, 1 problems found (or fmt refused), 2 usage or I/O error
";

struct Args {
    strict: bool,
    crlf: bool,
    pad: bool,
    force: bool,
    lf_values: bool,
    out: Option<String>,
    reader: Option<String>,
    files: Vec<String>,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        strict: false,
        crlf: false,
        pad: false,
        force: false,
        lf_values: false,
        out: None,
        reader: None,
        files: Vec::new(),
    };
    let mut it = raw.iter();
    while let Some(s) = it.next() {
        match s.as_str() {
            "--strict" => a.strict = true,
            "--crlf" => a.crlf = true,
            "--pad" => a.pad = true,
            "--force" => a.force = true,
            "--lf-values" => a.lf_values = true,
            "-o" | "--output" => a.out = Some(it.next().ok_or("-o needs a file")?.clone()),
            "--reader" => a.reader = Some(it.next().ok_or("--reader needs a reader id")?.clone()),
            "-" => a.files.push(s.clone()),
            "--" => a.files.extend(it.by_ref().cloned()),
            s if s.starts_with('-') => return Err(format!("unknown option '{s}'")),
            _ => a.files.push(s.clone()),
        }
    }
    Ok(a)
}

fn load(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut buf = Vec::new();
        io::stdin().read_to_end(&mut buf).map_err(|e| format!("standard input: {e}"))?;
        Ok(buf)
    } else {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))
    }
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let raw: Vec<String> = cli::args().skip(1).collect();
    let Some((cmd, rest)) = raw.split_first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    };
    let args = match parse_args(rest) {
        Ok(a) => a,
        Err(e) => cli::usage_error(e),
    };
    let result = match cmd.as_str() {
        "check" => cmd_check(&args),
        "lint" => cmd_lint(&args),
        "fmt" => cmd_fmt(&args),
        "read" => cmd_read(&args),
        "explain" => cmd_explain(&args),
        "readers" => cmd_readers(),
        "help" | "-h" | "--help" => {
            print!("{}", cli::usage_text(USAGE));
            Ok(true)
        }
        other => cli::usage_error(format_args!("unknown command '{other}'")),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("csvguard: {e}");
            ExitCode::from(2)
        }
    }
}

fn one_file(args: &Args) -> Result<String, String> {
    match args.files.as_slice() {
        [] => Ok("-".into()),
        [f] => Ok(f.clone()),
        _ => Err("give one file".into()),
    }
}

fn readers_list(rule: Rule) -> String {
    rule.readers().iter().map(|d| d.id()).collect::<Vec<_>>().join(", ")
}

fn cmd_check(args: &Args) -> Result<bool, String> {
    let files = if args.files.is_empty() { vec!["-".to_string()] } else { args.files.clone() };
    let profile = Profile { strict: args.strict };
    let mut clean = true;
    let mut out = io::stdout().lock();
    for f in &files {
        let src = load(f)?;
        let name = if f == "-" { "<stdin>" } else { f };
        for v in check(&src, profile) {
            clean = false;
            writeln!(out, "{name}:{v} ({})", readers_list(v.rule)).map_err(|e| e.to_string())?;
        }
    }
    Ok(clean)
}

fn cmd_lint(args: &Args) -> Result<bool, String> {
    let f = one_file(args)?;
    let src = load(&f)?;
    let name = if f == "-" { "<stdin>" } else { &f };
    let report = lint_summary(&src, Profile { strict: args.strict });
    let mut o = String::new();
    if report.violations.is_empty() {
        o.push_str(&format!("{name}: portable{}\n", if args.strict { " (strict)" } else { "" }));
    } else {
        o.push_str(&format!(
            "{name}: {} problem{}\n",
            report.violations.len(),
            if report.violations.len() == 1 { "" } else { "s" }
        ));
        for v in &report.violations {
            o.push_str(&format!("  {v} ({})\n", readers_list(v.rule)));
        }
    }
    if !report.utf8 {
        o.push_str("  (not UTF-8: the reader models read text, so readers are not compared)\n");
        print!("{o}");
        return Ok(report.violations.is_empty());
    }
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    o.push_str(&format!("RFC 4180: {}, up to {} each\n", plural(report.rows, "row"), plural(report.width, "field")));
    let mut same: Vec<&str> = Vec::new();
    let mut lines = Vec::new();
    for (dialect, difference) in &report.readers {
        match difference {
            None => same.push(dialect.id()),
            Some(d) => lines.push(format!("  {:<10} {d}\n", dialect.id())),
        }
    }
    if !same.is_empty() {
        o.push_str(&format!("  {:<10} read it as RFC 4180 does\n", same.join(", ")));
    }
    for l in lines {
        o.push_str(&l);
    }
    print!("{o}");
    Ok(report.violations.is_empty() && report.disagreeing().next().is_none())
}

fn cmd_fmt(args: &Args) -> Result<bool, String> {
    let f = one_file(args)?;
    let src = load(&f)?;
    let doc = parse(&src);
    if !doc.issues.is_empty() && !args.force {
        for i in &doc.issues {
            eprintln!("{i}");
        }
        eprintln!(
            "csvguard: the input breaks RFC 4180, so readers disagree on what it holds; --force formats the RFC 4180 reading"
        );
        return Ok(false);
    }
    let opts = FormatOptions { strict: args.strict, crlf: args.crlf, pad: args.pad };
    let mut rows = doc.rows();
    if args.lf_values {
        for v in rows.iter_mut().flatten() {
            if v.contains(&b'\r') {
                let s = String::from_utf8_lossy(v).replace("\r\n", "\n").replace('\r', "\n");
                *v = std::borrow::Cow::Owned(s.into_bytes());
            }
        }
    }
    match format(rows, opts) {
        Ok(bytes) => {
            match &args.out {
                Some(path) => std::fs::write(path, &bytes).map_err(|e| format!("{path}: {e}"))?,
                None => io::stdout().lock().write_all(&bytes).map_err(|e| e.to_string())?,
            }
            Ok(true)
        }
        Err(e) => {
            eprintln!("csvguard: cannot write {} portably: {e}", if f == "-" { "<stdin>" } else { &f });
            Ok(false)
        }
    }
}

fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn cmd_read(args: &Args) -> Result<bool, String> {
    let f = one_file(args)?;
    let src = load(&f)?;
    let mut o = String::new();
    match &args.reader {
        None => {
            for row in parse(&src).rows() {
                o.push('[');
                for (i, v) in row.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    json_string(&mut o, &String::from_utf8_lossy(v));
                }
                o.push_str("]\n");
            }
        }
        Some(id) => {
            let d = Dialect::from_id(id).ok_or_else(|| format!("no reader {id} (see csvguard readers)"))?;
            let text = std::str::from_utf8(&src).map_err(|_| "the reader models read UTF-8 text only".to_string())?;
            let reading = d.read(text);
            for row in &reading.rows {
                o.push('[');
                for (i, v) in row.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    match v {
                        Some(v) => json_string(&mut o, v),
                        None => o.push_str("null"),
                    }
                }
                o.push_str("]\n");
            }
            if reading.beyond_model() {
                eprintln!(
                    "{}: not followed to its end: the reader reads the same lines again and again, and the model stops there (runaway)",
                    d.id()
                );
                return Ok(false);
            }
            if let Some(e) = &reading.error {
                print!("{o}");
                eprintln!("{}: error: {e}", d.id());
                return Ok(false);
            }
        }
    }
    print!("{o}");
    Ok(true)
}

fn escape(bytes: &[u8]) -> String {
    let mut s = String::new();
    for c in String::from_utf8_lossy(bytes).chars() {
        match c {
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            '\0' => s.push_str("\\0"),
            '\u{feff}' => s.push_str("<BOM>"),
            '\u{fffd}' => s.push_str("<0xFF>"),
            c => s.push(c),
        }
    }
    s
}

fn cmd_explain(args: &Args) -> Result<bool, String> {
    let mut o = String::new();
    match args.files.as_slice() {
        [] => {
            for r in Rule::ALL {
                let strict = if r.strict_only() { " [strict]" } else { "" };
                o.push_str(&format!("{}  {:<50} {}{strict}\n", r.code(), r.summary(), readers_list(r)));
            }
        }
        codes => {
            for c in codes {
                let r = Rule::from_code(c).ok_or_else(|| format!("no rule {c} (csvguard explain lists them)"))?;
                o.push_str(&format!(
                    "{} {}{}\n",
                    r.code(),
                    r.summary(),
                    if r.strict_only() { " (strict profile only)" } else { "" }
                ));
                o.push_str(&format!("  {}\n", r.explain()));
                o.push_str(&format!("  readers: {}\n", readers_list(r)));
                for ex in r.examples() {
                    o.push_str(&format!("  example: {}\n", escape(ex)));
                }
            }
        }
    }
    print!("{o}");
    Ok(true)
}

fn cmd_readers() -> Result<bool, String> {
    for d in Dialect::ALL {
        println!("{:<10} {}", d.id(), d.describe());
    }
    Ok(true)
}
