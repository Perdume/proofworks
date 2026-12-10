//! `xlslegacy`: print an old `.xls` file's cells as Excel shows them.
//!
//! ```text
//! xlslegacy FILE.xls                 first sheet as tab-separated text (what Excel shows)
//! xlslegacy FILE.xls --sheet 2       another sheet, by position (from 1) or by name
//! xlslegacy FILE.xls --sheets        list the sheets: position, name, visible/hidden
//! xlslegacy FILE.xls --json          every sheet, every cell: type, value, text, formula
//! xlslegacy FILE.xls --kind          what the file is: cfb, biff, html, xml2003, zip, text, unknown
//! ```
//! In tab-separated output a tab, line break or backslash inside a cell is written `\t`,
//! `\n`, `\r`, `\\`. Exit status 0 when the file was read, 1 when it is not a workbook
//! xlslegacy can read (another kind of file, damaged, password-protected, a size limit),
//! 2 for a usage or I/O error (CLI.md).

#[path = "../cli_std.rs"]
mod cli;

use std::io::Write;
use std::process::ExitCode;
use xlslegacy::{Cell, SheetState, Table, Value};

const USAGE: &str = "usage: xlslegacy [FILE.xls|-] [--sheet N|NAME] [--sheets] [--json] [--kind]
  prints the first sheet as tab-separated text, each cell as Excel shows it
  (a tab, line break or backslash in a cell as \\t, \\n, \\r, \\\\)
  reads the three kinds of old .xls: Excel 97-2003 or 5.0/95 binary workbooks,
  HTML tables saved as .xls (euc-kr or utf-8), and Excel 2003 XML
  FILE.xls        the file; - or nothing: the file's bytes from standard input
  --sheet N|NAME  the sheet at position N (from 1) or with this name
  --sheets        list the sheets (position, name, visible/hidden/veryHidden)
  --json          every sheet as JSON: each cell's type, value, shown text and formula
  --kind          print what the file is (cfb, biff, html, xml2003, zip, text, unknown)
  -h, --help      this help;  -V, --version  the version
exit status: 0 read, 1 not a workbook xlslegacy can read (another kind of file,
  damaged, password-protected, size limit), 2 usage or I/O error
";

/// What went wrong: the workbook (exit 1) or the command or the file system (exit 2).
enum Fail {
    Input(String),
    Usage(String),
    Io(String),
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
    let mut kind = false;
    let mut it = args.iter();
    let operand = |a: &str, file: &mut Option<String>| match file {
        Some(_) => Err(Fail::Usage(String::from("one file at a time"))),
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
            "--kind" => kind = true,
            s if s.len() > 1 && s.starts_with('-') => return Err(Fail::Usage(format!("unknown option '{s}'"))),
            s => operand(s, &mut file)?,
        }
    }
    let file = file.unwrap_or_else(|| String::from("-"));
    let bytes = if file == "-" {
        cli::read_stdin(USAGE)
    } else {
        std::fs::read(&file).map_err(|e| Fail::Io(format!("{file}: {e}")))?
    };
    if kind {
        return Ok(format!("{}\n", xlslegacy::detect(&bytes).name()));
    }
    let wb = xlslegacy::open(&bytes).map_err(|e| Fail::Input(format!("{file}: {e}")))?;
    let mut out = String::new();
    if list {
        for s in wb.sheets() {
            out.push_str(&format!("{}\t{}\t{}\n", s.index + 1, s.name, state(s.state)));
        }
        return Ok(out);
    }
    if json {
        out.push_str(&format!(
            "{{\"kind\":\"{}\",\"charset\":\"{}\",\"date1904\":{},\"sheets\":[",
            wb.kind().name(),
            wb.charset.name(),
            wb.date1904
        ));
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
    if wb.sheets().is_empty() {
        return Ok(out);
    }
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
