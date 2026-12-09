//! `yamlguard`: YAML 1.2 checker, event printer and JSON converter, and what
//! 13 widely used YAML readers make of a file.

use std::io::Write;
use std::process::ExitCode;

use yamlguard::readers::{self, Finding, Reader, Reading};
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
  yamlguard readers [--json] [--readers LIST] [FILE...]
                                       where widely used YAML readers read a
                                       file differently (`no`, `010`, `1:30`,
                                       dates, `<<`, duplicate keys, `on:` ...)
  yamlguard readers --list             the readers and the versions modeled
  yamlguard scalar [--json] [--readers LIST] [VALUE...]
                                       how each reader reads a plain value
                                       (no VALUE: one per line of standard input)
  yamlguard load --reader NAME [FILE]  the documents as one reader loads them,
                                       one canonical JSON line each

options:
  --json                     check: one JSON line per file, {\"input\", \"ok\",
                             \"findings\": [], \"documents\"}, or when the file
                             is rejected {..., \"error\", \"kind\", \"line\",
                             \"column\", \"offset\"}
  --json                     readers, scalar: one JSON line per file or
                             value, {\"input\", \"ok\", \"findings\"} where
                             each finding has \"rule\" (yamlguard/yaml11-bool,
                             octal, sexagesimal, underscore, timestamp, null,
                             number, key-type, tag, merge-key, duplicate-key,
                             alias, documents, other), \"line\", \"column\",
                             \"document\", \"path\", \"source\", \"key\" and
                             \"readings\": [{\"readers\", \"value\" (canonical
                             form), \"text\"} or {\"readers\", \"refusal\"}]
  --readers LIST             readers, scalar: compare only these (names
                             from `readers --list`, comma-separated)
  --reader NAME              load: the reader
  --pretty                   json: indent by two spaces
  --max-depth N              deepest collection nesting (default 512)
  --max-alias-expansion N    most nodes aliases may expand to in `json`
                             (default 1000000; stops \"billion laughs\")
  -h, --help                 this help
  -V, --version              version

No FILE or `-` reads standard input. Input may be UTF-8, UTF-16 or UTF-32
(detected as YAML 1.2 section 5.2 says). Errors are FILE:LINE:COLUMN: message.

exit status: 0 valid, 1 invalid YAML (or `json`: not convertible to JSON;
`readers`, `scalar`: the readers disagree; `load`: the reader refuses the
file), 2 usage or I/O error
";

struct Opts {
    json: bool,
    pretty: bool,
    list: bool,
    limits: Limits,
    readers: Vec<Reader>,
    reader: Option<Reader>,
    files: Vec<String>,
}

fn reader_names(a: &str, v: Option<&String>) -> Vec<Reader> {
    let Some(v) = v else { cli::usage_error(format_args!("{a} needs reader names (see 'yamlguard readers --list')")) };
    if v == "all" {
        return Reader::ALL.to_vec();
    }
    v.split(',')
        .filter(|n| !n.is_empty())
        .map(|n| Reader::from_name(n.trim()).unwrap_or_else(|| cli::usage_error(format_args!("unknown reader '{n}' (see 'yamlguard readers --list')"))))
        .collect()
}

fn number(a: &str, v: Option<&String>) -> u64 {
    let Some(v) = v else { cli::usage_error(format_args!("{a} needs a number")) };
    match v.parse::<u64>() {
        Ok(n) if n > 0 => n,
        _ => cli::usage_error(format_args!("{a}: '{v}' is not a positive number")),
    }
}

fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts { json: false, pretty: false, list: false, limits: Limits::default(), readers: Reader::ALL.to_vec(), reader: None, files: Vec::new() };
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
            "--list" => o.list = true,
            "--readers" => {
                i += 1;
                o.readers = reader_names(a, args.get(i));
                if o.readers.len() < 2 {
                    cli::usage_error("--readers needs two readers or more to compare");
                }
            }
            "--reader" => {
                i += 1;
                let r = reader_names(a, args.get(i));
                if r.len() != 1 {
                    cli::usage_error("--reader takes one reader");
                }
                o.reader = Some(r[0]);
            }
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
        cli::usage_error("missing command (check, events, json, readers, scalar or load)");
    };
    if !matches!(cmd, "check" | "events" | "json" | "readers" | "scalar" | "load") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let mut o = parse_opts(&args[1..]);
    match cmd {
        "readers" if o.list => return list_readers(),
        "scalar" => return scalar_cmd(&o),
        "load" if o.reader.is_none() => cli::usage_error("load needs --reader NAME (see 'yamlguard readers --list')"),
        _ => {}
    }
    if o.files.is_empty() {
        o.files.push("-".to_string());
    }
    if cmd == "readers" {
        return readers_cmd(&o);
    }
    if cmd == "load" {
        return load_cmd(&o);
    }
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

fn emit(s: &str) {
    let mut out = std::io::stdout().lock();
    if let Err(e) = out.write_all(s.as_bytes()).and_then(|_| out.flush()) {
        cli::fatal(format_args!("standard output: {e}"));
    }
}

fn text_of(path: &str) -> Result<String, Error> {
    input::decode(&read(path))
}

fn list_readers() -> ExitCode {
    let mut s = String::from("NAME          YAML  LIBRARY                                            USED BY\n");
    for r in Reader::ALL {
        let v = match r.yaml_version() {
            "1.1" => "1.1",
            "1.2" => "1.2",
            _ => "1.2*",
        };
        s.push_str(&format!("{:<13} {:<5} {:<50} {}\n", r.name(), v, r.library(), r.used_by()));
    }
    s.push_str("\n1.2*: YAML 1.2 booleans, with YAML 1.1 octal (010) and `_` in numbers\n");
    emit(&s);
    ExitCode::SUCCESS
}

/// One reading per line: the value, padded, then the readers.
fn readings_text(readings: &[Reading], indent: &str, finding: Option<&Finding>) -> String {
    let texts: Vec<String> = readings.iter().map(|r| finding.map_or_else(|| r.describe(), |f| f.reading_text(r))).collect();
    let width = texts.iter().map(|t| t.chars().count()).max().unwrap_or(0).min(48);
    let mut s = String::new();
    for (t, r) in texts.iter().zip(readings) {
        let names: Vec<&str> = r.readers.iter().map(|x| x.name()).collect();
        s.push_str(&format!("{indent}{t:<width$}  {}\n", names.join(", ")));
    }
    s
}

fn finding_text(path: &str, f: &Finding) -> String {
    let at = if f.path.is_empty() { String::from("(document)") } else { f.path.clone() };
    let doc = if f.document > 0 { format!(" (document {})", f.document + 1) } else { String::new() };
    let what = match (f.source.as_str(), f.key) {
        ("", _) => String::new(),
        (s, true) => format!(" key `{}`", s.escape_debug()),
        (s, false) => format!(" = `{}`", s.escape_debug()),
    };
    format!("{path}:{}: {} [{}] {at}{what}{doc}\n  {}\n{}", f.mark, f.rule, f.rule.severity(), f.rule.explain(), readings_text(&f.readings, "    ", Some(f)))
}

fn finding_json(f: &Finding) -> String {
    let extra = format!(
        "\"line\":{},\"column\":{},\"document\":{},\"path\":{},\"source\":{},\"key\":{},\"readings\":{}",
        f.mark.line + 1,
        f.mark.column + 1,
        f.document,
        cli::json_str(&f.path),
        cli::json_str(&f.source),
        f.key,
        f.readings_json()
    );
    cli::finding_with(&format!("yamlguard/{}", f.rule), f.rule.severity(), &f.message(), &extra)
}

fn readers_cmd(o: &Opts) -> ExitCode {
    let mut ok = true;
    for f in &o.files {
        let report = text_of(f).and_then(|t| readers::compare_with(&t, &o.readers));
        match report {
            Err(e) => {
                ok = false;
                if o.json {
                    emit(&format!("{}\n", json_report(f, &Err(e))));
                } else {
                    emit(&format!("{f}:{}: not valid YAML 1.2: {}\n", e.mark, e.message));
                }
            }
            Ok(r) => {
                ok &= r.agree();
                if o.json {
                    let findings: Vec<String> = r.findings.iter().map(finding_json).collect();
                    let names: Vec<String> = r.readers.iter().map(|x| cli::json_str(x.name())).collect();
                    let report = format!("{{\"documents\":{},\"readers\":[{}]}}", r.documents, names.join(","));
                    emit(&format!("{}\n", cli::json_line(f, r.agree(), &findings, &report)));
                } else if r.agree() {
                    emit(&format!("{f}: the {} readers read it the same way\n", r.readers.len()));
                } else {
                    let mut s = String::new();
                    for x in &r.findings {
                        s.push_str(&finding_text(f, x));
                    }
                    s.push_str(&format!(
                        "{f}: {} place{} where the {} readers disagree\n",
                        r.findings.len(),
                        if r.findings.len() == 1 { "" } else { "s" },
                        r.readers.len()
                    ));
                    emit(&s);
                }
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn scalar_cmd(o: &Opts) -> ExitCode {
    let values: Vec<String> = if o.files.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::read_stdin_text(USAGE).lines().map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.trim().is_empty()).collect()
    } else {
        o.files.clone()
    };
    let mut ok = true;
    for v in &values {
        match readers::scalar_readings(v, &o.readers) {
            Err(e) => {
                ok = false;
                if o.json {
                    emit(&format!("{}\n", cli::json_line(v, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&e.message)))));
                } else {
                    emit(&format!("{}: {}\n", v.escape_debug(), e.message));
                }
            }
            Ok(readings) => {
                let rule = readers::scalar_rule(v, &readings);
                ok &= rule.is_none();
                let f = Finding {
                    rule: rule.unwrap_or(readers::Rule::Other),
                    document: 0,
                    mark: Default::default(),
                    path: String::from("k"),
                    source: v.clone(),
                    key: false,
                    readings,
                };
                if o.json {
                    let findings: Vec<String> = rule.iter().map(|r| cli::finding_with(&format!("yamlguard/{r}"), r.severity(), &f.message(), "")).collect();
                    emit(&format!("{}\n", cli::json_line(v, rule.is_none(), &findings, &format!("{{\"readings\":{}}}", f.readings_json()))));
                } else {
                    let head = rule.map(|r| format!(" ({r})")).unwrap_or_default();
                    emit(&format!("{}{head}\n{}", v.escape_debug(), readings_text(&f.readings, "    ", None)));
                }
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn load_cmd(o: &Opts) -> ExitCode {
    let Some(reader) = o.reader else { cli::usage_error("load needs --reader NAME") };
    if o.files.len() != 1 {
        cli::usage_error("load takes one file");
    }
    let f = &o.files[0];
    let text = match text_of(f) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{f}:{}: {}", e.mark, e.message);
            return ExitCode::from(1);
        }
    };
    match readers::read(reader, &text) {
        Ok(docs) => {
            let mut s = String::new();
            for d in &docs {
                s.push_str(&d.canonical());
                s.push('\n');
            }
            emit(&s);
            ExitCode::SUCCESS
        }
        Err(Ok(e)) => {
            eprintln!("{f}:{}: {reader} refuses the file ({}): {}", e.mark, e.refusal.code(), e.message);
            ExitCode::from(1)
        }
        Err(Err(e)) => {
            eprintln!("{f}:{}: {}", e.mark, e.message);
            ExitCode::from(1)
        }
    }
}
