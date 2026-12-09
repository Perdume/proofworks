//! `aidoc` command line (CLI.md conventions through the shared `cli_std.rs`).
use aidoc::{Form, Input, Options};
use std::io::Write;
use std::process::ExitCode;

// a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "aidoc: AI answers (Markdown or copied web page HTML) to Hangul and Word documents

usage:
  aidoc hwpx <answer> [-o <out.hwpx>] [options]   write a Hangul document
  aidoc docx <answer> [-o <out.docx>] [options]   write a Word document
  aidoc text <answer> [options]                   the text without Markdown symbols (clean copy)
  aidoc show <answer> [--json] [options]          what the answer holds (--json: everything the page shows)
  aidoc model <answer> [options]                  the document model as JSON (docxwrite / hwpxwrite JSON)
  aidoc -h | --help | -V | --version

<answer> is a file, or - (or nothing, from a pipe) for standard input. Default output: the title of the
answer (its first heading or line) with .hwpx / .docx, in the current folder.

options:
  --form basic|report|gongmun   기본 (as the answer looks) / 보고서 (headings 1. 가. 1)) /
                                공문 (one item hierarchy 1. 가. 1) 가) (1) (가) ① ㉮, \"끝.\")
  --md | --html                 read the answer as Markdown / HTML (default: HTML if it looks like a page)
  --no-end-mark                 공문: do not add \"끝.\"
  --no-link-urls                do not print link addresses after the link text
  --no-fix                      공문: do not fix dates, times, amounts, spacing (the gongmun engine)
  --title <text>                document title (default: the first heading or line)

exit status: 0 ok, 2 usage or I/O error";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("no command given (hwpx, docx, text, show or model)");
    };
    if !matches!(cmd, "hwpx" | "docx" | "text" | "show" | "model") {
        let what = if cmd.starts_with('-') {
            "option"
        } else {
            "command"
        };
        cli::usage_error(format_args!("unknown {what} '{cmd}'"));
    }
    let mut opts = Options::default();
    let mut input: Option<String> = None;
    let mut out: Option<String> = None;
    let mut as_json = false;
    let mut it = args[1..].iter();
    let mut operand = |s: &str| {
        if input.replace(s.to_string()).is_some() {
            cli::usage_error("one answer at a time");
        }
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--form" => match it.next().and_then(|f| Form::from_name(f)) {
                Some(f) => opts.form = f,
                None => cli::usage_error("--form takes basic, report or gongmun"),
            },
            "--md" => opts.input = Input::Markdown,
            "--html" => opts.input = Input::Html,
            "--no-end-mark" => opts.end_mark = false,
            "--no-link-urls" => opts.link_urls = false,
            "--no-fix" => opts.fix_notation = false,
            "--title" => match it.next() {
                Some(t) => opts.title = t.clone(),
                None => cli::usage_error("--title takes a text"),
            },
            "--json" => as_json = true,
            "-o" => match it.next() {
                Some(o) => out = Some(o.clone()),
                None => cli::usage_error("-o takes a file name"),
            },
            "--" => {
                for rest in it.by_ref() {
                    operand(rest);
                }
            }
            s if s.starts_with('-') && s != "-" => {
                cli::usage_error(format_args!("unknown option '{s}'"))
            }
            s => operand(s),
        }
    }
    let raw = match input.as_deref() {
        None | Some("-") => cli::read_stdin(USAGE),
        Some(path) => match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => cli::fatal(format_args!("{path}: {e}")),
        },
    };
    let src = String::from_utf8_lossy(&raw).into_owned();
    let (doc, notes) = aidoc::convert(&src, &opts);
    let look = aidoc::look(&opts);
    match cmd {
        "hwpx" | "docx" => {
            let bytes = if cmd == "hwpx" {
                aidoc::hwpx(&doc, &opts)
            } else {
                aidoc::docx(&doc, &opts)
            };
            let path = out.unwrap_or_else(|| format!("{}.{cmd}", aidoc::file_stem(&doc.title)));
            if let Err(e) = std::fs::write(&path, &bytes) {
                cli::fatal(format_args!("{path}: {e}"));
            }
            let s = aidoc::summary(&doc);
            eprintln!(
                "aidoc: {path} ({} bytes, {}): {} headings, {} lists, {} tables, {} code blocks",
                bytes.len(),
                opts.form.name(),
                s.headings,
                s.lists,
                s.tables,
                s.code_blocks
            );
        }
        "text" => {
            let _ = std::io::stdout().write_all(aidoc::render::text(&doc, look).as_bytes());
        }
        "show" => {
            if as_json {
                println!("{}", aidoc::describe(&src, &opts));
            } else {
                let s = aidoc::summary(&doc);
                println!("title: {}", doc.title);
                println!(
                    "headings {} · paragraphs {} · lists {} ({} items) · tables {} ({} cells) · code {} · quotes {} · links {}",
                    s.headings,
                    s.paragraphs,
                    s.lists,
                    s.items,
                    s.tables,
                    s.cells,
                    s.code_blocks,
                    s.quotes,
                    s.links
                );
                if notes.levels_fixed > 0 {
                    println!(
                        "headings brought one level below the previous: {}",
                        notes.levels_fixed
                    );
                }
                if notes.headings_to_items > 0 {
                    println!(
                        "headings as numbered items (gongmun): {}",
                        notes.headings_to_items
                    );
                }
                if notes.too_deep > 0 {
                    println!(
                        "items deeper than the eight official levels: {}",
                        notes.too_deep
                    );
                }
                if notes.end_mark {
                    println!("end mark added: 끝.");
                }
            }
        }
        "model" => println!("{}", docxwrite::json::to_json(&doc)),
        _ => unreachable!("commands are checked above"),
    }
    ExitCode::SUCCESS
}
