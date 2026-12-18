//! `apidata`: public data API answers (JSON, XML) to one Excel table.

use std::io::Write;
use std::process::ExitCode;

use apidata::json::{self, Json};
use apidata::treeflat::{Arrays, ColumnKind, Severity};
use apidata::{Converted, Finding, Input, Settings, Target, commas, convert, report, severity_ko, wasm, write};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
apidata: public data API answers (JSON, XML) to one Excel table

usage:
  apidata check [--path P] [--explode | --join SEP] [--json] [FILE...]
      What each answer holds, in Korean: where the records are and how many,
      each column as a number or as text (and why), the header fields
      (resultCode, totalCount, pageNo, numOfRows) and an API error explained.
      --json: one JSON line per FILE (input, ok, findings, then format,
      encoding, record_path, records, rows, header, api_error, candidates,
      columns).
  apidata convert [OPTIONS] [-o OUT] [FILE...]
      Every FILE (the pages of one request, or several requests) into one
      table, columns joined by name, written as OUT (default: the first FILE's
      name with .xlsx or .csv, in the current folder; - for standard output).

FILE: a JSON or XML answer saved from an API (UTF-8, UTF-16 or EUC-KR);
- or none: standard input.

convert options:
  --path P        where the records are (default: found, e.g.
                  response.body.items.item; $ is the whole document)
  --explode       a row for each element of an array inside a record
  --join SEP      an array inside a record in one cell, elements separated
                  by SEP (default: a column per element, tags[0], tags[1])
  --drop NAME     leave column NAME out (repeat for more)
  --text NAME     keep column NAME as text even when it holds numbers
  --to xlsx|csv   xlsx (default): numbers as numbers, codes, leading zeros
                  and long numbers as text, a second sheet 정보 with the
                  files, columns and problems; csv: UTF-8 with BOM, CRLF
  --json          print the summary as one JSON line for the run (what the
                  web page gets): input (the FILEs), ok, findings, then
                  files, records, rows, columns, dropped, target, filename,
                  numbers, preview
  --opts JSON     options as the web page sends them (replaces the above)

Exit status: 0 every file was read and the table written; 1 a file could not
be read as an answer (broken, empty, an HTML page, an API error instead of
data) or there is no table to write; 2 usage or I/O error.";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("a command is required: check or convert");
    };
    let rest = args[1..].to_vec();
    match cmd.as_str() {
        "check" => check(rest),
        "convert" => convert_cmd(rest),
        other => {
            cli::reject_option(other);
            cli::usage_error(format_args!("unknown command '{other}'"))
        }
    }
}

struct Args {
    settings: Settings,
    target: Target,
    out: Option<String>,
    json: bool,
    opts: Option<String>,
    files: Vec<String>,
}

fn parse_args(args: Vec<String>, convert: bool) -> Args {
    let mut a = Args {
        settings: Settings::default(),
        target: Target::Xlsx,
        out: None,
        json: false,
        opts: None,
        files: Vec::new(),
    };
    let mut it = args.into_iter();
    let value = |it: &mut std::vec::IntoIter<String>, flag: &str| -> String {
        it.next().unwrap_or_else(|| cli::usage_error(format_args!("{flag} needs a value")))
    };
    let mut arrays_set = false;
    while let Some(x) = it.next() {
        let only_convert = |flag: &str| {
            if !convert {
                cli::usage_error(format_args!("{flag} is an option of convert"));
            }
        };
        match x.as_str() {
            "--" => {
                a.files.extend(it.by_ref());
            }
            "--json" => a.json = true,
            "--path" => a.settings.path = Some(value(&mut it, "--path")),
            "--explode" | "--join" => {
                if arrays_set {
                    cli::usage_error("--explode and --join go one at a time");
                }
                arrays_set = true;
                a.settings.arrays =
                    if x == "--explode" { Arrays::Explode } else { Arrays::Join(value(&mut it, "--join")) };
            }
            "--drop" => {
                only_convert("--drop");
                a.settings.drops.push(value(&mut it, "--drop"));
            }
            "--text" => {
                only_convert("--text");
                a.settings.as_text.push(value(&mut it, "--text"));
            }
            "--to" => {
                only_convert("--to");
                let v = value(&mut it, "--to");
                a.target = Target::from_code(&v)
                    .unwrap_or_else(|| cli::usage_error(format_args!("--to takes xlsx or csv, not '{v}'")));
            }
            "-o" | "--output" => {
                only_convert("-o");
                a.out = Some(value(&mut it, "-o"));
            }
            "--opts" => {
                only_convert("--opts");
                a.opts = Some(value(&mut it, "--opts"));
            }
            _ => {
                cli::reject_option(&x);
                if x.len() > 1 && x.starts_with('-') && x != "-" {
                    cli::usage_error(format_args!("unknown option '{x}'"));
                }
                a.files.push(x);
            }
        }
    }
    if a.files.is_empty() {
        cli::stdin_or_usage(USAGE);
        a.files.push(String::from("-"));
    }
    a
}

/// The bytes of FILE (`-` is standard input).
fn read_file(f: &str) -> Vec<u8> {
    if f == "-" {
        return cli::read_stdin(USAGE);
    }
    std::fs::read(f).unwrap_or_else(|e| cli::fatal(format_args!("cannot read {f}: {e}")))
}

