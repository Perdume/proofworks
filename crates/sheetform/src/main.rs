//! `sheetform` command line.
use sheetform::{Error, OpenOptions, Plan, json, sheetmap};
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "sheetform: turn one table into another system's upload form with a saved recipe

usage:
  sheetform inspect <file> [--sheet <name>] [--header-row <n>]   sheets, header row, columns, first rows
  sheetform form <form file>                                   the form's sheet name and columns
  sheetform suggest <source> (<form file> | --headers <a,b,c>) [-o <recipe.json>]
                                                               a first recipe for the pair
  sheetform explain <recipe.json>                              the recipe in plain Korean
  sheetform convert <source> <recipe.json> [-o <out>] [--json] convert; .xlsx or .csv as the recipe says
                                                               (default output: <source>-변환.<ext>)
  sheetform -h | --help                                        this text
  sheetform -V | --version                                     version

options:
  --json         one JSON line (inspect, form, convert): input, ok, findings (convert: each
                 value to check, required empty cells high), then the report

exit status: 0 done (convert: findings are listed on stderr), 1 the file or recipe was rejected,
2 usage or I/O error";

struct Fail(u8, String);
impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail(1, e.to_string())
    }
}

fn read(p: &str) -> Result<Vec<u8>, Fail> {
    std::fs::read(p).map_err(|e| Fail(2, format!("{p}: {e}")))
}

/// A file the tool rejects (exit 1): with --json its line, `ok` false and the reason.
fn rejected<T>(r: Result<T, Error>, input: &str, as_json: bool) -> Result<T, Fail> {
    r.map_err(|e| {
        if as_json {
            let why = e.to_string();
            let f = cli::finding_json("sheetform/rejected", "high", &why);
            println!("{}", cli::json_line(input, false, &[f], &format!("{{\"error\":{}}}", cli::json_str(&why))));
        }
        Fail::from(e)
    })
}

fn take(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, Fail> {
    match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) if i + 1 < args.len() => {
            let v = args.remove(i + 1);
            args.remove(i);
            Ok(Some(v))
        }
        Some(_) => Err(Fail(2, format!("{flag} needs a value"))),
    }
}

