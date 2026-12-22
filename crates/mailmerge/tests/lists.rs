//! Lists as people keep them: two columns of phone numbers, attendance dates in the header
//! row, people without a number, rows hidden by a filter, cells a spreadsheet would run.

use std::collections::BTreeSet;

use mailmerge::json::{self, Json};
use mailmerge::{read, wasm};

/// The page's report for a list and the options it would send.
fn report(name: &str, bytes: &[u8], opts: &str) -> (Json, Vec<u8>) {
    let book = read::read(name, bytes).unwrap_or_else(|p| panic!("{name}: {}", p.message));
    let (meta, data) = wasm::merge_json(&book, opts);
    (json::parse(&meta).unwrap(), data)
}

fn csv(text: &str, opts: &str) -> (Json, Vec<u8>) {
    report("명단.csv", text.as_bytes(), opts)
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_array).unwrap_or(&[])
}

fn get<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

/// (rule, severity, message) of each finding.
fn findings(j: &Json) -> Vec<(String, String, String)> {
    arr(j, "findings")
        .iter()
        .map(|f| (get(f, "rule").to_string(), get(f, "severity").to_string(), get(f, "message").to_string()))
        .collect()
}

fn finding(j: &Json, rule: &str) -> Option<(String, String)> {
    findings(j).into_iter().find(|f| f.0 == format!("mailmerge/{rule}")).map(|f| (f.1, f.2))
}

fn to_column(j: &Json) -> String {
    j.get("to").map(|t| get(t, "column").to_string()).unwrap_or_default()
}

fn texts(j: &Json) -> Vec<String> {
    arr(j, "messages").iter().map(|m| get(m, "text").to_string()).collect()
}

