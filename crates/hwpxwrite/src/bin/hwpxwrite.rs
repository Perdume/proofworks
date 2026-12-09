//! `hwpxwrite`: write Hangul (.hwpx) documents from a JSON document model.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hwpxwrite::{ListNumbers, Options, check, json, readback, zip};

// Copied byte for byte from scripts/cli_std.rs; keep rustfmt off it.
#[rustfmt::skip]
#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
hwpxwrite: Hangul word processor documents (.hwpx) from a document model

usage:
  hwpxwrite build [OPTIONS] MODEL.json OUT.hwpx
      Write MODEL.json (see `json` in the crate docs) as a .hwpx file.
  hwpxwrite batch [OPTIONS] DIR
      Every DIR/*.json to DIR/*.hwpx.
  hwpxwrite parts [OPTIONS] MODEL.json OUTDIR
      The package parts as files, for packing with another ZIP writer
      (mimetype first and stored; list order in OUTDIR/ORDER).
  hwpxwrite demo [OPTIONS] OUT.hwpx
      A sample document with every feature, to open in Hangul.
  hwpxwrite outline FILE.hwpx
      Package rule check and the body outline of a file this tool wrote.

options:
  --preset basic|report|gongmun   look (default basic; report numbers headings
                                  1. 가. 1); gongmun: official margins, 휴먼명조)
  --arabic                        list numbers 1. at every depth (default 1. 가. 1))
  --no-link-urls                  do not add (address) after link text
  --title TEXT                    document title (metadata)
  -h, --help                      this help
  -V, --version                   print the version
  --                              later arguments are paths, not options

exit status: 0 ok, 1 the model is not valid JSON or a package fails the
rule check, 2 usage or I/O error
";

/// Why a command failed: a usage mistake, input that is not valid (exit 1),
/// or a file that cannot be read or written (exit 2).
enum Fail {
    Usage(String),
    Invalid(String),
    Io(String),
}

fn usage(msg: impl Into<String>) -> Fail {
    Fail::Usage(msg.into())
}

struct Args {
    opts: Options,
    title: Option<String>,
    rest: Vec<String>,
}

fn args(raw: &[String]) -> Result<Args, Fail> {
    let mut a = Args { opts: Options::basic(), title: None, rest: Vec::new() };
    let mut arabic = false;
    let mut no_urls = false;
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--" => {
                a.rest.extend(raw[i + 1..].iter().cloned());
                break;
            }
            "--preset" => {
                i += 1;
                let name = raw.get(i).ok_or_else(|| usage("option '--preset' needs a name"))?;
                a.opts = Options::preset(name)
                    .ok_or_else(|| usage(format!("unknown preset '{name}' (basic, report, gongmun)")))?;
            }
            "--arabic" => arabic = true,
            "--no-link-urls" => no_urls = true,
            "--title" => {
                i += 1;
                a.title = Some(raw.get(i).ok_or_else(|| usage("option '--title' needs text"))?.clone());
            }
            s if s.len() > 2 && s.starts_with("--") => return Err(usage(format!("unknown option '{s}'"))),
            s => a.rest.push(s.to_string()),
        }
        i += 1;
    }
    if arabic {
        a.opts.list_numbers = ListNumbers::Arabic;
    }
    if no_urls {
        a.opts.link_urls = false;
    }
    Ok(a)
}

fn load(path: &Path, title: &Option<String>) -> Result<hwpxwrite::Doc, Fail> {
    let bytes = std::fs::read(path).map_err(|e| Fail::Io(format!("{}: {e}", path.display())))?;
    let mut doc = json::doc_from_json(&bytes).map_err(|e| Fail::Invalid(format!("{}: {e}", path.display())))?;
    if let Some(t) = title {
        doc.title = t.clone();
    }
    Ok(doc)
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    std::fs::write(path, bytes).map_err(|e| Fail::Io(format!("{}: {e}", path.display())))
}

fn run(raw: &[String]) -> Result<u8, Fail> {
    let cmd = raw.first().ok_or_else(|| usage("missing command (build, batch, parts, demo, outline)"))?;
    let a = args(&raw[1..])?;
    match (cmd.as_str(), a.rest.as_slice()) {
        ("build", [model, out]) => {
            let doc = load(Path::new(model), &a.title)?;
            save(Path::new(out), &hwpxwrite::write_hwpx(&doc, &a.opts))?;
            Ok(0)
        }
        ("batch", [dir]) => {
            let mut n = 0;
            let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                .map_err(|e| Fail::Io(format!("{dir}: {e}")))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            entries.sort();
            for p in entries {
                let doc = load(&p, &a.title)?;
                save(&p.with_extension("hwpx"), &hwpxwrite::write_hwpx(&doc, &a.opts))?;
                n += 1;
            }
            eprintln!("hwpxwrite: {n} documents written");
            Ok(0)
        }
        ("parts", [model, outdir]) => {
            let doc = load(Path::new(model), &a.title)?;
            let parts = hwpxwrite::write(&doc, &a.opts);
            let mut order = String::new();
            for p in &parts {
                let target = Path::new(outdir).join(&p.name);
                if let Some(d) = target.parent() {
                    std::fs::create_dir_all(d).map_err(|e| Fail::Io(format!("{}: {e}", d.display())))?;
                }
                save(&target, &p.data)?;
                order.push_str(&p.name);
                order.push_str(if p.compress { "\tdeflate\n" } else { "\tstored\n" });
            }
            save(&Path::new(outdir).join("ORDER"), order.as_bytes())?;
            Ok(0)
        }
        ("demo", [out]) => {
            let mut doc = hwpxwrite::demo::demo();
            if let Some(t) = &a.title {
                doc.title = t.clone();
            }
            save(Path::new(out), &hwpxwrite::write_hwpx(&doc, &a.opts))?;
            Ok(0)
        }
        ("outline", [file]) => {
            let bytes = std::fs::read(file).map_err(|e| Fail::Io(format!("{file}: {e}")))?;
            let parts = zip::read_stored(&bytes).ok_or_else(|| {
                Fail::Invalid(format!("{file}: not a stored ZIP (only files this tool wrote are read)"))
            })?;
            let bad = check::check(&parts);
            for b in &bad {
                println!("rule: {b}");
            }
            for line in readback::read(&parts).map_err(|e| Fail::Invalid(format!("{file}: {e}")))? {
                let text: String = line.runs.iter().map(|r| r.text.as_str()).collect();
                println!("{}{:?}\t{}", if line.page_break { "[쪽] " } else { "" }, line.kind, text.replace('\n', "⏎"));
            }
            Ok(u8::from(!bad.is_empty()))
        }
        ("build" | "parts", _) => Err(usage(format!("'{cmd}' takes MODEL.json and an output path"))),
        ("batch", _) => Err(usage("'batch' takes one directory")),
        ("demo", _) => Err(usage("'demo' takes one output path")),
        ("outline", _) => Err(usage("'outline' takes one .hwpx file")),
        _ => Err(usage(format!("unknown command '{cmd}'"))),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match run(&raw) {
        Ok(code) => ExitCode::from(code),
        Err(Fail::Usage(m)) => cli::usage_error(m),
        Err(Fail::Invalid(m)) => {
            eprintln!("{}: {m}", cli::NAME);
            ExitCode::from(1)
        }
        Err(Fail::Io(m)) => cli::fatal(m),
    }
}
