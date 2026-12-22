//! Numbers as programs store them and as people type them, and the tables they stand in:
//! how the cell is written, where its column is named, which cells hold a part of it.

#[allow(dead_code)]
mod common;
use std::time::Instant;

use common::*;
use piscan::Status;

/// `9001011234568` as `9.001011234568E12`, the way Java programs and Google Sheets store it.
fn e_notation(digits: &str) -> String {
    format!("{}.{}E{}", &digits[..1], digits[1..].trim_end_matches('0'), digits.len() - 1)
}

#[test]
fn numbers_stored_as_floats() {
    let n = bare("900101123456"); // 9001011234568
    let young = bare("050101301234"); // 0501013012348: the number is 501013012348
    let short = young.trim_start_matches('0');
    // what a file may hold for the same whole number, and what Excel shows (`s`: the format)
    let stored: Vec<(String, &str)> = vec![
        (n.clone(), "0"),
        (e_notation(&n), "0"),
        (e_notation(&n).replace('E', "E+"), "0"),
        (format!("{n}.0"), "0"),
        (n.clone(), "1"),
        (e_notation(&n), "1"),
        (short.to_string(), "2"),
        (e_notation(short), "2"),
    ];
    for (v, s) in &stored {
        let row = format!(r#"{}<c s="{s}"><v>{v}</v></c>"#, text(&["김민준"]));
        for head in ["주민등록번호", "비고"] {
            let book = xlsx(&["#,##0", "000000-0000000"], &[&text(&["이름", head]), &row], &[]);
            let r = scan("명단.xlsx", &book);
            let want = if head == "비고" && *s != "2" { (0, 1) } else { (1, 0) };
            assert_eq!(rrns(&r), want, "{v} shown with format {s} under {head}: {r:?}");
        }
    }
    // a workbook saved as Excel 2003 XML
    for v in [n.clone(), e_notation(&n), format!("{n}.0")] {
        let x = format!(
            r#"<?xml version="1.0"?><?mso-application progid="Excel.Sheet"?><Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet" xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet"><Worksheet ss:Name="명단"><Table><Row><Cell><Data ss:Type="String">주민등록번호</Data></Cell></Row><Row><Cell><Data ss:Type="Number">{v}</Data></Cell></Row></Table></Worksheet></Workbook>"#
        );
        assert_eq!(rrns(&scan("명단.xls", x.as_bytes())), (1, 0), "{v} in Excel 2003 XML");
    }
    // a CSV a program wrote from a column of floats
    for v in [n.clone(), e_notation(&n), format!("{n}.0")] {
        let csv = format!("이름,주민등록번호\n김민준,{v}\n");
        assert_eq!(rrns(&scan("명단.csv", csv.as_bytes())), (1, 0), "{v} in CSV");
    }
    // not whole, or not a number of that length: left alone
    for v in ["9001011234568.5", "9.001011234568E13", "9.001011234568E-12", "NaN"] {
        let row = format!("<c><v>{v}</v></c>");
        let r = scan("표.xlsx", &xlsx(&[], &[&text(&["주민등록번호"]), &row], &[]));
        assert_eq!((r.status, r.counts()), (Status::Read, (0, 0)), "{v}: {r:?}");
    }
}

/// The rows as a workbook and as CSV.
fn both(rows: &[Vec<&str>]) -> [(&'static str, piscan::FileReport); 2] {
    [("xlsx", scan("명단.xlsx", &sheet(rows))), ("csv", scan("명단.csv", &csv(rows)))]
}

#[test]
fn titles_above_the_header() {
    // twelve digits (the sheet dropped the zero): only the column's name says what they are
    let young = bare("050101301234");
    let short = young.trim_start_matches('0');
    let second = bare("060202401234");
    let second = second.trim_start_matches('0');
    let notes: Vec<String> = (1..=14).map(|k| format!("{k}. 작성 요령을 읽고 빈칸 없이 적어 주세요")).collect();
    let titles = [
        vec![],
        vec![vec!["직원 명단"]],
        vec![vec!["2024학년도 학생 명단"]],
        vec![vec!["고객 명단", "", "2024. 3. 2."]],
        vec![vec!["주소록"], vec![""]],
        vec![vec!["작성자: 홍길동"]],
        vec![vec!["담당자", "홍길동", "연락처", "02-123-4567"]],
        vec![vec!["인적 사항", "", "연락처"]],
        vec![vec!["학생 명단", "", "작성일", "2024-03-02"], vec!["", "", "", ""]],
        notes.iter().map(|s| vec![s.as_str()]).collect(),
    ];
    for title in &titles {
        let mut rows = title.clone();
        rows.push(vec!["성명", "주민등록번호", "신청 방법"]);
        rows.push(vec!["김민준", short, "방문"]);
        // a row without a number: its words are no new header
        rows.push(vec!["이서연", "미제출", "전화"]);
        rows.push(vec!["박도윤", second, "전화"]);
        for (kind, r) in both(&rows) {
            assert_eq!(rrns(&r), (2, 0), "{title:?} in {kind}: {r:?}");
        }
    }
    // tables under one another: each column goes by the name nearest above it
    let order = bare("900101123456");
    let rows = [
        vec!["품목", "주문번호"],
        vec!["연필", &order],
        vec!["", ""],
        vec!["성명", "주민등록번호"],
        vec!["김민준", short],
        vec!["", ""],
        vec!["품목", "주문번호"],
        vec!["공책", &order],
    ];
    for (kind, r) in both(&rows) {
        assert_eq!(r.counts(), (1, 0), "{kind}: {r:?}");
    }
    // a form: the label stands to the left (issued after 2020-10: no check digit to go by)
    for rows in [
        vec![vec!["성명", "김민준", "주민등록번호", "2011053123456"]],
        vec![vec!["신청서"], vec!["성명", "김민준", "연락처", ""], vec!["주민등록번호", "", "2011053123456"]],
    ] {
        for (kind, r) in both(&rows) {
            assert_eq!(rrns(&r), (1, 0), "{rows:?} in {kind}: {r:?}");
        }
    }
}

#[test]
fn time_grows_with_the_size() {
    let numbers = |n: usize| (0..n).map(|k| rrn(&format!("9001011{k:05}")) + "\n").collect::<String>();
    let (small, big) = (numbers(10_000), numbers(40_000));
    // the fastest of three runs: other programs share the machine
    let secs = |name: &str, t: &str, n: usize| {
        let run = |_| {
            let start = Instant::now();
            assert_eq!(rrns(&scan(name, t.as_bytes())), (n, 0));
            start.elapsed().as_secs_f64()
        };
        (0..3).map(run).fold(f64::INFINITY, f64::min)
    };
    for name in ["명단.txt", "명단.csv"] {
        let (a, b) = (secs(name, &small, 10_000), secs(name, &big, 40_000));
        assert!(b < 9.0 * a, "{name}: 4 times the numbers took {:.1} times as long ({b:.2} s)", b / a);
    }
}
