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
//! `\n`, `\r`, `\\`.

mod unzip;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use xlsxread::{Cell, SheetState, Table, Value, Workbook};

const USAGE: &str = "usage: xlsxread FILE.xlsx|DIR [--sheet N|NAME] [--sheets] [--json]
  prints the first sheet as tab-separated text, each cell as Excel shows it
  --sheet N|NAME  the sheet at position N (from 1) or with this name
  --sheets        list the sheets (position, name, visible/hidden/veryHidden)
  --json          every sheet as JSON: each cell's type, value, shown text and formula";

fn load(path: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    if path.is_dir() {
        let mut out = BTreeMap::new();
        let mut stack = vec![path.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
                let e = e.map_err(|e| e.to_string())?;
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    let rel = p.strip_prefix(path).map_err(|e| e.to_string())?;
                    let name = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                    out.insert(name, std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
                }
            }
        }
        return Ok(out);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    unzip::unzip(&bytes)
}

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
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

fn run(args: &[String]) -> Result<String, String> {
    let mut file = None;
    let mut sheet: Option<String> = None;
    let mut list = false;
    let mut json = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--sheet" => sheet = Some(it.next().ok_or("--sheet needs a position or a name")?.clone()),
            "--sheets" => list = true,
            "--json" => json = true,
            "-h" | "--help" => return Ok(format!("{USAGE}\n")),
            s if s.starts_with('-') => return Err(format!("unknown option {s}\n{USAGE}")),
            s => file = Some(s.to_string()),
        }
    }
    let file = file.ok_or(USAGE)?;
    let parts = load(Path::new(&file))?;
    let get = |name: &str| parts.get(name).map(Vec::as_slice);
    let wb = Workbook::open(&get).map_err(|e| format!("{file}: {e}"))?;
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
            _ => wb.sheets().iter().position(|x| &x.name == s).ok_or_else(|| format!("no sheet {s}"))?,
        },
    };
    let t = wb.read(idx).map_err(|e| format!("{file}: {e}"))?;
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(s) => {
            let mut o = std::io::stdout().lock();
            let _ = o.write_all(s.as_bytes());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("xlsxread: {e}");
            ExitCode::from(2)
        }
    }
}
