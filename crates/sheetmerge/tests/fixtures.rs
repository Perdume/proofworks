//! The fixture bundle (research/sheetmerge/make_fixtures.py): every scenario merges to the
//! table and counts the generator expects, in every output format, and the outputs read back
//! to that table.

use std::path::{Path, PathBuf};

use sheetmerge::json::{self, Json};
use sheetmerge::{Merged, Target, csv, merge, plan, read_all, wasm, write};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

pub fn scenarios() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(data())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.join("expect.tsv").exists())
        .collect();
    v.sort();
    assert!(v.len() >= 6, "fixture bundle missing: run research/sheetmerge/make_fixtures.py");
    v
}

/// The input files of a scenario, in name order.
pub fn inputs(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir.join("in"))
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap())
        })
        .collect();
    v.sort();
    v
}

fn merged(dir: &Path) -> (Merged, String) {
    let files = inputs(dir);
    let list: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let books = read_all(&list);
    let opts = std::fs::read_to_string(dir.join("opts.json")).unwrap();
    let j = json::parse(&opts).unwrap();
    let p = plan(&books, &wasm::plan_options(&j));
    let e = wasm::edits(&j, &p.alignment.union);
    (merge(p, &e, &wasm::merge_settings(&j)).unwrap(), opts)
}

fn grid(m: &Merged) -> Vec<Vec<String>> {
    let t = &m.result.table;
    std::iter::once(t.header.clone()).chain(t.rows.iter().cloned()).collect()
}

fn tsv(g: &[Vec<String>]) -> String {
    g.iter().map(|r| r.join("\t") + "\n").collect()
}

#[test]
fn merged_tables_match_the_generator() {
    for dir in scenarios() {
        let (m, _) = merged(&dir);
        let want = std::fs::read_to_string(dir.join("expect.tsv")).unwrap();
        let got = tsv(&grid(&m));
        assert_eq!(got, want, "{}: merged table", dir.display());
    }
}

#[test]
fn counts_match_and_rows_are_conserved() {
    for dir in scenarios() {
        let (m, _) = merged(&dir);
        let e = json::parse(&std::fs::read_to_string(dir.join("expect.json")).unwrap()).unwrap();
        let n = |k: &str| e.get(k).and_then(Json::as_usize).unwrap();
        let r = &m.result;
        let blank = r.skipped.iter().filter(|s| s.reason == sheetmerge::tablediff::SkipReason::Blank).count();
        let total = r.skipped.len() - blank;
        let name = dir.display();
        assert_eq!(m.plan.picks.len(), n("tables"), "{name}: tables");
        assert_eq!(m.input_rows, n("input_rows"), "{name}: input rows");
        assert_eq!(r.table.rows.len(), n("rows"), "{name}: rows");
        assert_eq!(r.duplicates.len(), n("duplicates"), "{name}: duplicates");
        assert_eq!(blank, n("blank_rows"), "{name}: blank rows");
        assert_eq!(total, n("total_rows"), "{name}: total rows");
        // every input row is in the output, a duplicate or left out, once
        assert_eq!(r.table.rows.len(), m.input_rows - r.duplicates.len() - r.skipped.len(), "{name}: invariant");
        let mut seen: Vec<(usize, usize)> = r.origin.clone();
        seen.extend(r.duplicates.iter().map(|d| (d.table, d.row)));
        seen.extend(r.skipped.iter().map(|s| (s.table, s.row)));
        seen.sort_unstable();
        let all: Vec<(usize, usize)> =
            m.plan.tables.iter().enumerate().flat_map(|(t, tab)| (0..tab.rows.len()).map(move |r| (t, r))).collect();
        assert_eq!(seen, all, "{name}: each input row accounted for once");
        assert_eq!(sheetmerge::left_out_rows(&m).len(), r.duplicates.len() + r.skipped.len());
    }
}

fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let ar = zipkit::read::Archive::open(bytes).unwrap();
    ar.entries
        .iter()
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), ar.extract(bytes, e, 1 << 30).unwrap()))
        .collect()
}

/// Reads a sheet back as strings (numbers as written).
fn sheet_strings(s: &ooxml::reader::Sheet) -> Vec<Vec<String>> {
    use ooxml::reader::Cell;
    s.rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| match c {
                    Cell::Empty => String::new(),
                    Cell::Text(t) | Cell::Number(t) | Cell::Error(t) => t.clone(),
                    Cell::Bool(b) => String::from(if *b { "TRUE" } else { "FALSE" }),
                })
                .collect()
        })
        .collect()
}

fn padded(g: &[Vec<String>]) -> Vec<Vec<String>> {
    // the reader drops trailing empty cells; compare without them
    g.iter()
        .map(|r| {
            let mut r = r.clone();
            while r.last().is_some_and(String::is_empty) {
                r.pop();
            }
            r
        })
        .collect()
}

