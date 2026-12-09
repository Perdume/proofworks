//! `xlsxread`: print an Excel workbook's cells as Excel shows them.
//!
//! ```text
//! xlsxread FILE.xlsx                 first sheet as tab-separated text (what Excel shows)
//! xlsxread FILE.xlsx --sheet 2       another sheet, by position (from 1) or by name
//! xlsxread FILE.xlsx --sheets        list the sheets: position, name, visible/hidden
//! xlsxread FILE.xlsx --json          every sheet, every cell: type, value, text, formula
//! xlsxread DIR --json                the same from a folder of unzipped parts
//! ```
//! In tab-separated output a tab, line break or backslash inside a cell is written `\t`,
//! `\n`, `\r`, `\\`. Exit status 0 when the workbook was read, 1 when it is not a workbook
//! xlsxread can read (not a ZIP, damaged XML, a missing part, a size limit), 2 for a usage
//! or I/O error (CLI.md).

#[path = "../cli_std.rs"]
mod cli;
mod unzip;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use xlsxread::{Cell, SheetState, Table, Value, Workbook};

const USAGE: &str = "usage: xlsxread [FILE.xlsx|DIR|-] [--sheet N|NAME] [--sheets] [--json]
  prints the first sheet as tab-separated text, each cell as Excel shows it
  (a tab, line break or backslash in a cell as \\t, \\n, \\r, \\\\)
  FILE.xlsx       the workbook (.xlsx, .xlsm); DIR a folder of its unzipped parts;
                  - or nothing: the workbook's bytes from standard input
  --sheet N|NAME  the sheet at position N (from 1) or with this name
  --sheets        list the sheets (position, name, visible/hidden/veryHidden)
  --json          every sheet as JSON: each cell's type, value, shown text and formula
  -h, --help      this help;  -V, --version  the version
exit status: 0 read, 1 not a workbook xlsxread can read (not a ZIP, damaged XML,
  missing part, size limit), 2 usage or I/O error
";

/// What went wrong: the workbook (exit 1) or the command or the file system (exit 2).
enum Fail {
    Input(String),
    Usage(String),
    Io(String),
}

fn load(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, Fail> {
    if path.is_dir() {
        let mut out = BTreeMap::new();
        let mut stack = vec![path.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).map_err(|e| Fail::Io(format!("{}: {e}", d.display())))? {
                let e = e.map_err(|e| Fail::Io(e.to_string()))?;
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p.strip_prefix(path).map_err(|e| Fail::Io(e.to_string()))?;
                    let name = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                    out.insert(name, std::fs::read(&p).map_err(|e| Fail::Io(format!("{}: {e}", p.display())))?);
                }
            }
        }
        return Ok(out);
    }
    let bytes = if path.as_os_str() == "-" {
        cli::read_stdin(USAGE)
    } else {
        std::fs::read(path).map_err(|e| Fail::Io(format!("{}: {e}", path.display())))?
    };
    let shown = if path.as_os_str() == "-" { String::from("standard input") } else { path.display().to_string() };
    unzip::unzip(&bytes).map_err(|e| Fail::Input(format!("{shown}: {e}")))
}

fn json_str(s: &str, out: &mut String) {
    out.push_str(&cli::json_str(s));
}

fn json_num(n: f64) -> String {
    let s = format!("{n:?}");
    if s.contains('.') || s.contains('e') || s.contains('E') { s } else { format!("{s}.0") }
}

fn cell_json(r: usize, c: usize, cell: &Cell, out: &mut String) {
    out.push_str(&format!("{{\"r\":{r},\"c\":{c},"));
    match &cell.value {
        Value::Empty => out.push_str("\"t\":\"z\""),
        Value::Str(s) => {
            out.push_str("\"t\":\"s\",\"v\":");
            json_str(s, out);
        }
        Value::Num(n, raw) => {
            out.push_str(&format!("\"t\":\"n\",\"v\":{},\"raw\":", json_num(*n)));
            json_str(raw, out);
        }
        Value::Bool(b) => out.push_str(&format!("\"t\":\"b\",\"v\":{b}")),
        Value::Err(e) => {
            out.push_str("\"t\":\"e\",\"v\":");
            json_str(e, out);
        }
        Value::Date { serial, iso } => {
            out.push_str(&format!("\"t\":\"d\",\"v\":{},\"iso\":", json_num(*serial)));
            json_str(iso, out);
        }
    }
    out.push_str(",\"d\":");
    json_str(&cell.display, out);
    if let Some(f) = &cell.formula {
        out.push_str(",\"f\":");
        json_str(f, out);
    }
    out.push('}');
}

