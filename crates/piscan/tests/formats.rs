//! Files built here part by part, for what other programs write and the cases folder does
//! not hold: how a number is stored, where its column is named, what a file holds beside
//! its text. The numbers are made up (the check digit is computed).

use piscan::{FileReport, Kind, Settings, Status, scan_file};

/// The registration number that starts with these 12 digits, `900101-1234568`.
fn rrn(d12: &str) -> String {
    let d: Vec<u8> = d12.bytes().map(|c| c - b'0').collect();
    for c in 0..10 {
        let mut x = [c; 13];
        x[..12].copy_from_slice(&d);
        if kpii::rrn_check_ok(&x, false) {
            return format!("{}-{}{c}", &d12[..6], &d12[6..]);
        }
    }
    unreachable!()
}

/// The same number without the hyphen.
fn bare(d12: &str) -> String {
    rrn(d12).replace('-', "")
}

fn scan(name: &str, bytes: &[u8]) -> FileReport {
    scan_file(name, bytes, &Settings { year: 2026, ..Settings::default() })
}

/// Distinct resident registration numbers: sure, to check.
fn rrns(r: &FileReport) -> (usize, usize) {
    r.kind_counts(Kind::Rrn)
}

fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    for (name, data) in parts {
        z.add_file(name.as_bytes(), data, &zipkit::write::FileOptions::default()).unwrap();
    }
    z.finish(b"")
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// A workbook of one sheet, `명단`. `rows` hold `<c>` elements; `s="1"` is the first of `formats`.
/// `more` are further parts of the package.
fn xlsx(formats: &[&str], rows: &[&str], more: &[(&str, &[u8])]) -> Vec<u8> {
    let fmts: String = formats
        .iter()
        .enumerate()
        .map(|(i, f)| format!(r#"<numFmt numFmtId="{}" formatCode="{f}"/>"#, 200 + i))
        .collect();
    let xfs: String = (0..formats.len()).map(|i| format!(r#"<xf numFmtId="{}"/>"#, 200 + i)).collect();
    let styles = format!(
        r#"<styleSheet xmlns="{MAIN}"><numFmts>{fmts}</numFmts><cellXfs><xf numFmtId="0"/>{xfs}</cellXfs></styleSheet>"#
    );
    let body: String = rows.iter().map(|r| format!("<row>{r}</row>")).collect();
    let sheet = format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{body}</sheetData></worksheet>"#);
    let book = format!(
        r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="명단" sheetId="1" r:id="r1"/></sheets></workbook>"#
    );
    let rels = format!(
        r#"<Relationships xmlns="{PKG}"><Relationship Id="r1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="r2" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#
    );
    let mut parts: Vec<(&str, &[u8])> = vec![
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/styles.xml", styles.as_bytes()),
        ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
    ];
    parts.extend_from_slice(more);
    zip(&parts)
}

/// Text cells.
fn text(cells: &[&str]) -> String {
    cells.iter().map(|c| format!(r#"<c t="inlineStr"><is><t xml:space="preserve">{c}</t></is></c>"#)).collect()
}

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
