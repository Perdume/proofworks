//! `mdparse [--commonmark|--gfm|--ai] [--html|--json|--runs] [--safe|--escape|--pass-html] [FILE]`
//!
//! Reads Markdown from FILE (or standard input) and writes HTML (default), the document
//! tree as JSON, or the styled runs of every paragraph, heading and table cell.
use std::io::Write;
use std::process::ExitCode;

use mdparse::{Event, NodeKind, Options, RawHtml, RunKind};

// The shared copy of scripts/cli_std.rs: formatted as the workspace formats it, not by
// this crate's wider rustfmt.toml, so it stays byte-identical.
#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str =
    "usage: mdparse [--commonmark|--gfm|--ai] [--html|--json|--runs] [--safe|--escape|--pass-html] [FILE]

Reads Markdown from FILE, or from standard input when FILE is missing or '-'.

  --commonmark  CommonMark 0.31.2 only (default)
  --gfm         GitHub Flavored Markdown: tables, strikethrough, autolinks, task lists, tag filter
  --ai          GFM + footnotes + math + CJK-friendly emphasis, ~~double~~ strikethrough only,
                bare links end before Korean particles, raw HTML escaped
  --html        write HTML (default)
  --json        write the document tree as JSON
  --runs        write one line per paragraph, heading or cell: its styled runs
  --safe        omit raw HTML and dangerous URLs (cmark's default safe mode)
  --escape      show raw HTML as text and drop dangerous URLs
  --pass-html   pass raw HTML through (default for --commonmark and --gfm)
  -h, --help    show this help
  -V, --version show the version

exit status: 0 written, 2 usage error or the input cannot be read or written
";

enum Out {
    Html,
    Json,
    Runs,
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut opts = Options::commonmark();
    let mut out = Out::Html;
    let mut html: Option<RawHtml> = None;
    let mut file: Option<String> = None;
    let mut operands_only = false;
    for a in std::env::args().skip(1) {
        if !operands_only {
            match a.as_str() {
                "--commonmark" => opts = Options::commonmark(),
                "--gfm" => opts = Options::gfm(),
                "--ai" => opts = Options::ai(),
                "--html" => out = Out::Html,
                "--json" => out = Out::Json,
                "--runs" => out = Out::Runs,
                "--safe" => html = Some(RawHtml::Omit),
                "--escape" => html = Some(RawHtml::Escape),
                "--pass-html" => html = Some(RawHtml::Pass),
                "--" => operands_only = true,
                _ if a.starts_with('-') && a != "-" => cli::usage_error(format_args!("unknown option '{a}'")),
                _ => {
                    if file.replace(a).is_some() {
                        cli::usage_error("more than one FILE");
                    }
                }
            }
        } else if file.replace(a).is_some() {
            cli::usage_error("more than one FILE");
        }
    }
    if let Some(h) = html {
        opts.raw_html = h;
    }
    let bytes = match file.as_deref() {
        None | Some("-") => cli::read_stdin(USAGE),
        Some(path) => std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}"))),
    };
    let input = String::from_utf8_lossy(&bytes);
    let doc = mdparse::parse(&input, &opts);
    let text = match out {
        Out::Html => mdparse::to_html(&doc, &opts),
        Out::Json => mdparse::to_json(&doc),
        Out::Runs => runs_text(&doc),
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(e) = stdout.write_all(text.as_bytes()).and_then(|_| stdout.flush()) {
        cli::fatal(format_args!("cannot write: {e}"));
    }
    ExitCode::SUCCESS
}

fn runs_text(doc: &mdparse::Document) -> String {
    let mut s = String::new();
    for ev in doc.walk() {
        let Event::Enter(id) = ev else { continue };
        let label = match doc.kind(id) {
            NodeKind::Paragraph => "p".to_string(),
            NodeKind::Heading(h) => format!("h{}", h.level),
            NodeKind::TableCell(c) => format!("cell{}", c.column),
            _ => continue,
        };
        s.push_str(&label);
        for r in mdparse::runs(doc, id) {
            let mut style = String::new();
            if r.strong {
                style.push('B');
            }
            if r.emph {
                style.push('I');
            }
            if r.strike {
                style.push('S');
            }
            if r.link.is_some() {
                style.push('L');
            }
            let kind = match r.kind {
                RunKind::Text => "",
                RunKind::Code => "code:",
                RunKind::Math => "math:",
                RunKind::SoftBreak => "soft:",
                RunKind::HardBreak => "br:",
                RunKind::Image => "img:",
                RunKind::FootnoteReference => "fn:",
                RunKind::Html => "html:",
            };
            s.push_str(&format!(" [{style}|{kind}{:?}]", r.text));
        }
        s.push('\n');
    }
    s
}
