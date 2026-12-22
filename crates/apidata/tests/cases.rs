//! The fixture scenarios (research/apidata/make_fixtures.py): pages of one request in XML,
//! JSON with Korean keys, EUC-KR, UTF-16, arrays inside records, one record as an object, a
//! page refused with code 23. Each must give the generator's own table (expect.tsv), the
//! column kinds it states, and the findings it names; the workbook and the CSV must read back
//! to that table, numbers as numbers and codes as text.

mod common;

use apidata::json::Json;
use apidata::ooxml::reader::Cell;
use apidata::treeflat::ColumnKind;
use apidata::{Input, Target, cell_out, convert, wasm, write};
use common::*;

fn rules(c: &apidata::Converted, out: &apidata::Output) -> Vec<String> {
    c.findings.iter().chain(out.findings.iter()).map(|f| f.rule()).collect()
}

#[test]
fn scenarios_give_their_tables() {
    let (mut cells, mut numbers, mut texts) = (0, 0, 0);
    for dir in scenarios() {
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        let files = inputs(&dir);
        let (_, opts) = opts(&dir);
        let ins: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
        let c = convert(&ins, &wasm::settings(&opts));
        let expect = expect_rows(&dir);
        let meta = expect_json(&dir);

        // the table as written
        let mut got = vec![c.table.columns.iter().map(|x| x.name.clone()).collect::<Vec<_>>()];
        for r in 0..c.table.rows.len() {
            got.push((0..c.table.columns.len()).map(|col| cell_out(&c.table, r, col).unwrap_or_default()).collect());
        }
        assert_eq!(got, expect, "{name}: table differs from expect.tsv");

        // kinds, counts, ok, findings
        let kinds = meta.get("kinds").unwrap();
        for col in &c.columns {
            let want = kinds.get(&col.name).and_then(Json::as_str).unwrap();
            let have = if col.kind == ColumnKind::Number { "number" } else { "text" };
            assert_eq!(have, want, "{name}: column {} is {have}, expect.json says {want} ({:?})", col.name, col.why);
        }
        assert_eq!(c.table.rows.len(), meta.get("rows").and_then(Json::as_usize).unwrap(), "{name}: rows");
        assert_eq!(c.records, meta.get("records").and_then(Json::as_usize).unwrap(), "{name}: records");
        assert_eq!(c.ok, meta.get("ok").and_then(Json::as_bool).unwrap(), "{name}: ok ({:?})", c.findings);

        for target in [Target::Xlsx, Target::Csv] {
            let out = write(&c, target);
            let have = rules(&c, &out);
            for r in meta.get("findings").and_then(Json::as_array).unwrap() {
                let r = r.as_str().unwrap();
                assert!(have.iter().any(|h| h == r), "{name}: {r} not reported ({have:?})");
            }
            assert_eq!(out.bytes, write(&c, target).bytes, "{name}: {target:?} not the same bytes twice");
            match target {
                Target::Xlsx => {
                    let sh = sheets(&out.bytes);
                    assert_eq!(sh[0].name, "데이터");
                    assert_eq!(sh[1].name, "정보");
                    assert_eq!(sh[1].rows[0], vec![Cell::Text(String::from("파일"))]);
                    for (r, row) in expect.iter().enumerate() {
                        for (col, want) in row.iter().enumerate() {
                            let cell = sh[0].rows.get(r).and_then(|x| x.get(col)).cloned().unwrap_or(Cell::Empty);
                            let number = r > 0 && c.table.columns[col].kind == ColumnKind::Number;
                            let ok = match &cell {
                                Cell::Empty => want.is_empty(),
                                Cell::Text(t) => t == want && !(number && apidata::excel_number(want).is_some()),
                                Cell::Number(n) => n == want && number,
                                _ => false,
                            };
                            assert!(ok, "{name}: xlsx row {r} column {col}: {cell:?}, want {want:?}");
                            cells += 1;
                            match cell {
                                Cell::Number(_) => numbers += 1,
                                Cell::Text(_) => texts += 1,
                                _ => {}
                            }
                        }
                    }
                    assert_eq!(out.numbers, numbers_in(&sh[0]), "{name}: numbers counted");
                }
                Target::Csv => {
                    assert!(out.bytes.starts_with(b"\xEF\xBB\xBF"), "{name}: CSV without BOM");
                    let text = std::str::from_utf8(&out.bytes[3..]).unwrap();
                    assert!(text.ends_with("\r\n"));
                    assert_eq!(read_csv(text), expect, "{name}: CSV differs from expect.tsv");
                }
            }
        }
    }
    assert!(cells > 300 && numbers > 90 && texts > 150, "too few cells checked: {cells} ({numbers} numbers)");
    println!(
        "cases: {} scenarios, {cells} workbook cells = expect.tsv ({numbers} numbers, {texts} text)",
        scenarios().len()
    );
}

