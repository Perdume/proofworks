//! `treeflat` command line: JSON and XML API answers to one table.
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

use treeflat::{Arrays, Check, ColumnKind, Finding, Merged, Options, Report};

const USAGE: &str = "usage:
  treeflat flat [--path P] [--explode | --join SEP] [--tsv | --csv | --json] [FILE...]
  treeflat inspect [--json] [--path P] [--explode | --join SEP] [FILE...]
  treeflat checks

flat     reads each JSON or XML FILE (- or none: standard input), finds the
         list of records in it (response.body.items.item in a data.go.kr
         answer; --path names another, $ is the whole document) and writes
         one table: a column for each path below a record (a.b, a.b[0].c),
         numbers and text exactly as written. Several files are pages: their
         rows go into one table, columns joined by name. --explode makes a
         row of each element of an array inside a record; --join SEP puts
         an array in one cell, elements separated by SEP. Output: TSV
         (default), --csv (for Excel: UTF-8 with BOM, CRLF, a ' in front of
         text it would run as a formula), or --json: one JSON line for the
         run (input: the files, ok, findings, then record_paths, records,
         columns, kinds, why, rows). Findings go to standard error as FILE:
         severity: message [rule].
inspect  tells what each FILE holds: format and encoding, where the records
         are, rows, columns with their kinds (number, or text and why),
         header fields (resultCode, resultMsg, totalCount, pageNo,
         numOfRows), an API error explained in Korean, other lists. --json
         writes one JSON line per file (input, ok, findings, then format,
         encoding, declared_encoding, record_path, records, rows, columns,
         header, api_error, candidates, namespaces).
checks   lists every check: severity, rule and what it means.

