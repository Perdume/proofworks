//! Writes a small workbook using every look (for research/ooxml/looks_check.py).
//! usage: cargo run --example looks -- OUTDIR
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

fn main() {
    let out = std::env::args().nth(1).expect("OUTDIR");
    let mut w = WorkbookWriter::new();
    w.start_sheet("looks", SheetOptions { header_rows: 1, ..SheetOptions::default() });
    let fills = [Fill::None, Fill::Added, Fill::Removed, Fill::Changed];
    w.push_row_styled(&[
        (Value::Text("fill"), Look::default()),
        (Value::Text("bold"), Look::default()),
        (Value::Text("text"), Look::default()),
        (Value::Text("value"), Look::default()),
    ]);
    for (i, fill) in fills.iter().enumerate() {
        for bold in [false, true] {
            for text in [false, true] {
                let look = Look { fill: *fill, bold, text };
                let v = if text { Value::Text("007") } else { Value::Number("12.5") };
                let label = format!("{i}");
                w.push_row_styled(&[
                    (Value::Text(&label), look),
                    (Value::Text(if bold { "1" } else { "0" }), look),
                    (Value::Text(if text { "1" } else { "0" }), look),
                    (v, look),
                ]);
            }
        }
    }
    let pkg = w.finish();
    for p in &pkg.parts {
        let path = std::path::Path::new(&out).join(&p.name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &p.data).unwrap();
    }
}
