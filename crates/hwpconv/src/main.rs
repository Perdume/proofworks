//! `hwpconv` command line (CLI.md conventions through the shared `cli_std.rs`).
use hwpconv::Format;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

// a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh): not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "hwpconv: Hangul .hwp documents to HWPX, Word, Markdown and text, and their pictures

usage:
  hwpconv hwpx   <file.hwp>... [-o <out>]   Hangul HWPX (.hwpx)
  hwpconv docx   <file.hwp>... [-o <out>]   Word (.docx)
  hwpconv md     <file.hwp>... [-o <out>]   Markdown; pictures linked as 그림/<name>
  hwpconv text   <file.hwp>... [-o <out>]   plain text
  hwpconv images <file.hwp>... [-o <out>]   the pictures stored in the document, as 그림/<name> in a .zip
  hwpconv report <file.hwp>... [--json]     what is moved, approximated and left out
  hwpconv -h | --help | -V | --version

<file.hwp> is a file, or - (or nothing, from a pipe) for standard input.
Output of one file: -o <path> (- for standard output); without -o, md and text go to standard
output and the others to <name>.hwpx / .docx / -그림.zip in the current folder. Markdown
written to a file gets its pictures in 그림/ beside it.
Several files: -o <folder> writes each file there (Markdown with pictures in <folder>/<name>/);
otherwise one zip, -o <out.zip> (default hwpconv-<format>.zip), laid out the same way.

Kept: paragraphs with alignment and numbers, bold, italic, underline, strikeout, super/subscript,
size and font; tables with merged cells and what is inside cells; pictures stored in the file;
footnotes and endnotes after their paragraph; headers and footers where they sit; text box text.
Approximated: page layout, spacing, column widths. Left out: equations, OLE objects, charts,
text art, shapes, colours. Password, distribution (배포용) and DRM documents are refused.

exit status: 0 ok, 1 a file could not be read (damaged, not .hwp), 2 usage or I/O error,
3 a document is locked (password, distribution, DRM)";