fn numbers_in(s: &apidata::ooxml::reader::Sheet) -> usize {
    s.rows.iter().flatten().filter(|c| matches!(c, Cell::Number(_))).count()
}

#[test]
fn info_sheet_lists_files_columns_and_findings() {
    let dir = data().join("page-error");
    let files = inputs(&dir);
    let ins: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
    let c = convert(&ins, &Default::default());
    let out = write(&c, Target::Xlsx);
    let info = &sheets(&out.bytes)[1];
    let text: Vec<String> = info
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| match c {
                    Cell::Text(t) => t.clone(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect();
    let all = text.join("\n");
    // both files, the error explained (code 23, this crate's words), the columns and why
    assert!(all.contains("버스도착_1.xml|XML|UTF-8|response.body.items.item|3|6|1|3|00|NORMAL SERVICE.\n"), "{all}");
    assert!(all.contains("버스도착_2.xml|XML|UTF-8||0|"), "{all}");
    assert!(all.contains("1초에 보낼 수 있는 요청 수를 넘었어요"), "{all}");
    assert!(all.contains("stationId|글자|코드·번호·날짜 열이라 글자로 둠|3"), "{all}");
    assert!(all.contains("predictTime1|숫자||3"), "{all}");
    assert!(all.contains("버스도착_2.xml|문제|API 오류 23:"), "{all}");
    assert!(all.contains("전체|주의|전체 6건 중 3건만 모였어요"), "{all}");
}

/// The text of the 정보 sheet, a line per row, cells joined with `|`.
fn info(out: &apidata::Output) -> String {
    let sh = sheets(&out.bytes);
    let last = sh.last().unwrap();
    assert_eq!(last.name, "정보");
    let cell = |c: &Cell| match c {
        Cell::Text(t) => t.clone(),
        _ => String::new(),
    };
    last.rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join("|")).collect::<Vec<_>>().join("\n")
}

#[test]
fn what_excel_cannot_hold_is_said_before_and_in_the_file() {
    // 16,390 columns (Excel has 16,384), a text past 32,767 letters, a number past 15 digits
    let wide: Vec<String> = (0..16_388).map(|i| format!("\"f{i}\":\"가{i}\"")).collect();
    let doc = format!(
        "[{{\"memo\":\"{}\",\"n\":0.1234567890123456,{}}},{{\"n\":1,\"f16387\":\"나\"}}]",
        "글".repeat(40_000),
        wide.join(",")
    );
    let c = convert(&[Input { name: "넓은 표.json", bytes: doc.as_bytes() }], &Default::default());
    assert_eq!(c.table.columns.len(), 16_390);
    let out = write(&c, Target::Xlsx);
    let limit = out.findings.iter().find(|f| f.id == "excel-limit").unwrap().message.as_str();
    assert!(limit.contains("열 6개(값 7개)") && limit.contains("칸 1개") && limit.contains("CSV"), "{limit}");
    // the writer counts the same: six cells of each row, one text cut in the table
    let rep = out.xlsx_report.as_ref().unwrap();
    assert_eq!(rep.dropped_cells, [(0, 6), (1, 6), (2, 6)]);
    assert_eq!(rep.truncated_cells.iter().filter(|(p, _)| p.sheet == 0).count(), 1);
    // the person reads it before saving, and later in the file
    assert_eq!(apidata::plan(&c, Target::Xlsx).findings.iter().map(|f| f.message.as_str()).collect::<Vec<_>>(), [limit]);
    let sheet = info(&out);
    assert!(sheet.contains(&format!("전체|주의|{limit}")), "{limit}");
    // a CSV has every value
    let csv = write(&c, Target::Csv);
    assert!(csv.findings.iter().all(|f| f.id != "excel-limit"));
    let rows = read_csv(std::str::from_utf8(&csv.bytes[3..]).unwrap());
    assert!(rows.iter().all(|r| r.len() == 16_390) && rows[1][0].chars().count() == 40_000);
}

#[test]
fn numbers_excel_cannot_hold_are_in_the_info_sheet() {
    let doc = "[{\"n\":1e300},{\"n\":2}]";
    let c = convert(&[Input { name: "a.json", bytes: doc.as_bytes() }], &Default::default());
    let out = write(&c, Target::Xlsx);
    assert_eq!(out.numbers_as_text, 1);
    assert!(info(&out).contains("전체|참고|숫자 열의 값 1개는"), "{}", info(&out));
}

#[test]
fn a_table_longer_than_a_sheet_says_how_many_sheets() {
    let mut doc = String::with_capacity(6 << 20);
    doc.push('[');
    for _ in 0..1_048_576 {
        doc.push_str("\"1\",");
    }
    doc.pop();
    doc.push(']');
    let c = convert(&[Input { name: "긴 표.json", bytes: doc.as_bytes() }], &Default::default());
    let limit = |rows: usize| {
        let mut t = c.clone();
        t.table.rows.truncate(rows);
        apidata::plan(&t, Target::Xlsx).findings.first().map(|f| f.message.clone())
    };
    // a sheet holds the names and 1,048,575 rows
    assert_eq!(limit(1_048_575), None);
    let two = limit(1_048_576).unwrap();
    assert!(two.contains("시트 2개") && !two.contains("CSV"), "{two}");
    let out = write(&c, Target::Xlsx);
    assert_eq!(out.xlsx_report.as_ref().unwrap().split_sheets[0].len(), 2);
    assert!(info(&out).contains(&format!("전체|주의|{two}")));
}

#[test]
fn commas_read_as_thousands_separators_are_named() {
    let read = |values: [&str; 2], settings: &apidata::Settings| {
        let doc = format!(r#"[{{"노선":"{}","n":1}},{{"노선":"{}","n":2}}]"#, values[0], values[1]);
        let c = convert(&[Input { name: "a.json", bytes: doc.as_bytes() }], settings);
        let said: Vec<String> =
            c.findings.iter().filter(|f| f.id == "thousands-separators").map(|f| f.message.clone()).collect();
        (c.table.columns[0].kind, cell_out(&c.table, 0, 0).unwrap(), said)
    };
    // An amount or a list of bus routes: nothing but the person can tell.
    let (kind, first, said) = read([" 140,144,145", "100,102"], &Default::default());
    assert_eq!((kind, first.as_str()), (ColumnKind::Number, "140144145"));
    assert!(matches!(&said[..], [m] if m.contains("노선(140,144,145 → 140144145)") && m.contains("글자로 두기")), "{said:?}");
    // Kept as text on request, or as text because another value says that it is a list.
    let keep = apidata::Settings { as_text: vec!["노선".into()], ..Default::default() };
    for (values, settings) in [(["140,144,145", "100,102"], &keep), (["140,144,145", "9401"], &Default::default())] {
        assert_eq!(read(values, settings), (ColumnKind::Text, "140,144,145".into(), vec![]));
    }
}

#[test]
fn a_csv_runs_no_formula_and_says_what_was_done() {
    let doc = r#"[{"=이름":"=1+1","전화":"+82-10-0000-0000","증감":"-3"},{"=이름":"@SUM(1,1)","전화":"0212345678","증감":"-1.5"}]"#;
    let c = convert(&[Input { name: "a.json", bytes: doc.as_bytes() }], &Default::default());
    let csv = write(&c, Target::Csv);
    let rows = read_csv(std::str::from_utf8(&csv.bytes[3..]).unwrap());
    let want = [["'=이름", "전화", "증감"], ["'=1+1", "'+82-10-0000-0000", "-3"], ["'@SUM(1,1)", "0212345678", "-1.5"]];
    assert_eq!(rows, want);
    let said = csv.findings.iter().find(|f| f.id == "csv-formula").map(|f| f.message.as_str()).unwrap();
    assert!(said.contains("4칸") && said.contains("=이름, 전화") && said.contains("xlsx"), "{said}");
    // It is known before the file is written, like the leading zeros Excel would drop.
    let ids = |o: &apidata::Output| o.findings.iter().map(|f| f.id).collect::<Vec<_>>();
    assert_eq!(ids(&apidata::plan(&c, Target::Csv)), ["csv-formula"]);
    let zeros = convert(&[Input { name: "a.json", bytes: br#"[{"zip":"03187"}]"# }], &Default::default());
    assert_eq!(ids(&apidata::plan(&zeros, Target::Csv)), ["csv-zeros"]);
    assert_eq!(ids(&write(&zeros, Target::Csv)), ["csv-zeros"]);
    // A workbook has text cells: as written.
    let xlsx = write(&c, Target::Xlsx);
    assert_eq!(ids(&xlsx), Vec::<&str>::new());
    assert_eq!(sheets(&xlsx.bytes)[0].rows[1][0], Cell::Text("=1+1".into()));
}

/// A JSON answer: page 1 of a list of `total`, with the records numbered `ids`.
fn page_one(ids: std::ops::Range<u32>, total: u32) -> Vec<u8> {
    let items: Vec<String> = ids.map(|i| format!("{{\"aptSeq\":\"{i}\"}}")).collect();
    let body = format!("{{\"items\":{{\"item\":[{}]}},\"pageNo\":1,\"totalCount\":{total}}}", items.join(","));
    format!("{{\"response\":{{\"header\":{{\"resultCode\":\"00\"}},\"body\":{body}}}}}").into_bytes()
}

/// The findings of a conversion: rule and file name (`""` for the whole table).
fn said(c: &apidata::Converted) -> Vec<(&'static str, &str)> {
    c.findings.iter().map(|f| (f.id, f.file.map_or("", |i| c.pages[i].name.as_str()))).collect()
}

#[test]
fn missing_and_repeated_pages_are_named() {
    let both = |a: &[u8], b: &[u8]| {
        convert(&[Input { name: "1월.json", bytes: a }, Input { name: "2월.json", bytes: b }], &Default::default())
    };
    // two months, each cut at 100: together more rows than either totalCount
    let (jan, feb) = (page_one(0..100, 120), page_one(500..600, 130));
    assert_eq!(said(&both(&jan, &feb)), [("partial-page", "1월.json"), ("partial-page", "2월.json")]);
    // one page saved under two names: as many rows as totalCount, half of them twice
    let half = page_one(0..3, 6);
    assert_eq!(said(&both(&half, &half)), [("repeated-page", "2월.json"), ("partial-page", "")]);
    // two whole months
    assert_eq!(said(&both(&page_one(0..5, 5), &page_one(5..12, 7))), []);
}

#[test]
fn options_drop_and_keep_as_text() {
    let dir = data().join("utf16");
    let files = inputs(&dir);
    let ins: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
    let s = apidata::Settings {
        drops: vec![String::from("closed"), String::from("없는열")],
        as_text: vec![String::from("isbn")],
        ..Default::default()
    };
    let c = convert(&ins, &s);
    let names: Vec<&str> = c.table.columns.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["libName", "seats", "books", "isbn"]);
    assert_eq!(c.dropped, ["closed"]);
    let isbn = c.columns.iter().find(|x| x.name == "isbn").unwrap();
    assert!(isbn.forced && isbn.kind == ColumnKind::Text);
    assert!(c.findings.iter().any(|f| f.id == "unknown-column" && f.message.contains("없는열")));
    let sh = sheets(&write(&c, Target::Xlsx).bytes);
    assert_eq!(sh[0].rows[1][3], Cell::Text(String::from("9788937460449")));
    assert_eq!(sh[0].rows[1][1], Cell::Number(String::from("620")));

    // every column left out: nothing to write, and said so
    let all = apidata::Settings {
        drops: c.table.columns.iter().map(|x| x.name.clone()).chain([String::from("closed")]).collect(),
        ..Default::default()
    };
    let none = convert(&ins, &all);
    assert!(!none.ok && none.findings.iter().any(|f| f.id == "no-table" && f.message.contains("모든 열을 뺐어요")));
    assert!(write(&none, Target::Xlsx).bytes.is_empty());
}

#[test]
fn arrays_explode_and_index() {
    let dir = data().join("festivals");
    let files = inputs(&dir);
    let ins: Vec<Input> = files.iter().map(|(n, b)| Input { name: n, bytes: b }).collect();
    let ex = convert(&ins, &apidata::Settings { arrays: apidata::treeflat::Arrays::Explode, ..Default::default() });
    // 2 tags x 2 times, 1 x 1, 0 tags (kept as one row) x 2 times
    assert_eq!(ex.table.rows.len(), 4 + 1 + 2, "{:?}", ex.table.rows.len());
    let ix = convert(&ins, &Default::default());
    let names: Vec<&str> = ix.table.columns.iter().map(|x| x.name.as_str()).collect();
    assert!(names.contains(&"tags[1]") && names.contains(&"times[1].open"), "{names:?}");
}

#[test]
fn answers_with_no_table() {
    for (bytes, id) in [
        (&b""[..], "empty"),
        (b"<html><body>404</body></html>", "html-page"),
        (b"SERVICE_KEY_IS_NOT_REGISTERED_ERROR", "api-error"),
        (b"{\"response\":{\"header\":{\"resultCode\":\"00\"},\"body\":{\"items\":\"\",\"totalCount\":0}}}", "no-table"),
        (b"{\"a\":", "parse-error"),
    ] {
        let c = convert(&[Input { name: "x.json", bytes }], &Default::default());
        assert!(!c.ok, "{id}");
        assert!(c.findings.iter().any(|f| f.id == id), "{id}: {:?}", c.findings);
        assert!(write(&c, Target::Xlsx).bytes.is_empty(), "{id}: wrote a file");
    }
}

#[test]
fn error_codes_explained() {
    for (code, said) in [
        ("20", "인증키(serviceKey)를 넣었는지"),
        ("22", "하루 요청 한도"),
        ("23", "1초에 보낼 수 있는 요청 수"),
        ("30", "등록되지 않은 인증키"),
        ("31", "활용 기간이 끝난 인증키"),
    ] {
        let xml = format!(
            "<response><header><resultCode>{code}</resultCode><resultMsg>ERR</resultMsg></header><body><items/></body></response>"
        );
        let c = convert(&[Input { name: "e.xml", bytes: xml.as_bytes() }], &Default::default());
        let e = c.pages[0].api_error.as_ref().unwrap_or_else(|| panic!("{code}: no error read"));
        assert!(e.explain.contains(said), "{code}: {}", e.explain);
        assert!(c.findings.iter().any(|f| f.id == "api-error" && f.message.contains(said)), "{code}");
    }
}

#[test]
fn output_names() {
    let p = |names: &[&str]| -> String {
        let ins: Vec<Input> = names.iter().map(|n| Input { name: n, bytes: b"{\"data\":[{\"a\":1}]}" }).collect();
        apidata::output_name(&convert(&ins, &Default::default()).pages, Target::Xlsx)
    };
    assert_eq!(p(&["dir/아파트매매_p1.xml"]), "아파트매매_p1.xlsx");
    assert_eq!(p(&["a.json", "b.json", "c.json"]), "a 외 2개.xlsx");
    assert_eq!(p(&["-"]), "공공데이터.xlsx");
    assert_eq!(p(&["붙여넣은 응답"]), "붙여넣은 응답.xlsx");
}