Exit status: 0 read (no high finding); 1 a file is empty, broken, too deep,
not JSON or XML, not UTF-8, an HTML page or an API error instead of data, or
--path finds nothing; 2 usage or I/O error.";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("a command is required: flat, inspect or checks");
    };
    let rest = args[1..].to_vec();
    match cmd.as_str() {
        "flat" => flat(rest),
        "inspect" => inspect(rest),
        "checks" => {
            if let Some(a) = cli::operands(rest).first() {
                cli::usage_error(format_args!("checks takes no arguments ('{a}')"));
            }
            for c in Check::ALL {
                println!("{}\ttreeflat/{}\t{}", c.severity().as_str(), c.id(), c.about());
            }
            ExitCode::SUCCESS
        }
        other => {
            cli::reject_option(other);
            cli::usage_error(format_args!("unknown command '{other}'"))
        }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Out {
    Tsv,
    Csv,
    Json,
}

struct Args {
    opts: Options,
    out: Option<Out>,
    files: Vec<String>,
}

fn parse_args(args: Vec<String>, outputs: &[&str]) -> Args {
    let mut a = Args { opts: Options::default(), out: None, files: Vec::new() };
    let mut arrays: Option<Arrays> = None;
    let mut it = args.into_iter();
    while let Some(x) = it.next() {
        let set_out = |a: &mut Args, o: Out| {
            if a.out.is_some_and(|p| p != o) {
                cli::usage_error("choose one of --tsv, --csv and --json");
            }
            a.out = Some(o);
        };
        match x.as_str() {
            "--path" => {
                let v =
                    it.next().unwrap_or_else(|| cli::usage_error("--path needs a value (response.body.items.item, $)"));
                a.opts.path = Some(v);
            }
            "--explode" | "--join" => {
                let want = if x == "--explode" {
                    Arrays::Explode
                } else {
                    Arrays::Join(
                        it.next().unwrap_or_else(|| cli::usage_error("--join needs a separator (for example ';')")),
                    )
                };
                if arrays.is_some() {
                    cli::usage_error("choose one of --explode and --join");
                }
                arrays = Some(want);
            }
            "--tsv" | "--csv" | "--json" if outputs.contains(&x.as_str()) => {
                let o = match x.as_str() {
                    "--tsv" => Out::Tsv,
                    "--csv" => Out::Csv,
                    _ => Out::Json,
                };
                set_out(&mut a, o);
            }
            "--" => a.files.extend(it.by_ref()),
            _ => {
                if let Some(v) = x.strip_prefix("--path=") {
                    a.opts.path = Some(v.to_string());
                    continue;
                }
                cli::reject_option(&x);
                a.files.push(x);
            }
        }
    }
    a.opts.arrays = arrays.unwrap_or_default();
    if a.files.is_empty() {
        a.files.push("-".to_string());
    }
    if a.files.iter().filter(|f| *f == "-").count() > 1 {
        cli::usage_error("standard input (-) can be read only once");
    }
    a
}

fn read_input(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        return Ok(cli::read_stdin(USAGE));
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn finding_json(f: &Finding, file: Option<&str>) -> String {
    let mut extra = String::new();
    if let Some(file) = file {
        extra.push_str(&format!("\"file\":{}", cli::json_str(file)));
    }
    if f.line > 0 {
        if !extra.is_empty() {
            extra.push(',');
        }
        extra.push_str(&format!("\"line\":{}", f.line));
    }
    if f.count > 1 {
        if !extra.is_empty() {
            extra.push(',');
        }
        extra.push_str(&format!("\"count\":{}", f.count));
    }
    cli::finding_with(&f.rule(), f.severity().as_str(), &f.message, &extra)
}

fn finding_text(file: &str, f: &Finding) -> String {
    let at = if f.line > 0 { format!("{file}:{}", f.line) } else { file.to_string() };
    format!("{at}: {}: {} [{}]", f.severity().as_str(), f.message, f.rule())
}

fn flat(args: Vec<String>) -> ExitCode {
    let a = parse_args(args, &["--tsv", "--csv", "--json"]);
    let out = a.out.unwrap_or(Out::Tsv);
    let mut inputs = Vec::with_capacity(a.files.len());
    for f in &a.files {
        match read_input(f) {
            Ok(b) => inputs.push(b),
            Err(e) => cli::fatal(e),
        }
    }
    let mut merged = Merged::new();
    let mut ok = true;
    let mut paths = Vec::new();
    for b in &inputs {
        let r = treeflat::read(b, &a.opts);
        ok &= r.ok();
        if let Some(p) = &r.record_path {
            if !paths.contains(p) {
                paths.push(p.clone());
            }
        }
        merged.add(r);
    }
    let records = merged.records;
    let (table, page_findings, run_findings) = merged.finish();
    ok &= !run_findings.iter().any(|f| f.severity() == treeflat::Severity::High);
    let stdout = std::io::stdout();
    let mut o = stdout.lock();
    let written = match out {
        Out::Json => {
            let mut fs: Vec<String> = page_findings.iter().map(|(i, f)| finding_json(f, Some(&a.files[*i]))).collect();
            fs.extend(run_findings.iter().map(|f| finding_json(f, None)));
            let list: Vec<String> = paths.iter().map(|p| cli::json_str(p)).collect();
            let t = table.to_json();
            let report = format!("{{\"record_paths\":[{}],\"records\":{records},{}", list.join(","), &t[1..]);
            writeln!(o, "{}", cli::json_line_all(&a.files, ok, &fs, &report))
        }
        Out::Tsv | Out::Csv => {
            for (i, f) in &page_findings {
                eprintln!("treeflat: {}", finding_text(&a.files[*i], f));
            }
            for f in &run_findings {
                eprintln!("treeflat: {}", finding_text(&a.files.join(", "), f));
            }
            if table.columns.is_empty() && table.rows.is_empty() {
                // No records (an error or an empty answer): no table, not an empty line.
                Ok(())
            } else {
                o.write_all(if out == Out::Csv { table.to_csv() } else { table.to_tsv() }.as_bytes())
            }
        }
    };
    if let Err(e) = written.and_then(|_| o.flush()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            cli::fatal(format_args!("cannot write: {e}"));
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn inspect(args: Vec<String>) -> ExitCode {
    let a = parse_args(args, &["--json"]);
    let json = a.out == Some(Out::Json);
    let (mut bad, mut io) = (false, false);
    let stdout = std::io::stdout();
    let mut o = stdout.lock();
    for f in &a.files {
        let b = match read_input(f) {
            Ok(b) => b,
            Err(e) => {
                io = true;
                if json {
                    let line = format!(
                        "{{\"input\":{},\"ok\":false,\"error\":{},\"findings\":[]}}",
                        cli::json_str(f),
                        cli::json_str(&e)
                    );
                    let _ = writeln!(o, "{line}");
                } else {
                    eprintln!("treeflat: {e}");
                }
                continue;
            }
        };
        let r = treeflat::read(&b, &a.opts);
        bad |= !r.ok();
        let res = if json {
            let fs: Vec<String> = r.findings.iter().map(|x| finding_json(x, None)).collect();
            writeln!(o, "{}", cli::json_line(f, r.ok(), &fs, &r.to_json()))
        } else {
            write!(o, "{}", describe(f, &r))
        };
        if let Err(e) = res {
            if e.kind() == std::io::ErrorKind::BrokenPipe {
                break;
            }
            cli::fatal(format_args!("cannot write: {e}"));
        }
    }
    let _ = o.flush();
    if io {
        ExitCode::from(2)
    } else if bad {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn describe(file: &str, r: &Report) -> String {
    let mut s = format!("{file}\n");
    let mut how = String::new();
    if let Some(e) = r.encoding {
        how.push_str(e.as_str());
    }
    if let Some(d) = &r.declared_encoding {
        how.push_str(&format!(", declared {d}"));
    }
    let format = r.format.map_or("-", |f| f.as_str());
    s.push_str(&format!("  format: {format} ({how})\n"));
    match &r.record_path {
        Some(p) => s.push_str(&format!("  records: {p}: {} records, {} rows\n", r.records, r.table.rows.len())),
        None => s.push_str("  records: none\n"),
    }
    let h = &r.header;
    let fields = [
        ("resultCode", &h.result_code),
        ("resultMsg", &h.result_msg),
        ("totalCount", &h.total_count),
        ("pageNo", &h.page_no),
        ("numOfRows", &h.num_of_rows),
    ];
    let shown: Vec<String> = fields.iter().filter_map(|(k, v)| v.as_ref().map(|v| format!("{k}={v}"))).collect();
    if !shown.is_empty() {
        s.push_str(&format!("  header: {}\n", shown.join(", ")));
    }
    if let Some(e) = &r.api_error {
        s.push_str(&format!("  API error {}: {}\n", e.code, e.explain));
        if !e.message.is_empty() {
            s.push_str(&format!("    (API: {})\n", e.message));
        }
    }
    if !r.table.columns.is_empty() {
        s.push_str(&format!("  columns ({}):\n", r.table.columns.len()));
        for c in &r.table.columns {
            let kind = match (c.kind, c.why) {
                (ColumnKind::Number, _) => String::from("number"),
                (ColumnKind::Text, Some(w)) => format!("text ({}: {})", w.id(), w.about()),
                (ColumnKind::Text, None) => String::from("text"),
            };
            s.push_str(&format!("    {}\t{kind}\n", c.name));
        }
    }
    let others: Vec<String> = r
        .candidates
        .iter()
        .filter(|(p, _)| Some(p) != r.record_path.as_ref())
        .take(10)
        .map(|(p, n)| format!("{p} ({n})"))
        .collect();
    if !others.is_empty() {
        s.push_str(&format!("  other lists: {}\n", others.join(", ")));
    }
    if !r.namespaces.is_empty() {
        let ns: Vec<String> =
            r.namespaces.iter().map(|(p, u)| if p.is_empty() { u.clone() } else { format!("{p}={u}") }).collect();
        s.push_str(&format!("  namespaces: {}\n", ns.join(", ")));
    }
    for f in &r.findings {
        s.push_str(&format!("  {}: {} [{}]\n", f.severity().as_str(), f.message, f.rule()));
    }
    s
}
