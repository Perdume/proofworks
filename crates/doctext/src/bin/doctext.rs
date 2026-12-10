//! `doctext`: body text with structure from DOCX, HWPX, ODT and TXT.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use doctext::{Hidden, Kind, Options, Parts, Revisions, Sniff, detect, extract_with, json, plain, sniff};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
doctext: body text with structure from Word (.docx), Hangul (.hwpx), OpenDocument (.odt) and .txt

usage:
  doctext [OPTIONS] PATH...
      Print each document's text: one line per paragraph, list numbers and
      bullets first, table rows as tab-separated cells, then [각주 1], [미주 i],
      [머리말], [꼬리말] lines for notes, headers and footers.
      PATH is an unpacked package (unzip report.docx -d report) or a .txt file
      (UTF-8). Without PATH, standard input is read as one file.
      A .docx/.hwpx/.odt file given as is is not unpacked: unzip it first.
      Old .hwp and .doc files are recognised and refused with what to do.

options:
  --json                      one JSON object per input (JSON Lines): input, ok,
                              kind, has_revisions, has_hidden, blocks (or error)
  --kind docx|hwpx|odt|txt    the format (default: from the part names)
  --revisions accept|reject|show
                              tracked changes: the accepted reading (default),
                              the rejected one, or both with marks in --json
  --drop-hidden               leave out hidden text (kept and marked by default)
  --no-notes                  no footnotes and endnotes
  --no-headers                no headers and footers
  --sniff                     only say what each file is (and why it cannot be read)
  -h, --help                  print this help
  -V, --version               print the version

exit status: 0 every input read, 1 an input could not be read (old .hwp/.doc,
packed ZIP, broken XML), 2 usage or I/O error";

struct Args {
    json: bool,
    sniff_only: bool,
    kind: Option<Kind>,
    opts: Options,
    paths: Vec<String>,
}

fn parse_args() -> Args {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { json: false, sniff_only: false, kind: None, opts: Options::default(), paths: Vec::new() };
    let mut i = 0;
    let mut rest = false;
    while i < raw.len() {
        let s = raw[i].as_str();
        if rest {
            a.paths.push(s.to_string());
            i += 1;
            continue;
        }
        let mut value = |name: &str| -> String {
            i += 1;
            raw.get(i).cloned().unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")))
        };
        match s {
            "--" => rest = true,
            "--json" => a.json = true,
            "--sniff" => a.sniff_only = true,
            "--drop-hidden" => a.opts.hidden = Hidden::Drop,
            "--no-notes" => a.opts.notes = false,
            "--no-headers" => a.opts.headers = false,
            "--kind" => {
                let v = value("--kind");
                a.kind =
                    Some(Kind::from_name(&v).unwrap_or_else(|| cli::usage_error(format_args!("unknown kind '{v}'"))));
            }
            "--revisions" => {
                let v = value("--revisions");
                a.opts.revisions = match v.as_str() {
                    "accept" => Revisions::Accept,
                    "reject" => Revisions::Reject,
                    "show" => Revisions::Show,
                    _ => cli::usage_error(format_args!("unknown --revisions value '{v}'")),
                };
            }
            _ => {
                cli::reject_option(s);
                if s.len() > 1 && s.starts_with('-') && s != "-" {
                    cli::usage_error(format_args!("unknown option '{s}'"));
                }
                a.paths.push(s.to_string());
            }
        }
        i += 1;
    }
    a
}

/// Every file below `dir`, as (relative name with `/`, bytes).
fn read_dir(dir: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    let mut total = 0usize;
    while let Some(d) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let ft = e.file_type()?;
            if ft.is_dir() {
                stack.push(p);
            } else if ft.is_file() {
                let rel = p.strip_prefix(dir).unwrap_or(&p);
                let name: Vec<String> =
                    rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                let bytes = std::fs::read(&p)?;
                total += bytes.len();
                if total > 1 << 30 {
                    return Err(std::io::Error::other("more than 1 GiB of parts"));
                }
                out.push((name.join("/"), bytes));
            }
        }
    }
    Ok(out)
}

enum Input {
    Parts(Vec<(String, Vec<u8>)>),
    File(Vec<u8>),
}

fn load(path: &str, usage: &str) -> std::io::Result<Input> {
    if path == "-" {
        cli::stdin_or_usage(usage);
        return Ok(Input::File(cli::read_stdin(usage)));
    }
    let p = Path::new(path);
    if p.is_dir() { Ok(Input::Parts(read_dir(p)?)) } else { Ok(Input::File(std::fs::read(p)?)) }
}

struct Outcome {
    kind: Option<Kind>,
    result: Result<doctext::Doc, String>,
    sniffed: Option<Sniff>,
}