const COMMANDS: [&str; 6] = ["hwpx", "docx", "md", "text", "images", "report"];

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("no command given (hwpx, docx, md, text, images or report)");
    };
    if !COMMANDS.contains(&cmd) {
        let what = if cmd.starts_with('-') {
            "option"
        } else {
            "command"
        };
        cli::usage_error(format_args!("unknown {what} '{cmd}'"));
    }
    let mut inputs: Vec<String> = Vec::new();
    let mut out: Option<String> = None;
    let mut as_json = false;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" if cmd == "report" => as_json = true,
            "-o" if cmd != "report" => match it.next() {
                Some(o) => out = Some(o.clone()),
                None => cli::usage_error("-o takes a path"),
            },
            "--" => inputs.extend(it.by_ref().cloned()),
            s if s.starts_with('-') && s != "-" => {
                cli::usage_error(format_args!("unknown option '{s}'"))
            }
            s => inputs.push(s.to_string()),
        }
    }
    if inputs.is_empty() {
        inputs.push("-".to_string());
    }
    if inputs.iter().filter(|i| *i == "-").count() > 1 {
        cli::usage_error("standard input (-) can be read once");
    }
    let files: Vec<(String, Vec<u8>)> = inputs
        .iter()
        .map(|path| {
            let bytes = if path == "-" {
                cli::read_stdin(USAGE)
            } else {
                match std::fs::read(path) {
                    Ok(b) => b,
                    Err(e) => cli::fatal(format_args!("{path}: {e}")),
                }
            };
            (path.clone(), bytes)
        })
        .collect();
    let mut failed = false;
    let mut locked = false;
    let mut note = |path: &str, e: &hwpconv::Error| {
        if hwpconv::locked(e) {
            locked = true;
        } else {
            failed = true;
        }
        if !as_json {
            match hwpconv::report::detail(e) {
                Some(d) => eprintln!("hwpconv: {path}: {} ({d})", hwpconv::report::message(e)),
                None => eprintln!("hwpconv: {path}: {}", hwpconv::report::message(e)),
            }
        }
    };
    if cmd == "report" {
        let stdout = std::io::stdout();
        let mut so = stdout.lock();
        for (path, bytes) in &files {
            let name = if path == "-" {
                "문서.hwp"
            } else {
                path.as_str()
            };
            match hwpconv::open(bytes) {
                Err(e) => {
                    note(path, &e);
                    if as_json {
                        let _ = writeln!(
                            so,
                            "{}",
                            cli::json_line(
                                path,
                                false,
                                &[],
                                &format!("{{{}}}", hwpconv::report::error_fields(&e))
                            )
                        );
                    }
                }
                Ok(o) => {
                    let r = hwpconv::report_of(&o, &hwpconv::stem(name));
                    if as_json {
                        let f: Vec<String> = r
                            .findings()
                            .iter()
                            .map(|(rule, sev, msg)| cli::finding_json(rule, sev, msg))
                            .collect();
                        let _ = writeln!(
                            so,
                            "{}",
                            cli::json_line(path, true, &f, &format!("{{{}}}", r.json_fields()))
                        );
                    } else {
                        let _ = writeln!(so, "{path} (HWP {}, {} characters)", r.version, r.chars);
                        for l in &r.lines {
                            let mark = match l.kind {
                                hwpconv::report::Kind::Kept => "kept   ",
                                hwpconv::report::Kind::Approx => "approx ",
                                hwpconv::report::Kind::Dropped => "dropped",
                                hwpconv::report::Kind::Warn => "warn   ",
                            };
                            let _ = writeln!(so, "  {mark} {}", l.text);
                        }
                    }
                }
            }
        }
        return exit(failed, locked);
    }
    let f = match cmd {
        "hwpx" => Format::Hwpx,
        "docx" => Format::Docx,
        "md" => Format::Markdown,
        "text" => Format::Text,
        _ => Format::Pictures,
    };
    let dir = out
        .as_deref()
        .filter(|o| *o != "-" && Path::new(o).is_dir());
    if files.len() > 1 && dir.is_none() {
        // several files: one zip, like the page
        let path = out
            .clone()
            .unwrap_or_else(|| format!("hwpconv-{}.zip", f.name()));
        let named: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|(p, b)| {
                (
                    if p == "-" {
                        "문서.hwp".to_string()
                    } else {
                        p.clone()
                    },
                    b.clone(),
                )
            })
            .collect();
        let (zip, outcome) = hwpconv::bundle(&named, f);
        for ((p, _), r) in files.iter().zip(outcome.iter()) {
            if let Err(e) = r {
                note(p, e);
            }
        }
        if outcome.iter().any(Result::is_ok) {
            write_out(&path, &zip);
            eprintln!(
                "hwpconv: {path} ({} bytes, {} of {} files)",
                zip.len(),
                outcome.iter().filter(|r| r.is_ok()).count(),
                files.len()
            );
        }
        return exit(failed, locked);
    }
    for (path, bytes) in &files {
        let name = if path == "-" {
            "문서.hwp"
        } else {
            path.as_str()
        };
        let o = match hwpconv::open(bytes) {
            Ok(o) => o,
            Err(e) => {
                note(path, &e);
                continue;
            }
        };
        let stem = hwpconv::stem(name);
        let (data, report) = hwpconv::convert(&o, &stem, f);
        // Markdown written to a file gets its pictures in 그림/ beside it (in a folder
        // of its own when several files go to one folder, as in the zip)
        let pics = if f == Format::Markdown {
            hwpconv::picture_files(&o)
        } else {
            Vec::new()
        };
        let target = match (dir, out.as_deref()) {
            (Some(d), _) if !pics.is_empty() => Path::new(d)
                .join(&stem)
                .join(f.file_name(&stem))
                .to_string_lossy()
                .into_owned(),
            (Some(d), _) => Path::new(d)
                .join(f.file_name(&stem))
                .to_string_lossy()
                .into_owned(),
            (None, Some(o)) => o.to_string(),
            (None, None) if matches!(f, Format::Markdown | Format::Text) => "-".to_string(),
            (None, None) => f.file_name(&stem),
        };
        if target != "-" && !pics.is_empty() {
            let base = Path::new(&target)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            for (n, d) in &pics {
                let p = base.join(n);
                if let Some(parent) = p.parent() {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        cli::fatal(format_args!("{}: {e}", parent.display()));
                    }
                }
                write_out(&p.to_string_lossy(), d);
            }
        }
        write_out(&target, &data);
        if target != "-" {
            let extra = if pics.is_empty() {
                String::new()
            } else {
                format!(", {} pictures in 그림/", pics.len())
            };
            eprintln!(
                "hwpconv: {target} ({} bytes{extra}): {}",
                data.len(),
                report.summary()
            );
        }
    }
    exit(failed, locked)
}

fn write_out(path: &str, data: &[u8]) {
    if path == "-" {
        let _ = std::io::stdout().lock().write_all(data);
    } else if let Err(e) = std::fs::write(path, data) {
        cli::fatal(format_args!("{path}: {e}"));
    }
}

fn exit(failed: bool, locked: bool) -> ExitCode {
    ExitCode::from(if failed {
        1
    } else if locked {
        3
    } else {
        0
    })
}