fn table_json(t: &Table, out: &mut String) {
    out.push_str(&format!("{{\"max_col\":{},\"merged\":[", t.max_col));
    for (i, m) in t.merged.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("[{},{},{},{}]", m.first_row, m.first_col, m.last_row, m.last_col));
    }
    out.push_str("],\"cells\":[");
    let mut first = true;
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.value == Value::Empty && cell.formula.is_none() {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out.push('\n');
            cell_json(r, c, cell, out);
        }
    }
    out.push_str("]}");
}

fn state(s: SheetState) -> &'static str {
    match s {
        SheetState::Visible => "visible",
        SheetState::Hidden => "hidden",
        SheetState::VeryHidden => "veryHidden",
    }
}

fn tsv_cell(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
}

fn run(args: &[String]) -> Result<String, Fail> {
    let mut file = None;
    let mut sheet: Option<String> = None;
    let mut list = false;
    let mut json = false;
    let mut it = args.iter();
    let operand = |a: &str, file: &mut Option<String>| match file {
        Some(_) => Err(Fail::Usage(String::from("one workbook at a time"))),
        None => {
            *file = Some(a.to_string());
            Ok(())
        }
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                for a in it.by_ref() {
                    operand(a, &mut file)?;
                }
            }
            "--sheet" => {
                let v = it.next().ok_or_else(|| Fail::Usage(String::from("--sheet needs a position or a name")))?;
                sheet = Some(v.clone());
            }
            "--sheets" => list = true,
            "--json" => json = true,
            s if s.len() > 1 && s.starts_with('-') => return Err(Fail::Usage(format!("unknown option '{s}'"))),
            s => operand(s, &mut file)?,
        }
    }
    let file = file.unwrap_or_else(|| String::from("-"));
    let parts = load(Path::new(&file))?;
    let get = |name: &str| parts.get(name).map(Vec::as_slice);
    let wb = Workbook::open(&get).map_err(|e| Fail::Input(format!("{file}: {e}")))?;
    let mut out = String::new();
    if list {
        for s in wb.sheets() {
            out.push_str(&format!("{}\t{}\t{}\n", s.index + 1, s.name, state(s.state)));
        }
        return Ok(out);
    }
    if json {
        out.push_str(&format!("{{\"date1904\":{},\"sheets\":[", wb.date1904));
        for (i, s) in wb.sheets().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("\n{\"name\":");
            json_str(&s.name, &mut out);
            out.push_str(&format!(",\"state\":\"{}\",\"table\":", state(s.state)));
            match wb.read(i) {
                Ok(t) => table_json(&t, &mut out),
                Err(e) => {
                    out.push_str("{\"error\":");
                    json_str(&e.to_string(), &mut out);
                    out.push('}');
                }
            }
            out.push('}');
        }
        out.push_str("]}\n");
        return Ok(out);
    }
    let idx = match &sheet {
        None => 0,
        Some(s) => match s.parse::<usize>() {
            Ok(n) if n >= 1 && n <= wb.sheets().len() => n - 1,
            _ => wb
                .sheets()
                .iter()
                .position(|x| &x.name == s)
                .ok_or_else(|| Fail::Usage(format!("{file} has no sheet '{s}' (see --sheets)")))?,
        },
    };
    let t = wb.read(idx).map_err(|e| Fail::Input(format!("{file}: {e}")))?;
    for row in &t.rows {
        for (c, cell) in row.iter().enumerate() {
            if c > 0 {
                out.push('\t');
            }
            tsv_cell(&cell.display, &mut out);
        }
        out.push('\n');
    }
    Ok(out)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(s) => {
            let mut o = std::io::stdout().lock();
            if let Err(e) = o.write_all(s.as_bytes()).and_then(|()| o.flush()) {
                if e.kind() != std::io::ErrorKind::BrokenPipe {
                    cli::fatal(format_args!("cannot write: {e}"));
                }
            }
            ExitCode::SUCCESS
        }
        Err(Fail::Usage(m)) => cli::usage_error(m),
        Err(Fail::Io(m)) => cli::fatal(m),
        Err(Fail::Input(m)) => {
            eprintln!("{}: {m}", cli::NAME);
            ExitCode::from(cli::EXIT_FAIL as u8)
        }
    }
}
