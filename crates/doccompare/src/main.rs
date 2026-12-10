//! `doccompare` command line: what changed between two versions of a document.
use std::io::{Read, Write};
use std::process::ExitCode;

#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use doccompare::{Input, Options, Tracked, compare, csv, json, lin, read_side, report};

const USAGE: &str = "\
doccompare: what changed between two versions of a document (.docx, .hwp, .hwpx, .odt, .pdf, .txt)

usage:
  doccompare OLD NEW                  the changes, one per line: number, class, where, old → new
  doccompare report OLD NEW [-o FILE] the comparison report, one HTML file (print-ready)
  doccompare csv OLD NEW [-o FILE]    the change list as CSV (UTF-8 with BOM, for Excel)
  doccompare text FILE                the text that is compared, one paragraph or cell per line
  FILE may be - for standard input; -- ends the options.

options:
  --json                 one JSON line: input (OLD and NEW), ok (no change), findings (one per
                         class of change, amounts, dates, periods, ratios and clauses high),
                         then the comparison the offline page shows, views included
  --key-terms            only changes of amounts, dates, periods, ratios and clause numbers
  --exact                also spacing changes (띄어쓰기)
  --numbers              ignore how a number is written (1,000,000 = 1000000)
  --ignore-line-breaks   a single line break is a space; paragraphs end at blank lines
                         (text copied out of a PDF or a web page)
  --reject               read tracked changes as rejected (default: accepted)
  --no-moves             a moved paragraph is a deletion and an insertion
  --date TEXT            report: the date line (default: none)
  -o FILE                report, csv: write to FILE instead of standard output
  -h, --help             this help
  -V, --version          the version

exit status: 0 = no change (report, csv, text: done), 1 = changes,
2 = usage error or a file that cannot be read (the reason is printed)
";

#[derive(Default)]
struct Args {
    cmd: &'static str,
    files: Vec<String>,
    json: bool,
    key_terms: bool,
    out: Option<String>,
    date: Option<String>,
    opts: Options,
}

fn parse(argv: Vec<String>) -> Args {
    let mut a = Args { cmd: "diff", ..Args::default() };
    let mut it = argv.into_iter().enumerate();
    while let Some((i, s)) = it.next() {
        match s.as_str() {
            "--" => {
                a.files.extend(it.by_ref().map(|(_, s)| s));
                break;
            }
            "report" if i == 0 => a.cmd = "report",
            "csv" if i == 0 => a.cmd = "csv",
            "text" if i == 0 => a.cmd = "text",
            "--json" => a.json = true,
            "--key-terms" => a.key_terms = true,
            "--exact" => a.opts.ignore_space = false,
            "--numbers" => a.opts.ignore_number_format = true,
            "--ignore-line-breaks" => a.opts.ignore_line_breaks = true,
            "--reject" => a.opts.tracked = Tracked::Reject,
            "--no-moves" => a.opts.moves = false,
            "-o" | "--date" => {
                let Some((_, v)) = it.next() else { cli::usage_error(format_args!("option '{s}' needs a value")) };
                if s == "-o" { a.out = Some(v) } else { a.date = Some(v) }
            }
            _ => {
                cli::reject_option(&s);
                if s.starts_with('-') && s != "-" {
                    cli::usage_error(format_args!("unknown option '{s}'"));
                }
                a.files.push(s);
            }
        }
    }
    a
}

fn read(path: &str) -> Vec<u8> {
    if path == "-" {
        let mut v = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut v) {
            cli::fatal(format_args!("standard input: {e}"));
        }
        return v;
    }
    std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
}

fn name_of(path: &str) -> String {
    if path == "-" {
        return String::from("표준입력");
    }
    std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn write_out(out: &Option<String>, bytes: &[u8]) {
    let r = match out {
        Some(p) => std::fs::write(p, bytes).map_err(|e| format!("{p}: {e}")),
        None => std::io::stdout().write_all(bytes).map_err(|e| e.to_string()),
    };
    if let Err(e) = r {
        cli::fatal(e);
    }
}

/// One finding per class of change (CLI.md): amounts, dates, periods, ratios and clause
/// numbers are high, spacing and number format low, the rest medium.
fn findings(c: &doccompare::Comparison) -> Vec<String> {
    let mut v = Vec::new();
    for class in doccompare::Class::ALL {
        let n = c.changes.iter().filter(|x| x.class == class).count();
        if n == 0 {
            continue;
        }
        let sev = if class.is_key_term() {
            "high"
        } else if matches!(class, doccompare::Class::Format | doccompare::Class::Space) {
            "low"
        } else {
            "medium"
        };
        let msg = format!("{} 바뀐 곳 {n}곳", class.label_ko());
        v.push(cli::finding_with(&format!("doccompare/{}", class.name()), sev, &msg, &format!("\"count\":{n}")));
    }
    v
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let a = parse(std::env::args().skip(1).collect());
    if a.cmd == "text" {
        if a.files.len() != 1 {
            cli::usage_error("text takes one FILE");
        }
        let bytes = read(&a.files[0]);
        let side = read_side(&Input::file(&name_of(&a.files[0]), &bytes), &a.opts)
            .unwrap_or_else(|e| cli::fatal(format_args!("{}: {}", a.files[0], e.message_ko())));
        let mut out = String::new();
        for (i, u) in side.lin.units.iter().enumerate() {
            let w = side.lin.where_ko(i);
            let kind = match u.loc {
                lin::Loc::Para => "문단",
                lin::Loc::Heading(_) => "제목",
                lin::Loc::Cell { .. } => "표",
                lin::Loc::Note(k) => lin::note_ko(k),
            };
            out.push_str(&format!("{kind}\t{w}\t{}\n", side.lin.text[u.start..u.end].replace('\n', "⏎")));
        }
        write_out(&None, out.as_bytes());
        return ExitCode::SUCCESS;
    }
    if a.files.len() != 2 {
        cli::usage_error("expected two files: OLD NEW");
    }
    if a.files[0] == "-" && a.files[1] == "-" {
        cli::usage_error("only one of OLD and NEW can be standard input");
    }
    let (ba, bb) = (read(&a.files[0]), read(&a.files[1]));
    let (ia, ib) = (Input::file(&name_of(&a.files[0]), &ba), Input::file(&name_of(&a.files[1]), &bb));
    let c = match compare(&ia, &ib, &a.opts) {
        Ok(c) => c,
        Err(e) => {
            let file = &a.files[if e.side == 'a' { 0 } else { 1 }];
            if a.json && a.cmd == "diff" {
                let why = format!("{file}: {}", e.error.message_ko());
                let extra = format!("{{\"error\":{},\"side\":\"{}\"}}", cli::json_str(&why), e.side);
                println!("{}", cli::json_line_all(&a.files, false, &[], &extra));
                return ExitCode::from(2);
            }
            cli::fatal(format_args!("{file}: {}", e.error.message_ko()))
        }
    };
    match a.cmd {
        "report" => {
            write_out(&a.out, report::html(&c, a.date.as_deref()).as_bytes());
            ExitCode::SUCCESS
        }
        "csv" => {
            write_out(&a.out, &csv::changes(&c));
            ExitCode::SUCCESS
        }
        _ => {
            if a.json {
                println!(
                    "{}",
                    cli::json_line_all(&a.files, c.changes.is_empty(), &findings(&c), &json::meta(&c, true))
                );
            } else {
                for n in c.notes_ko() {
                    println!("# {n}");
                }
                print!("{}", c.text_report(a.key_terms));
            }
            if c.changes.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
    }
}
