//! Writes adversarial workbooks for the verify-full oracles (research/ooxml/oracle.py).
//!
//!     cargo run --release -p ooxml --example adversarial -- OUTDIR WORKBOOKS SHEETS SEED
//!
//! OUTDIR/wbN/ holds the parts of workbook N (sheets T0, T1, ...), OUTDIR/wbN.json the
//! expected cells: per sheet a list of rows, each cell null, ["t", text] or ["n", number].
#[path = "../tests/common/tables.rs"]
mod tables;
use ooxml::{SheetOptions, WorkbookWriter};
use tables::{GenCell, Rng, table, values};

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (out, n_wb, n_sheets, seed): (&str, usize, usize, u64) =
        (&a[0], a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap());
    let mut rng = Rng(seed);
    let mut total = 0;
    for w in 0..n_wb {
        let mut wb = WorkbookWriter::new();
        let mut json = String::from("[");
        for s in 0..n_sheets {
            let mut tbl = table(&mut rng, 12, 8);
            if s == 0 && w % 10 == 0 {
                // one long cell at the limit per ten workbooks
                tbl.push(vec![GenCell::Text("가😀".repeat(10_922) + "a")]);
            }
            wb.start_sheet(&format!("T{s}"), SheetOptions { header_rows: 0, text_columns: vec![], autofilter: false });
            json.push_str(if s > 0 { ",[" } else { "[" });
            for (r, row) in tbl.iter().enumerate() {
                wb.push_row(&values(row));
                json.push_str(if r > 0 { ",[" } else { "[" });
                for (c, cell) in row.iter().enumerate() {
                    if c > 0 {
                        json.push(',');
                    }
                    match cell {
                        GenCell::Empty => json.push_str("null"),
                        GenCell::Text(t) => {
                            json.push_str("[\"t\",");
                            json_str(t, &mut json);
                            json.push(']');
                        }
                        GenCell::Number(n) => {
                            json.push_str("[\"n\",\"");
                            json.push_str(n);
                            json.push_str("\"]");
                        }
                    }
                }
                json.push(']');
            }
            json.push(']');
            total += 1;
        }
        json.push(']');
        let pkg = wb.finish();
        assert!(pkg.report.is_clean(), "{:?}", pkg.report);
        let dir = std::path::Path::new(out).join(format!("wb{w}"));
        for p in &pkg.parts {
            let path = dir.join(&p.name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &p.data).unwrap();
        }
        std::fs::write(std::path::Path::new(out).join(format!("wb{w}.json")), json).unwrap();
    }
    println!("adversarial: {n_wb} workbooks, {total} tables written to {out}");
}