fn check(args: Vec<String>) -> ExitCode {
    let a = parse_args(args, false);
    let mut all_ok = true;
    let mut stdout = std::io::stdout().lock();
    for f in &a.files {
        let bytes = read_file(f);
        // The findings a conversion of this one file reports, but for "no table": an
        // answer with no records is read fine.
        let c = convert(&[Input { name: f, bytes: &bytes }], &a.settings);
        let page = &c.pages[0];
        let findings: Vec<Finding> = c.findings.iter().filter(|x| x.id != "no-table").cloned().collect();
        all_ok &= page.ok;
        let line = if a.json { report::check_line(f, page, &findings) } else { human_page(f, page, &findings) };
        if writeln!(stdout, "{line}").is_err() {
            break;
        }
    }
    if all_ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn human_page(f: &str, p: &apidata::Page, findings: &[Finding]) -> String {
    let mut s = format!("{f}:");
    let format = p.format.map_or("JSON·XML 아님", |x| if x == apidata::treeflat::Format::Json { "JSON" } else { "XML" });
    let enc = p.encoding.map_or("", apidata::encoding_ko);
    s.push_str(&format!("\n  형식: {format} {enc}"));
    if let Some(e) = &p.api_error {
        s.push_str(&format!("\n  API 오류 {}: {}", e.code, e.explain));
        if !e.message.is_empty() {
            s.push_str(&format!(" [{}]", e.message));
        }
    }
    if let Some(path) = &p.record_path {
        s.push_str(&format!("\n  목록: {path} ({}건, {}행)", commas(p.records), commas(p.rows)));
    }
    let h = &p.header;
    if h.total_count.is_some() || h.page_no.is_some() || h.num_of_rows.is_some() {
        s.push_str(&format!(
            "\n  머리 정보: totalCount {} · pageNo {} · numOfRows {}",
            h.total_count.as_deref().unwrap_or("-"),
            h.page_no.as_deref().unwrap_or("-"),
            h.num_of_rows.as_deref().unwrap_or("-")
        ));
    }
    if !p.columns.is_empty() {
        s.push_str(&format!("\n  열 {}개:", p.columns.len()));
        for c in &p.columns {
            let kind = if c.kind == ColumnKind::Number { "숫자" } else { "글자" };
            let why = c.why.map(|w| format!(" ({})", w.about())).unwrap_or_default();
            s.push_str(&format!("\n    {}\t{kind}{why}", c.name));
        }
    }
    if p.candidates.len() > 1 {
        let list: Vec<String> = p.candidates.iter().map(|(path, n)| format!("{path} ({n})")).collect();
        s.push_str(&format!("\n  다른 목록: {}", list.join(", ")));
    }
    for x in findings {
        s.push_str(&format!("\n  {}: {} [{}]", severity_ko(x.severity), x.message, x.rule()));
    }
    s
}

fn convert_cmd(args: Vec<String>) -> ExitCode {
    let a = parse_args(args, true);
    let files: Vec<(String, Vec<u8>)> = a.files.iter().map(|f| (f.clone(), read_file(f))).collect();
    if let Some(o) = &a.opts {
        // the web page's options and summary, byte for byte the page's file
        if json::parse(o).is_none() {
            cli::usage_error("--opts is not a JSON object");
        }
        let refs: Vec<(String, &[u8])> = files.iter().map(|(n, b)| (n.clone(), b.as_slice())).collect();
        let (meta, bytes) = wasm::convert_json(&refs, &a.files, o).unwrap_or_else(|e| cli::fatal(e));
        let j = json::parse(&meta).unwrap_or(Json::Null);
        let ok = j.get("ok").and_then(Json::as_bool).unwrap_or(false);
        let name = j.get("filename").and_then(Json::as_str).unwrap_or("공공데이터.xlsx").to_string();
        if !bytes.is_empty() {
            put(a.out.as_deref().unwrap_or(&name), &bytes);
        }
        if a.json {
            println!("{meta}");
        }
        return if ok { ExitCode::SUCCESS } else { ExitCode::from(1) };
    }
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
    let c = convert(&inputs, &a.settings);
    let out = write(&c, a.target);
    let path = a.out.clone().unwrap_or_else(|| out.filename.clone());
    if !out.bytes.is_empty() {
        put(&path, &out.bytes);
    }
    let ok = c.ok && !out.findings.iter().any(|f| f.severity == Severity::High);
    if a.json {
        println!("{}", report::convert_json(&a.files, &c, &out, 50, false));
    } else {
        summary(&c, &out, &path);
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn put(path: &str, bytes: &[u8]) {
    if path == "-" {
        let mut o = std::io::stdout().lock();
        if o.write_all(bytes).and_then(|_| o.flush()).is_err() {
            cli::fatal("cannot write standard output");
        }
        return;
    }
    std::fs::write(path, bytes).unwrap_or_else(|e| cli::fatal(format_args!("cannot write {path}: {e}")));
}

/// A few lines on standard error: what was written and what is wrong.
fn summary(c: &Converted, out: &apidata::Output, path: &str) {
    let mut e = std::io::stderr().lock();
    for f in c.findings.iter().chain(out.findings.iter()) {
        let file = f.file.and_then(|i| c.pages.get(i)).map_or(String::new(), |p| format!("{}: ", p.name));
        let _ = writeln!(e, "{file}{}: {} [{}]", severity_ko(f.severity), f.message, f.rule());
    }
    if out.bytes.is_empty() {
        let _ = writeln!(e, "apidata: 표로 만들 내용이 없어 파일을 쓰지 않았어요");
        return;
    }
    let text = c.columns.iter().filter(|x| x.kind == ColumnKind::Text).count();
    let _ = writeln!(
        e,
        "apidata: {} 씀: {}행 × {}열 (파일 {}개, 숫자 칸 {}개, 글자로 둔 열 {}개)",
        if path == "-" { "표준출력" } else { path },
        commas(c.table.rows.len()),
        c.table.columns.len(),
        c.pages.len(),
        commas(out.numbers),
        text
    );
}
