//! `ooxml`: write a TSV table as the parts of an .xlsx, or dump the cells of unzipped parts.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ooxml::reader::{self, Cell};
use ooxml::{SheetOptions, Value, WorkbookWriter, number_shape};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
ooxml: SpreadsheetML that keeps every cell exactly

usage:
  ooxml write [--header-rows N] [--text-cols 0,3,...] [--autofilter] [--sheet NAME] TSV OUTDIR
      Write the tab-separated table TSV (one row per line, no quoting) as the parts of
      an .xlsx under OUTDIR ([Content_Types].xml, xl/..., zip them to get the file).
      Cells that are canonical decimals of at most 15 digits become numbers, unless
      their column is in --text-cols; everything else is text. Prints what had to
      change to fit Excel's limits.
  ooxml dump DIR
      Print every sheet of the unzipped package in DIR as tab-separated lines
      (cells: text as is with \\t \\n \\r \\\\ escaped, numbers prefixed with #).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok, 1 the writer had to change something, 2 usage or I/O error";

fn cmd_write(args: &[String]) -> Result<u8, String> {
    let mut opts = SheetOptions::default();
    let mut sheet = String::from("Sheet1");
    let mut pos = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--header-rows" => {
                opts.header_rows =
                    it.next().and_then(|v| v.parse().ok()).ok_or("write: --header-rows needs a number")?
            }
            "--text-cols" => {
                let v = it.next().ok_or("write: --text-cols needs a list")?;
                opts.text_columns = v
                    .split(',')
                    .map(|c| c.trim().parse().map_err(|_| format!("write: bad column {c}")))
                    .collect::<Result<_, _>>()?;
            }
            "--autofilter" => opts.autofilter = true,
            "--sheet" => sheet = it.next().ok_or("write: --sheet needs a name")?.clone(),
            s if s.starts_with("--") => return Err(format!("write: unknown option {s}")),
            s => pos.push(s.to_string()),
        }
    }
    let [tsv, out] = pos.as_slice() else { return Err("write: give TSV and OUTDIR".into()) };
    let text = std::fs::read_to_string(tsv).map_err(|e| format!("{tsv}: {e}"))?;
    let mut wb = WorkbookWriter::new();
    let text_cols = opts.text_columns.clone();
    wb.start_sheet(&sheet, opts);
    for line in text.lines() {
        let cells: Vec<Value> = line
            .split('\t')
            .enumerate()
            .map(|(i, c)| {
                if c.is_empty() {
                    Value::Empty
                } else if !text_cols.contains(&i) && number_shape(c).is_some() {
                    Value::Number(c)
                } else {
                    Value::Text(c)
                }
            })
            .collect();
        wb.push_row(&cells);
    }
    let pkg = wb.finish();
    for p in &pkg.parts {
        let path = Path::new(out).join(&p.name);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(&path, &p.data).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let r = &pkg.report;
    for (pos, units) in &r.truncated_cells {
        eprintln!(
            "cut: sheet {} row {} column {}: {units} characters, Excel keeps 32,767",
            pos.sheet + 1,
            pos.row + 1,
            pos.col + 1
        );
    }
    for (row, n) in &r.dropped_cells {
        eprintln!("dropped: row {}: {n} cells beyond column 16,384", row + 1);
    }
    for parts in &r.split_sheets {
        eprintln!("split: more than 1,048,576 rows, written as sheets {}", parts.join(", "));
    }
    for (from, to) in &r.renamed_sheets {
        eprintln!("renamed: sheet {from:?} is written as {to:?}");
    }
    Ok(if r.is_clean() { 0 } else { 1 })
}

fn collect(dir: &Path, base: &Path, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path: PathBuf = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect(&path, base, out)?;
        } else {
            let name = path.strip_prefix(base).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
            out.push((name, std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?));
        }
    }
    Ok(())
}

fn show(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn cmd_dump(args: &[String]) -> Result<u8, String> {
    let [dir] = args else { return Err("dump: give DIR".into()) };
    let mut files = Vec::new();
    collect(Path::new(dir), Path::new(dir), &mut files)?;
    let parts: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let sheets = reader::read(&parts).map_err(|e| format!("dump: {e:?}"))?;
    for s in sheets {
        println!("== {}", s.name);
        for row in s.rows {
            let cells: Vec<String> = row
                .iter()
                .map(|c| match c {
                    Cell::Empty => String::new(),
                    Cell::Text(t) => show(t),
                    Cell::Number(n) => format!("#{n}"),
                    Cell::Bool(b) => format!("#{}", if *b { "TRUE" } else { "FALSE" }),
                    Cell::Error(e) => format!("#{e}"),
                })
                .collect();
            println!("{}", cells.join("\t"));
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("write") => cmd_write(&args[1..]),
        Some("dump") => cmd_dump(&args[1..]),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(0)
        }
        _ => Err(USAGE.to_string()),
    };
    match r {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
