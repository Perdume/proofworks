//! The recorded oracle subset (the P19 gate in the quick check).
//!
//! research/xlslegacy/oracle.py had LibreOffice save 37 openpyxl workbooks as Excel 97-2003
//! (`tests/data/oracle/*.xls`) and as `.xlsx`. It checked every value xlslegacy reads from
//! the `.xls` against openpyxl's reading of the original, and every cell against the
//! workspace's `xlsxread` reading LibreOffice's `.xlsx`; with `--record` it wrote that
//! second reading (after the documented differences) to `expected.tsv`. The workbooks:
//! 24 of xlsxread's random workbooks (gen.py, seed 9), 12 formula workbooks
//! (gen_formulas.py, seed 5) and the bank statement gate (gen_bank.py, 2,600 rows, short
//! memos). This test reads each `.xls` with the library and wants every sheet name, state,
//! merged range and cell (kind, value, number text, date, shown text, formula) to equal
//! the record; numbers to the bit.

use std::collections::BTreeMap;
use std::path::Path;
use xlslegacy::{Cell, SheetState, Value};

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            other => panic!("bad escape \\{other:?} in {s:?}"),
        }
    }
    out
}

struct Want {
    t: String,
    v: String,
    extra: String,
    shown: String,
    formula: Option<String>,
}

fn same_number(got: f64, want: &str) -> bool {
    want.parse::<f64>().is_ok_and(|w| w.to_bits() == got.to_bits())
}

/// Differences between a cell and its record, by field.
fn diff(cell: &Cell, w: &Want) -> Vec<String> {
    let mut bad = Vec::new();
    let (t, value_ok, extra) = match &cell.value {
        Value::Empty => ("z", w.v.is_empty(), ""),
        Value::Str(s) => ("s", unesc(&w.v) == *s, ""),
        Value::Num(n, raw) => ("n", same_number(*n, &w.v), raw.as_str()),
        Value::Bool(b) => ("b", w.v == if *b { "1" } else { "0" }, ""),
        Value::Err(e) => ("e", unesc(&w.v) == *e, ""),
        Value::Date { serial, iso } => ("d", same_number(*serial, &w.v), iso.as_str()),
    };
    if t != w.t {
        bad.push(format!("type {t} want {}", w.t));
        return bad;
    }
    if !value_ok {
        bad.push(format!("value {:?} want {}", cell.value, w.v));
    }
    if extra != unesc(&w.extra) {
        bad.push(format!("raw/iso {extra:?} want {}", w.extra));
    }
    let shown = if w.shown == "\\=" { unesc(&w.v) } else { unesc(&w.shown) };
    if cell.display != shown {
        bad.push(format!("shown {:?} want {shown:?}", cell.display));
    }
    if cell.formula != w.formula {
        bad.push(format!("formula {:?} want {:?}", cell.formula, w.formula));
    }
    bad
}

struct Sheet {
    name: String,
    state: String,
    merged: Vec<[usize; 4]>,
    cells: BTreeMap<(usize, usize), Want>,
}

struct Book {
    file: String,
    date1904: bool,
    sheets: Vec<Sheet>,
}

fn load(tsv: &str) -> Vec<Book> {
    let mut books: Vec<Book> = Vec::new();
    for line in tsv.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "W" => books.push(Book { file: f[1].to_string(), date1904: f[2] == "1", sheets: Vec::new() }),
            "S" => {
                let merged = f[3]
                    .split(' ')
                    .filter(|m| !m.is_empty())
                    .map(|m| {
                        let v: Vec<usize> = m.split(',').map(|x| x.parse().unwrap()).collect();
                        [v[0], v[1], v[2], v[3]]
                    })
                    .collect();
                let b = books.last_mut().unwrap();
                b.sheets.push(Sheet { name: unesc(f[1]), state: f[2].to_string(), merged, cells: BTreeMap::new() });
            }
            "C" => {
                assert_eq!(f.len(), 8, "{line}");
                let w = Want {
                    t: f[3].to_string(),
                    v: f[4].to_string(),
                    extra: f[5].to_string(),
                    shown: f[6].to_string(),
                    formula: f[7].strip_prefix('=').map(unesc),
                };
                let s = books.last_mut().unwrap().sheets.last_mut().unwrap();
                s.cells.insert((f[1].parse().unwrap(), f[2].parse().unwrap()), w);
            }
            other => panic!("unknown record {other:?}"),
        }
    }
    books
}

fn state(s: SheetState) -> &'static str {
    match s {
        SheetState::Visible => "visible",
        SheetState::Hidden => "hidden",
        SheetState::VeryHidden => "veryHidden",
    }
}

#[test]
fn recorded_subset() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/oracle");
    let books = load(&std::fs::read_to_string(dir.join("expected.tsv")).unwrap());
    assert!(books.len() >= 37, "{} workbooks", books.len());
    let mut bad = Vec::new();
    let mut cells = 0;
    let mut rows_in_gate = 0;
    for b in &books {
        let bytes = std::fs::read(dir.join(&b.file)).unwrap();
        let wb = xlslegacy::open(&bytes).unwrap_or_else(|e| panic!("{}: {e}", b.file));
        assert_eq!(wb.kind(), xlslegacy::Kind::Cfb, "{}", b.file);
        assert_eq!(wb.date1904, b.date1904, "{}", b.file);
        let names: Vec<&str> = wb.sheets().iter().map(|s| s.name.as_str()).collect();
        let want: Vec<&str> = b.sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, want, "{}", b.file);
        for (i, s) in b.sheets.iter().enumerate() {
            assert_eq!(state(wb.sheets()[i].state), s.state, "{} {}", b.file, s.name);
            let t = wb.read(i).unwrap_or_else(|e| panic!("{} {}: {e}", b.file, s.name));
            if b.file == "bank.xls" && i == 0 {
                rows_in_gate = t.rows.len();
            }
            let mut merged: Vec<[usize; 4]> =
                t.merged.iter().map(|m| [m.first_row, m.first_col, m.last_row, m.last_col]).collect();
            let mut want_merged = s.merged.clone();
            merged.sort();
            want_merged.sort();
            if merged != want_merged {
                bad.push(format!("{} {}: merged {merged:?} want {want_merged:?}", b.file, s.name));
            }
            let mut seen = 0;
            for (r, row) in t.rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    if cell.value == Value::Empty && cell.formula.is_none() {
                        continue;
                    }
                    match s.cells.get(&(r, c)) {
                        None => bad.push(format!("{} {} ({r},{c}): {cell:?} not in the record", b.file, s.name)),
                        Some(w) => {
                            seen += 1;
                            for d in diff(cell, w) {
                                bad.push(format!("{} {} ({r},{c}): {d}", b.file, s.name));
                            }
                        }
                    }
                }
            }
            if seen != s.cells.len() {
                bad.push(format!("{} {}: {} cells read, {} recorded", b.file, s.name, seen, s.cells.len()));
            }
            cells += seen;
        }
    }
    if !bad.is_empty() {
        let n = bad.len();
        bad.truncate(40);
        panic!("{n} differences:\n{}", bad.join("\n"));
    }
    assert!(rows_in_gate >= 2_500, "the gate sheet has {rows_in_gate} rows");
    println!(
        "oracle: {} LibreOffice .xls files, {cells} cells equal to the recorded reading (bank gate: {rows_in_gate} rows)",
        books.len()
    );
}
