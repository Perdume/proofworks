//! `docxwrite`: write Word (.docx) documents from a JSON document model.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use docxwrite::{ListNumbers, Options, check, json, readback, zip};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
docxwrite: Word documents (.docx) from a document model

usage:
  docxwrite build [OPTIONS] MODEL.json OUT.docx
      Write MODEL.json (see `json` in the crate docs) as a .docx file.
  docxwrite batch [OPTIONS] DIR
      Every DIR/*.json to DIR/*.docx.
  docxwrite parts [OPTIONS] MODEL.json OUTDIR
      The package parts as files, for packing with another ZIP writer
      (list order in OUTDIR/ORDER).
  docxwrite demo [OPTIONS] OUT.docx
      A sample document with every feature, to open in Word.
  docxwrite outline FILE.docx
      Package rule check and the body outline of a file this tool wrote.

options:
  --preset basic|report|gongmun   look (default basic: 맑은 고딕 10 pt; report numbers
                                  headings 1. 가. 1); gongmun: official margins, 바탕 15 pt)
  --arabic                        list numbers 1. at every depth (default 1. 가. 1))
  --no-link-urls                  do not add (address) after link text
  --title TEXT                    document title (metadata)
  -h, --help                      print this help
  -V, --version                   print the version

exit status: 0 ok, 1 rule check failed, 2 usage or I/O error";

struct Args {
    opts: Options,
    title: Option<String>,
    rest: Vec<String>,
}

fn args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args { opts: Options::basic(), title: None, rest: Vec::new() };
    let mut arabic = false;
    let mut no_urls = false;
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--preset" => {
                i += 1;
                let name = raw.get(i).ok_or("--preset needs a name")?;
                a.opts = Options::preset(name).ok_or_else(|| format!("unknown preset {name}"))?;
            }
            "--arabic" => arabic = true,
            "--no-link-urls" => no_urls = true,
            "--title" => {
                i += 1;
                a.title = Some(raw.get(i).ok_or("--title needs text")?.clone());
            }
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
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

fn load(path: &Path, title: &Option<String>) -> Result<docxwrite::Doc, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut doc = json::doc_from_json(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(t) = title {
        doc.title = t.clone();
    }
    Ok(doc)
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn run(raw: &[String]) -> Result<u8, String> {
    let cmd = raw.first().ok_or(USAGE)?;
    let a = args(&raw[1..])?;
    match (cmd.as_str(), a.rest.as_slice()) {
        ("build", [model, out]) => {
            let doc = load(Path::new(model), &a.title)?;
            save(Path::new(out), &docxwrite::write_docx(&doc, &a.opts))?;
            Ok(0)
        }
        ("batch", [dir]) => {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                .map_err(|e| format!("{dir}: {e}"))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            entries.sort();
            for p in &entries {
                let doc = load(p, &a.title)?;
                save(&p.with_extension("docx"), &docxwrite::write_docx(&doc, &a.opts))?;
            }
            eprintln!("docxwrite: {} documents written", entries.len());
            Ok(0)
        }
        ("parts", [model, outdir]) => {
            let doc = load(Path::new(model), &a.title)?;
            let mut order = String::new();
            for p in docxwrite::write(&doc, &a.opts) {
                let target = Path::new(outdir).join(&p.name);
                if let Some(d) = target.parent() {
                    std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
                }
                save(&target, &p.data)?;
                order.push_str(&p.name);
                order.push('\n');
            }
            save(&Path::new(outdir).join("ORDER"), order.as_bytes())?;
            Ok(0)
        }
        ("demo", [out]) => {
            let mut doc = docxwrite::demo::demo();
            if let Some(t) = &a.title {
                doc.title = t.clone();
            }
            save(Path::new(out), &docxwrite::write_docx(&doc, &a.opts))?;
            Ok(0)
        }
        ("outline", [file]) => {
            let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let parts = zip::read_stored(&bytes).ok_or("not a stored ZIP (only files this tool wrote are read)")?;
            let bad = check::check(&parts);
            for b in &bad {
                println!("rule: {b}");
            }
            for line in readback::read(&parts)? {
                let text: String = line.runs.iter().map(|r| r.text.as_str()).collect();
                println!(
                    "{}{:?} @{}\t{}",
                    if line.page_break { "[쪽] " } else { "" },
                    line.kind,
                    line.left,
                    text.replace('\n', "⏎")
                );
            }
            Ok(u8::from(!bad.is_empty()))
        }
        _ => Err(USAGE.to_string()),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match run(&raw) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
