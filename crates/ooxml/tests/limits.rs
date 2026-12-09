//! Excel's limits: reported, never silent.
use ooxml::reader::{self, Cell};
use ooxml::{MAX_COLS, MAX_ROWS, SheetOptions, Value, WorkbookWriter, col_index, col_name, sheet_name};

fn read(pkg: &ooxml::Package) -> Vec<reader::Sheet> {
    let parts: Vec<(&str, &[u8])> = pkg.parts.iter().map(|p| (p.name.as_str(), p.data.as_slice())).collect();
    reader::read(&parts).unwrap()
}

#[test]
fn column_letters() {
    for c in 0..MAX_COLS {
        assert_eq!(col_index(&col_name(c)), Some(c));
    }
    assert_eq!(
        (col_name(0).as_str(), col_name(25).as_str(), col_name(26).as_str(), col_name(16383).as_str()),
        ("A", "Z", "AA", "XFD")
    );
    assert_eq!(col_index("XFE"), None);
}

#[test]
fn long_cell_is_cut_and_reported() {
    let long = "가".repeat(32_766) + "😀"; // 32,768 UTF-16 units
    let mut wb = WorkbookWriter::new();
    wb.push_row(&[Value::Text("ok"), Value::Text(&long)]);
    let pkg = wb.finish();
    assert_eq!(pkg.report.truncated_cells.len(), 1);
    assert_eq!(pkg.report.truncated_cells[0].1, 32_768);
    let s = read(&pkg);
    match &s[0].rows[0][1] {
        Cell::Text(t) => assert_eq!(t.encode_utf16().count(), 32_766),
        c => panic!("{c:?}"),
    }
    let exact = "a".repeat(32_767);
    let mut wb = WorkbookWriter::new();
    wb.push_row(&[Value::Text(&exact)]);
    assert!(wb.finish().report.is_clean());
}

#[test]
fn too_many_columns_reported() {
    let cells: Vec<String> = (0..MAX_COLS + 3).map(|i| i.to_string()).collect();
    let row: Vec<Value> = cells.iter().map(|c| Value::Number(c)).collect();
    let mut wb = WorkbookWriter::new();
    wb.push_row(&row);
    let pkg = wb.finish();
    assert_eq!(pkg.report.dropped_cells, vec![(0, 3)]);
    assert_eq!(read(&pkg)[0].rows[0].len(), MAX_COLS);
}

#[test]
fn too_many_rows_split_with_header() {
    let mut wb = WorkbookWriter::new();
    wb.start_sheet("주문", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: true });
    wb.push_row(&[Value::Text("번호"), Value::Text("값")]);
    let n = MAX_ROWS + 5; // data rows
    let mut buf = String::new();
    for i in 0..n {
        buf.clear();
        buf.push_str(&i.to_string());
        wb.push_row(&[Value::Number(&buf)]);
    }
    let pkg = wb.finish();
    assert_eq!(pkg.report.split_sheets, vec![vec!["주문".to_string(), "주문 (2)".to_string()]]);
    let s = read(&pkg);
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].rows.len(), MAX_ROWS);
    assert_eq!(s[1].rows.len(), 1 + (n + 1 - MAX_ROWS));
    assert_eq!(s[1].rows[0], vec![Cell::Text("번호".into()), Cell::Text("값".into())]);
    assert_eq!(s[1].rows.last().unwrap()[0], Cell::Number((n - 1).to_string()));
    println!("limits: {} data rows split into 2 sheets of at most 1,048,576 rows, header repeated", n);
}

#[test]
fn sheet_names() {
    assert_eq!(sheet_name("1/2: 매출[최종]?"), "1_2_ 매출_최종__");
    assert_eq!(sheet_name("'quoted'"), "quoted");
    assert_eq!(sheet_name(""), "Sheet");
    assert_eq!(sheet_name("History"), "History_");
    assert_eq!(sheet_name(&"가".repeat(40)).chars().count(), 31);
    let mut wb = WorkbookWriter::new();
    for n in ["Data", "data", "DATA", "a/b"] {
        wb.start_sheet(n, SheetOptions::default());
        wb.push_row(&[Value::Text(n)]);
    }
    let pkg = wb.finish();
    let names: Vec<String> = read(&pkg).into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Data", "data (2)", "DATA (3)", "a_b"]);
    assert_eq!(pkg.report.renamed_sheets.len(), 3);
}

#[test]
fn non_canonical_number_becomes_text() {
    let mut wb = WorkbookWriter::new();
    wb.push_row(&[Value::Number("007"), Value::Number("7")]);
    let pkg = wb.finish();
    assert_eq!(pkg.report.numbers_as_text.len(), 1);
    assert_eq!(read(&pkg)[0].rows[0], vec![Cell::Text("007".into()), Cell::Number("7".into())]);
}

#[test]
fn styles_for_numbers_and_text_columns() {
    let mut wb = WorkbookWriter::new();
    wb.start_sheet("s", SheetOptions { header_rows: 1, text_columns: vec![1], autofilter: true });
    wb.push_row(&[Value::Text("금액"), Value::Text("전화")]);
    wb.push_row(&[Value::Number("123456789012"), Value::Text("01012345678")]);
    wb.push_row(&[Value::Number("3.14"), Value::Empty]);
    let pkg = wb.finish();
    let s = &read(&pkg)[0];
    let st = |r, c| s.styles.get(&(r, c)).copied();
    assert_eq!((st(0, 0), st(0, 1), st(1, 0), st(1, 1), st(2, 0)), (Some(1), Some(1), Some(3), Some(2), Some(5)));
    let sheet = String::from_utf8(pkg.part("xl/worksheets/sheet1.xml").unwrap().to_vec()).unwrap();
    assert!(sheet.contains("<pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/>"));
    assert!(sheet.contains("<autoFilter ref=\"A1:B3\"/>"));
    assert!(sheet.contains("<col min=\"2\" max=\"2\" width=\"13.7109375\" customWidth=\"1\" style=\"2\"/>"), "{sheet}");
    let wbx = String::from_utf8(pkg.part("xl/workbook.xml").unwrap().to_vec()).unwrap();
    assert!(
        wbx.contains(
            "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"0\" hidden=\"1\">'s'!$A$1:$B$3</definedName>"
        ),
        "{wbx}"
    );
}

#[test]
fn throughput() {
    let mut rng = 1u64;
    let rows: Vec<Vec<String>> = (0..100_000)
        .map(|_| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            vec![
                format!("2026120{:013}", rng % 10_000_000_000_000),
                ["김민준", "이서연", "박지호"][(rng >> 20) as usize % 3].to_string(),
                format!("010{:08}", rng % 100_000_000),
                format!("{}", rng % 100000),
                "서울특별시 강남구 테헤란로 123".to_string(),
            ]
        })
        .collect();
    let t = std::time::Instant::now();
    let mut wb = WorkbookWriter::new();
    wb.start_sheet("주문", SheetOptions { header_rows: 0, text_columns: vec![0, 2], autofilter: false });
    for r in &rows {
        wb.push_row(&[
            Value::Text(&r[0]),
            Value::Text(&r[1]),
            Value::Text(&r[2]),
            Value::Number(&r[3]),
            Value::Text(&r[4]),
        ]);
    }
    let pkg = wb.finish();
    let secs = t.elapsed().as_secs_f64();
    let bytes: usize = pkg.parts.iter().map(|p| p.data.len()).sum();
    println!("limits: 100,000 rows x 5 cells written in {:.0} ms ({:.1} MB of XML)", secs * 1000.0, bytes as f64 / 1e6);
    assert!(secs < 5.0);
}
