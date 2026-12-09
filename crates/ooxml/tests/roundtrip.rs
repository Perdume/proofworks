//! Write tables, read them back with the crate's reader, require every cell unchanged.
mod common;
use common::tables::{GenCell, Rng, table, values};
use ooxml::reader::{self, Cell};
use ooxml::xml::{decode_entities, escape_text, tokenize, unescape_xstring};
use ooxml::{SheetOptions, WorkbookWriter, number_shape};

fn parts(pkg: &ooxml::Package) -> Vec<(&str, &[u8])> {
    pkg.parts.iter().map(|p| (p.name.as_str(), p.data.as_slice())).collect()
}

fn expect(row: &[GenCell]) -> Vec<Cell> {
    let mut v: Vec<Cell> = row
        .iter()
        .map(|c| match c {
            GenCell::Empty => Cell::Empty,
            GenCell::Text(t) if t.is_empty() => Cell::Text(String::new()),
            GenCell::Text(t) => Cell::Text(t.clone()),
            GenCell::Number(n) => Cell::Number(n.clone()),
        })
        .collect();
    while v.last() == Some(&Cell::Empty) {
        v.pop();
    }
    v
}

#[test]
fn escape_round_trip() {
    let mut rng = Rng(11);
    for _ in 0..100_000 {
        let s = common::tables::text(&mut rng);
        let mut x = String::new();
        escape_text(&s, &mut x);
        assert!(!x.contains('\r') && !x.chars().any(|c| (c as u32) < 0x20 && c != '\t' && c != '\n'));
        let back = unescape_xstring(&decode_entities(&x).unwrap());
        assert_eq!(back, s, "{x:?}");
    }
    println!("roundtrip: ST_Xstring escape of 100000 adversarial strings decodes back exactly");
}

#[test]
fn ten_thousand_tables() {
    let mut rng = Rng(2026);
    let (mut cells, mut tables) = (0usize, 0usize);
    for t in 0..10_000 {
        let mut wb = WorkbookWriter::new();
        let sheets: Vec<Vec<Vec<GenCell>>> = (0..rng.below(3) + 1).map(|_| table(&mut rng, 12, 8)).collect();
        for (i, tbl) in sheets.iter().enumerate() {
            let opts = SheetOptions {
                header_rows: rng.below(2),
                text_columns: (0..8).filter(|_| rng.below(4) == 0).collect(),
                autofilter: rng.below(2) == 0,
            };
            wb.start_sheet(&format!("표 {t}-{i}"), opts);
            for row in tbl {
                wb.push_row(&values(row));
            }
        }
        let pkg = wb.finish();
        assert!(pkg.report.is_clean(), "{:?}", pkg.report);
        for p in &pkg.parts {
            let s = std::str::from_utf8(&p.data).unwrap();
            assert!(tokenize(s).is_ok(), "{} is not well-formed", p.name);
        }
        let read = reader::read(&parts(&pkg)).unwrap();
        assert_eq!(read.len(), sheets.len());
        for (tbl, sh) in sheets.iter().zip(&read) {
            let mut want: Vec<Vec<Cell>> = tbl.iter().map(|r| expect(r)).collect();
            while want.last().is_some_and(|r| r.is_empty()) {
                want.pop();
            }
            let mut got = sh.rows.clone();
            while got.last().is_some_and(|r| r.is_empty()) {
                got.pop();
            }
            assert_eq!(got, want, "table {t} sheet {}", sh.name);
            cells += tbl.iter().map(|r| r.len()).sum::<usize>();
        }
        tables += sheets.len();
    }
    println!("roundtrip: {tables} adversarial tables ({cells} cells) in 10000 workbooks: 0 mismatches on re-read");
}

#[test]
fn deterministic() {
    let make = || {
        let mut rng = Rng(5);
        let tbl = table(&mut rng, 30, 6);
        let mut wb = WorkbookWriter::new();
        wb.start_sheet("a", SheetOptions { header_rows: 1, text_columns: vec![1], autofilter: true });
        for r in &tbl {
            wb.push_row(&values(r));
        }
        wb.finish()
    };
    assert_eq!(make(), make());
}

#[test]
fn numbers_keep_their_digits() {
    let mut rng = Rng(99);
    for _ in 0..100_000 {
        let n = common::tables::number(&mut rng);
        let frac = number_shape(&n).unwrap_or_else(|| panic!("{n}"));
        assert_eq!(frac, n.split_once('.').map_or(0, |(_, f)| f.len()));
        // a 15-digit decimal survives the trip through an IEEE double (what Excel stores)
        let d: f64 = n.parse().unwrap();
        let back = format!("{d:.frac$}");
        assert_eq!(back.trim_start_matches('-'), n.trim_start_matches('-'), "{n}");
    }
    for bad in [
        "",
        "-",
        "007",
        "1.50",
        "+1",
        "1e5",
        "1E5",
        "1,000",
        ".5",
        "5.",
        "-0",
        "1234567890123456",
        "0.0000000000000001",
        " 1",
        "1 ",
        "١٢٣",
        "0x10",
    ] {
        assert_eq!(number_shape(bad), None, "{bad:?}");
    }
    for good in ["0", "-1", "3.14", "0.05", "-0.5", "123456789012345", "0.000000000000001", "99999999999999.9"] {
        assert!(number_shape(good).is_some(), "{good:?}");
    }
    println!("roundtrip: 100000 generated canonical numbers survive an f64 round trip with their digits");
}
