//! The recorded LibreOffice comparison (research/xlsxread/oracle.py --record), checked
//! without LibreOffice: every cell where LibreOffice's "as shown" CSV and xlsxread agreed
//! must still give LibreOffice's text, and every cell with a known difference must still
//! give the text recorded with it.

#[path = "../src/bin/unzip.rs"]
#[allow(dead_code)]
mod unzip;

use std::collections::BTreeMap;
use std::path::Path;
use xlsxread::{Table, Workbook};

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn recorded_libreoffice_text() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/oracle");
    let tsv = std::fs::read_to_string(dir.join("expected.tsv")).unwrap();
    let mut books: BTreeMap<String, Vec<Table>> = BTreeMap::new();
    let (mut equal, mut known) = (0usize, BTreeMap::<String, usize>::new());
    for line in tsv.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 7, "{line}");
        let tables = books.entry(f[0].to_string()).or_insert_with(|| {
            let parts = unzip::unzip(&std::fs::read(dir.join(f[0])).unwrap()).unwrap();
            let get = |n: &str| parts.get(n).map(Vec::as_slice);
            let wb = Workbook::open(&get).unwrap();
            (0..wb.sheets().len()).map(|i| wb.read(i).unwrap()).collect()
        });
        let (s, r, c): (usize, usize, usize) = (f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
        let shown = tables[s].get(r, c).map_or("", |x| x.display.as_str());
        let (lo, ours, kind) = (unesc(f[4]), unesc(f[5]), unesc(f[6]));
        if kind.is_empty() {
            assert_eq!(shown, lo, "{} sheet {s} row {r} col {c}: LibreOffice shows {lo:?}", f[0]);
            equal += 1;
        } else {
            assert_eq!(shown, ours, "{} sheet {s} row {r} col {c}: recorded {ours:?} ({kind})", f[0]);
            *known.entry(kind).or_default() += 1;
        }
    }
    println!("oracle: {} workbooks, {equal} cells shown as LibreOffice shows them", books.len());
    for (k, n) in &known {
        println!("oracle:   {n} cells with a known difference: {k}");
    }
    assert!(equal > 5_000);
}