fn flag(args: &mut Vec<String>, f: &str) -> bool {
    match args.iter().position(|a| a == f) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn run(mut args: Vec<String>) -> Result<(), Fail> {
    let as_json = flag(&mut args, "--json");
    let sheet = take(&mut args, "--sheet")?;
    let header_row = match take(&mut args, "--header-row")? {
        Some(v) => Some(v.parse::<usize>().map_err(|_| Fail(2, String::from("--header-row needs a number")))?),
        None => None,
    };
    let out = take(&mut args, "-o")?;
    let headers = take(&mut args, "--headers")?;
    let opts = OpenOptions { sheet, header_row };
    let cmd = args.first().cloned().unwrap_or_default();
    match (cmd.as_str(), args.len()) {
        ("inspect", 2) => {
            let l = rejected(sheetform::open(&read(&args[1])?, &opts), &args[1], as_json)?;
            if as_json {
                let notes: Vec<String> = l.notes.iter().map(|n| cli::finding_json("sheetform/note", "low", n)).collect();
                println!("{}", cli::json_line(&args[1], true, &notes, &sheetform::loaded_meta(&l).to_string()));
                return Ok(());
            }
            println!("kind: {}{}", l.kind.id(), l.encoding.map(|e| format!(" ({e})")).unwrap_or_default());
            for (i, s) in l.sheets.iter().enumerate() {
                println!(
                    "sheet {}: {}{}{}",
                    i + 1,
                    s.name,
                    if s.hidden { " (hidden)" } else { "" },
                    if i == l.sheet { "  <- read" } else { "" }
                );
            }
            println!("header row: {}", l.header_row + 1);
            println!("columns: {}", l.headers.join(" | "));
            let t = l.table();
            println!("data rows: {}", t.rows.len());
            for r in t.rows.iter().take(sheetform::PREVIEW_ROWS) {
                println!("  {}", r.join(" | "));
            }
            for n in &l.notes {
                println!("note: {n}");
            }
            Ok(())
        }
        ("form", 2) => {
            let t = rejected(sheetform::template(&read(&args[1])?, &opts), &args[1], as_json)?;
            if as_json {
                println!("{}", cli::json_line(&args[1], true, &[], &sheetform::template_meta(&t).to_string()));
            } else {
                println!("sheet: {}\ncolumns: {}", t.sheet, t.headers.join(" | "));
            }
            Ok(())
        }
        ("suggest", n) if (n == 3 && headers.is_none()) || (n == 2 && headers.is_some()) => {
            let l = sheetform::open(&read(&args[1])?, &opts)?;
            let (target, sheet) = match &headers {
                Some(h) => (
                    h.split([',', '\t']).map(|s| String::from(s.trim())).filter(|s| !s.is_empty()).collect(),
                    String::from("Sheet1"),
                ),
                None => {
                    let t = sheetform::template(&read(&args[2])?, &OpenOptions::default())?;
                    (t.headers, t.sheet)
                }
            };
            let mut plan = Plan::new(sheetform::suggest(&l.headers, &target));
            plan.sheet = sheet;
            let text = plan.to_json();
            match out {
                Some(o) => std::fs::write(&o, format!("{text}\n")).map_err(|e| Fail(2, format!("{o}: {e}")))?,
                None => println!("{text}"),
            }
            eprintln!("{}", sheetmap::explain(&plan.map));
            Ok(())
        }
        ("explain", 2) => {
            let p = Plan::from_json(&String::from_utf8_lossy(&read(&args[1])?))?;
            println!("{}", sheetmap::explain(&p.map));
            Ok(())
        }
        ("convert", 3) => {
            let src = read(&args[1])?;
            let plan = rejected(Plan::from_json(&String::from_utf8_lossy(&read(&args[2])?)), &args[2], as_json)?;
            let (l, c, w) = rejected(sheetform::run_file(&src, &plan), &args[1], as_json)?;
            let path = out.unwrap_or_else(|| {
                let p = std::path::Path::new(&args[1]);
                let stem =
                    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| String::from("out"));
                p.with_file_name(format!("{stem}-변환.{}", w.ext)).to_string_lossy().into_owned()
            });
            std::fs::write(&path, &w.bytes).map_err(|e| Fail(2, format!("{path}: {e}")))?;
            if as_json {
                let found: Vec<String> = c
                    .warnings
                    .iter()
                    .chain(w.warnings.iter())
                    .map(|x| {
                        let sev = match x.kind {
                            "required" => "high",
                            "cp949" => "low",
                            _ => "medium",
                        };
                        let col = c.table.header.get(x.col).map(String::as_str).unwrap_or("?");
                        let extra = format!("\"row\":{},\"column\":{}", x.row + 1, cli::json_str(col));
                        cli::finding_with(&format!("sheetform/{}", x.kind), sev, &x.message(&c.table.header), &extra)
                    })
                    .collect();
                let meta = sheetform::converted_meta(&l, &plan, &c, Some(&w)).to_string();
                println!("{}", cli::json_line(&args[1], true, &found, &meta));
            } else {
                let mut all: Vec<&sheetform::Warn> = c.warnings.iter().chain(w.warnings.iter()).collect();
                all.sort_by_key(|x| (x.row, x.col));
                for x in &all {
                    eprintln!("{}", x.message(&c.table.header));
                }
                eprintln!(
                    "{path}: {} rows, {} columns, {} findings",
                    c.table.rows.len(),
                    c.table.header.len(),
                    all.len()
                );
            }
            Ok(())
        }
        _ => Err(Fail(2, String::from(USAGE))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("sheetform {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let _ = json::MAX_DEPTH;
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            eprintln!("{}", if code == 2 && msg == USAGE { msg } else { format!("sheetform: {msg}") });
            ExitCode::from(code)
        }
    }
}