#[test]
fn two_columns_of_numbers_are_pointed_out() {
    const T: &str = r#"{"template":"{보호자}님, {학생}이/가 결석했어요."}"#;
    let list = "학생,학생 휴대폰,보호자,보호자 휴대폰\n\
                김민수,010-1111-2222,김영희,010-3333-4444\n이서연,010-5555-6666,박정우,010-7777-8888\n";
    let (j, _) = csv(list, T);
    assert_eq!(to_column(&j), "학생 휴대폰");
    let (severity, message) = finding(&j, "many-recipient-columns").expect("which column is used is not said");
    assert_eq!(severity, "high");
    assert!(message.contains("‘학생 휴대폰’") && message.contains("‘보호자 휴대폰’"), "{message}");
    assert_eq!(j.get("ok").and_then(Json::as_bool), Some(false));
    // chosen by a person: nothing to say
    let (j, _) = csv(list, r#"{"template":"{보호자}님","to":"보호자 휴대폰"}"#);
    assert_eq!(findings(&j), []);
    let (j, _) =
        csv("상품,주문자연락처,수령인연락처\n책,010-1111-2222,010-3333-4444\n", r#"{"template":"{상품} 도착"}"#);
    assert!(finding(&j, "many-recipient-columns").is_some());
    // e-mail the same way
    let mail = "이름,이메일,보호자 이메일\n김민수,minsu@example.com,home@example.com\n";
    let (j, _) = csv(mail, r#"{"template":"{이름}님","channel":"email"}"#);
    assert!(finding(&j, "many-recipient-columns").is_some_and(|f| f.0 == "high"));
    // columns no header names, but both full of numbers
    let (j, _) = csv("이름,본인,비상\n김민수,010-1111-2222,010-3333-4444\n이서연,010-5555-6666,010-7777-8888\n", T);
    assert!(finding(&j, "many-recipient-columns").is_some());
}

#[test]
fn a_column_without_numbers_is_no_second_choice() {
    // named after the phone, but holding a carrier, a consent, a landline
    for (list, want) in [
        ("이름,휴대폰 통신사,휴대폰 번호\n김민수,SKT,010-1111-2222\n이서연,KT,010-3333-4444\n", "휴대폰 번호"),
        ("이름,휴대폰,전화 상담\n김민수,010-1111-2222,O\n이서연,010-3333-4444,X\n", "휴대폰"),
        ("이름,집전화,휴대폰\n김민수,02-123-4567,010-1111-2222\n이서연,031-123-4567,010-3333-4444\n", "휴대폰"),
        ("이름,연락처,비상 연락처\n김민수,010-1111-2222,\n이서연,010-3333-4444,\n", "연락처"),
        // the same people twice, or one number in the remarks
        ("이름,받는 사람,휴대폰\n김민수,010-1111-2222,01011112222\n이서연,010-3333-4444,01033334444\n", "휴대폰"),
        (
            "이름,휴대폰,비고\n김민수,010-1111-2222,010-5555-6666\n이서연,010-3333-4444,\n정다솔,010-7777-8888,\n",
            "휴대폰",
        ),
    ] {
        let (j, _) = csv(list, r#"{"template":"{이름}님"}"#);
        assert_eq!(to_column(&j), want, "{list}");
        assert_eq!(finding(&j, "many-recipient-columns"), None, "{list}");
    }
    let (j, _) = csv(
        "이름,메일 수신 동의,메일 주소\n김민수,Y,minsu@example.com\n",
        r#"{"template":"{이름}님","channel":"email"}"#,
    );
    assert_eq!(to_column(&j), "메일 주소");
    assert_eq!(finding(&j, "many-recipient-columns"), None);
    // numbers nobody can read are still the named column's
    let (j, _) = csv("이름,휴대폰\n김민수,010-****-2222\n", r#"{"template":"{이름}님"}"#);
    assert_eq!(to_column(&j), "휴대폰");
    assert!(finding(&j, "bad-phone").is_some());
}

#[test]
fn people_without_a_number_are_not_the_heading() {
    // an attendance sheet: dates in the header row, one person without a phone
    let list = "이름,휴대폰,3/5,3/12,3/19\n김민수,010-1111-2222,O,O,X\n이서연,010-3333-4444,O,X,O\n정다솔,,O,O,O\n";
    let (j, _) = csv(list, r#"{"template":"{이름}님"}"#);
    assert_eq!(texts(&j), ["김민수님", "이서연님", "정다솔님"]);
    let l = j.get("list").unwrap();
    assert_eq!(l.get("header_row").and_then(Json::as_usize), Some(1));
    assert_eq!(l.get("header_sure").and_then(Json::as_bool), Some(true));
    // no header at all: the first person's row, and the page asks
    let (j, _) =
        csv("김민수,010-1111-2222,3반\n이서연,,3반\n박지호,010-3333-4444,2반\n", r#"{"template":"안녕하세요"}"#);
    let l = j.get("list").unwrap();
    assert_eq!(l.get("header_row").and_then(Json::as_usize), Some(1));
    assert_eq!(l.get("header_sure").and_then(Json::as_bool), Some(false));
}

/// An `.xlsx` with one sheet; `rows` are the sheet's rows, `hidden` the ones Excel hides.
fn workbook(rows: &[&[&str]], hidden: &[usize]) -> Vec<u8> {
    const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let mut data = String::new();
    for (i, r) in rows.iter().enumerate() {
        let n = i + 1;
        let off = if hidden.contains(&n) { " hidden=\"1\"" } else { "" };
        data.push_str(&format!("<row r=\"{n}\"{off}>"));
        for (c, v) in r.iter().enumerate() {
            let col = read::col_letters(c);
            data.push_str(&format!("<c r=\"{col}{n}\" t=\"inlineStr\"><is><t>{v}</t></is></c>"));
        }
        data.push_str("</row>");
    }
    let parts = [
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{REL}\"><Relationship Id=\"rId1\" Type=\"{R}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<workbook xmlns=\"{NS}\" xmlns:r=\"{R}\"><sheets><sheet name=\"명단\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "<Relationships xmlns=\"{REL}\"><Relationship Id=\"rId1\" Type=\"{R}/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(
                "<worksheet xmlns=\"{NS}\"><sheetData>{data}</sheetData><autoFilter ref=\"A1:C{}\"/></worksheet>",
                rows.len()
            ),
        ),
    ];
    let mut z = zipkit::write::Writer::new();
    for (name, xml) in &parts {
        z.add_file(name.as_bytes(), xml.as_bytes(), &Default::default()).unwrap();
    }
    z.finish(b"")
}

const CLASS: &[&[&str]] = &[
    &["이름", "휴대폰", "반"],
    &["김민수", "010-1111-2222", "1반"],
    &["이서연", "010-3333-4444", "2반"],
    &["박지호", "010-5555-6666", "1반"],
    &["정다솔", "010-7777-8888", "2반"],
];

fn lines_with(j: &Json, rule: &str) -> BTreeSet<usize> {
    let rule = format!("mailmerge/{rule}");
    let has = |m: &Json| arr(m, "notes").iter().any(|n| get(n, "rule") == rule);
    arr(j, "messages").iter().filter(|m| has(m)).filter_map(|m| m.get("line").and_then(Json::as_usize)).collect()
}

#[test]
fn rows_a_filter_hides_are_pointed_out() {
    let (j, _) = report("명단.xlsx", &workbook(CLASS, &[3, 5]), r#"{"template":"{이름}님"}"#);
    assert_eq!(arr(&j, "messages").len(), 4);
    let (severity, message) = finding(&j, "hidden-row").expect("hidden rows are not pointed out");
    assert_eq!(severity, "high");
    assert!(message.contains("2명") && message.contains("3, 5행"), "{message}");
    assert_eq!(lines_with(&j, "hidden-row"), BTreeSet::from([3, 5]));
    let (j, _) = report("명단.xlsx", &workbook(CLASS, &[]), r#"{"template":"{이름}님"}"#);
    assert_eq!(findings(&j), []);
}

#[test]
fn cells_a_spreadsheet_would_run_are_guarded_in_csv() {
    let list = "이름,휴대폰,메모\n김민수,010-1111-2222,=1+1\n이서연,010-3333-4444,\"=HYPERLINK(\"\"http://x.example\"\",\"\"눌러요\"\")\"\n\
                박지호,010-5555-6666,-5\n정다솔,010-7777-8888,@SUM(1)\n최하늘,010-9999-0000,-\n한가람,010-1234-5678,+82 10-1234-5678\n";
    let (j, data) = csv(list, r#"{"template":"{메모}","target":"csv"}"#);
    let table = mailmerge::csv::parse(std::str::from_utf8(&data[3..]).unwrap(), b',');
    let (text, memo) = (table.rows[0].iter().position(|h| h == "문구").unwrap(), table.rows[0].len() - 1);
    let got: Vec<&str> = table.rows[1..].iter().map(|r| r[memo].as_str()).collect();
    assert_eq!(
        got,
        ["'=1+1", "'=HYPERLINK(\"http://x.example\",\"눌러요\")", "-5", "'@SUM(1)", "-", "'+82 10-1234-5678"]
    );
    assert!(table.rows[1..].iter().all(|r| r[text] == r[memo]), "the message is a cell like any other");
    // said, since the mark goes out with a message uploaded from the CSV
    assert_eq!(j.get("output").and_then(|o| o.get("guarded")).and_then(Json::as_usize), Some(8));
    // text cells of the .xlsx are never run
    let (j, data) = csv(list, r#"{"template":"{메모}","target":"xlsx"}"#);
    let back = read::read("x.xlsx", &data).unwrap();
    assert_eq!(back.sheets[0].grid[1].last().map(String::as_str), Some("=1+1"));
    assert_eq!(j.get("output").and_then(|o| o.get("guarded")).and_then(Json::as_usize), Some(0));
}