fn process(input: &Input, a: &Args) -> Outcome {
    match input {
        Input::File(bytes) => {
            let s = sniff(bytes);
            if a.sniff_only {
                return Outcome { kind: None, result: Ok(doctext::Doc::default()), sniffed: Some(s) };
            }
            if s == Sniff::Zip {
                return Outcome {
                    kind: None,
                    result: Err("a ZIP package: unpack it first (unzip FILE -d DIR) and give the directory".into()),
                    sniffed: Some(s),
                };
            }
            if !s.readable() && a.kind.is_none_or(|k| k == Kind::Txt) {
                return Outcome { kind: None, result: Err(s.message().into()), sniffed: Some(s) };
            }
            let kind = a.kind.unwrap_or(Kind::Txt);
            let mut parts = Parts::new();
            let name = match kind {
                Kind::Odt => "content.xml",
                Kind::Docx => "word/document.xml",
                Kind::Hwpx => "Contents/section0.xml",
                Kind::Txt => "text.txt",
            };
            parts.insert(name, bytes);
            Outcome {
                kind: Some(kind),
                result: extract_with(&parts, kind, &a.opts).map_err(|e| e.to_string()),
                sniffed: Some(s),
            }
        }
        Input::Parts(items) => {
            let parts: Parts = items.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
            if a.sniff_only {
                let k = detect(&parts);
                return Outcome { kind: k, result: Ok(doctext::Doc::default()), sniffed: None };
            }
            let Some(kind) = a.kind.or_else(|| detect(&parts)) else {
                return Outcome {
                    kind: None,
                    result: Err(
                        "not an unpacked .docx, .hwpx or .odt (no word/document.xml, Contents/, content.xml)".into()
                    ),
                    sniffed: None,
                };
            };
            Outcome {
                kind: Some(kind),
                result: extract_with(&parts, kind, &a.opts).map_err(|e| e.to_string()),
                sniffed: None,
            }
        }
    }
}

fn sniff_name(s: Sniff) -> &'static str {
    match s {
        Sniff::Zip => "zip",
        Sniff::Hwp5 => "hwp5",
        Sniff::Hwp3 => "hwp3",
        Sniff::Doc => "doc",
        Sniff::Encrypted => "encrypted",
        Sniff::Cfb => "cfb",
        Sniff::Rtf => "rtf",
        Sniff::Pdf => "pdf",
        Sniff::Xml => "xml",
        Sniff::Text => "text",
        Sniff::Unknown => "unknown",
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let a = parse_args();
    let mut paths = a.paths.clone();
    if paths.is_empty() {
        cli::stdin_or_usage(USAGE);
        paths.push("-".into());
    }
    let mut failed = false;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let many = paths.len() > 1;
    for path in &paths {
        let input = match load(path, USAGE) {
            Ok(i) => i,
            Err(e) => cli::fatal(format_args!("{path}: {e}")),
        };
        let o = process(&input, &a);
        let ok = o.result.is_ok()
            && match (a.sniff_only, o.sniffed) {
                (false, _) => true,
                (true, Some(s)) => s.readable(),
                (true, None) => o.kind.is_some(),
            };
        failed |= !ok;
        let shown = if path == "-" { "(stdin)" } else { path.as_str() };
        if a.json {
            let mut line = String::from("{\"input\":");
            json::push_str(&mut line, shown);
            line.push_str(&format!(",\"ok\":{ok}"));
            if let Some(k) = o.kind {
                line.push_str(&format!(",\"kind\":\"{}\"", k.name()));
            }
            if let Some(s) = o.sniffed {
                line.push_str(&format!(",\"format\":\"{}\"", sniff_name(s)));
                if !s.readable() {
                    line.push_str(",\"message\":");
                    json::push_str(&mut line, s.message());
                }
            }
            match &o.result {
                Ok(doc) if !a.sniff_only => {
                    let body = json::to_json(doc);
                    line.push(',');
                    line.push_str(&body[1..body.len() - 1]);
                }
                Ok(_) => {}
                Err(e) => {
                    line.push_str(",\"error\":");
                    json::push_str(&mut line, e);
                }
            }
            line.push('}');
            let _ = writeln!(out, "{line}");
            continue;
        }
        if a.sniff_only {
            let what = match (o.sniffed, o.kind) {
                (Some(s), _) => format!("{} ({})", sniff_name(s), s.message()),
                (None, Some(k)) => format!("unpacked {}", k.name()),
                (None, None) => "unknown directory".into(),
            };
            let _ = writeln!(out, "{shown}: {what}");
            continue;
        }
        match &o.result {
            Ok(doc) => {
                if many {
                    let _ = writeln!(out, "==> {shown} <==");
                }
                let _ = out.write_all(plain(doc).as_bytes());
            }
            Err(e) => {
                let _ = out.flush();
                eprintln!("{}: {shown}: {e}", cli::NAME);
            }
        }
    }
    let _ = out.flush();
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