#[test]
fn xlsx_reads_back_exactly() {
    for dir in scenarios() {
        let (m, _) = merged(&dir);
        let o = write(&m, Target::Xlsx);
        let parts = unzip(&o.bytes);
        let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let sheets = ooxml::reader::read(&refs).unwrap();
        assert_eq!(sheets[0].name, "합친 표");
        assert_eq!(padded(&sheet_strings(&sheets[0])), padded(&grid(&m)), "{}: xlsx sheet 1", dir.display());
        // numbers only where the value is a canonical decimal outside the text columns
        let text_cols = m.text_columns();
        for (r, row) in sheets[0].rows.iter().enumerate().skip(1) {
            for (c, cell) in row.iter().enumerate() {
                if let ooxml::reader::Cell::Number(v) = cell {
                    assert!(!text_cols.contains(&c) && ooxml::number_shape(v).is_some(), "{r},{c} {v}");
                }
            }
        }
        let left = sheetmerge::left_out_rows(&m);
        if left.is_empty() {
            assert_eq!(sheets.len(), 1);
        } else {
            assert_eq!(sheets[1].name, "빠진 줄");
            assert_eq!(sheets[1].rows.len(), left.len() + 1);
            assert_eq!(padded(&sheet_strings(&sheets[1])[1..]), padded(&left));
        }
        assert_eq!(write(&m, Target::Xlsx).bytes, o.bytes, "deterministic");
    }
}

#[test]
fn csv_outputs_read_back() {
    for dir in scenarios() {
        let (m, _) = merged(&dir);
        let g = grid(&m);
        let o = write(&m, Target::ExcelCsv);
        let text = std::str::from_utf8(o.bytes.strip_prefix(b"\xEF\xBB\xBF").expect("BOM")).unwrap();
        assert_eq!(csv::parse(text, b',').rows, g, "{}: excel csv", dir.display());
        let o = write(&m, Target::LegacyCsv);
        let back = hanenc::cp949::decode(&o.bytes);
        assert_eq!(back.errors, 0);
        let want: Vec<Vec<String>> =
            g.iter().map(|r| r.iter().map(|c| sheetmerge::legacy_value(c, |_, _| {})).collect()).collect();
        assert_eq!(csv::parse(&back.text, b',').rows, want, "{}: legacy csv", dir.display());
        let replaced: usize = g
            .iter()
            .flatten()
            .map(|c| hanenc::cp949::encode(c, hanenc::cp949::Fallback::Similar).unmappable.len())
            .sum();
        assert_eq!(o.replaced.len(), replaced);
    }
}

#[test]
fn page_operations_give_the_same_bytes() {
    for dir in scenarios() {
        let (m, opts) = merged(&dir);
        let files = inputs(&dir);
        let list: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let books = read_all(&list);
        for t in Target::ALL {
            let o = opts.trim().trim_end_matches('}').to_string() + &format!(r#","target":"{}"}}"#, t.code());
            let (meta, bytes) = wasm::merge_json(&books, &o).unwrap();
            assert_eq!(bytes, write(&m, t).bytes, "{} {}", dir.display(), t.code());
            let j = json::parse(&meta).unwrap();
            assert_eq!(j.get("rows").and_then(Json::as_usize), Some(m.result.table.rows.len()));
        }
        // load gives books and a plan
        let j = json::parse(&wasm::load_json(&books, &opts)).unwrap();
        assert_eq!(j.get("books").and_then(Json::as_array).map(<[Json]>::len), Some(books.len()));
        assert!(j.get("plan").and_then(|p| p.get("union")).is_some());
    }
}

#[test]
fn scenario_specifics() {
    let by = |name: &str| merged(&data().join(name)).0;
    // branches: 금액(원) and 주문 번호 matched by normalization, 전화번호 joined by the person,
    // the spacer column left out, a title row skipped, an 18-digit-free long number kept
    let m = by("branches");
    assert_eq!(m.alignment.union, ["주문번호", "주문일", "상품명", "수량", "금액", "연락처", "송장번호", "비고"]);
    assert_eq!(m.plan.picks[1].header_row, 2, "부산: header under a title and a blank row");
    assert_eq!(m.plan.picks[2].blank_columns, [5], "대구: spacer column");
    assert!(
        m.plan
            .suggestions
            .iter()
            .any(|s| m.plan.alignment.union[s.keep] == "연락처" && m.plan.alignment.union[s.other] == "전화번호")
    );
    let tc = m.text_columns();
    let col = |n: &str| m.result.table.header.iter().position(|h| h == n).unwrap();
    for n in ["출처", "주문번호", "연락처", "송장번호"] {
        assert!(tc.contains(&col(n)), "{n} kept as text");
    }
    assert!(!tc.contains(&col("수량")) && !tc.contains(&col("금액")));
    // months: hidden sheet and empty sheet left out
    let m = by("months");
    assert_eq!(m.plan.picks.len(), 3);
    assert_eq!(m.plan.empty_sheets.len(), 1);
    // same-sheet: the 명단 sheet wherever it is, header under a note row
    let m = by("same-sheet");
    assert_eq!(m.plan.same_name.as_deref(), Some("명단"));
    assert!(m.plan.picks.iter().all(|p| p.label.ends_with(".xlsx")));
    assert_eq!(m.plan.picks[1].header_row, 1);
    // archive: CP949 and NFD names read, junk left out
    let m = by("archive");
    let labels: Vec<&str> = m.plan.picks.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["서울.csv", "부산.csv", "대전.xlsx"]);
}
