//! Files built part by part, for what other programs write and the cases folder does not
//! hold. The numbers are made up (the check digit is computed).

use piscan::{FileReport, Kind, Settings, scan_file};

/// The registration number that starts with these 12 digits, `900101-1234568`.
pub fn rrn(d12: &str) -> String {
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
pub fn bare(d12: &str) -> String {
    rrn(d12).replace('-', "")
}

pub fn scan(name: &str, bytes: &[u8]) -> FileReport {
    scan_file(name, bytes, &Settings { year: 2026, ..Settings::default() })
}

/// Distinct resident registration numbers: sure, to check.
pub fn rrns(r: &FileReport) -> (usize, usize) {
    r.kind_counts(Kind::Rrn)
}

/// A picture of one pixel.
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\x3a\x7e\x9b\x55\0\0\0\nIDAT\x78\x9c\x63\x60\0\0\0\x02\0\x01\x48\xaf\xa4\x71\0\0\0\0IEND\xae\x42\x60\x82";

pub fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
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
pub fn xlsx(formats: &[&str], rows: &[&str], more: &[(&str, &[u8])]) -> Vec<u8> {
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
    // a part given again replaces the plain one
    parts.retain(|p| more.iter().all(|m| m.0 != p.0));
    parts.extend_from_slice(more);
    zip(&parts)
}

/// Text cells.
pub fn text(cells: &[&str]) -> String {
    cells.iter().map(|c| format!(r#"<c t="inlineStr"><is><t xml:space="preserve">{c}</t></is></c>"#)).collect()
}

/// A workbook of text cells.
pub fn sheet<R: AsRef<[S]>, S: AsRef<str>>(rows: &[R]) -> Vec<u8> {
    let rows: Vec<String> =
        rows.iter().map(|r| text(&r.as_ref().iter().map(AsRef::as_ref).collect::<Vec<_>>())).collect();
    xlsx(&[], &rows.iter().map(String::as_str).collect::<Vec<_>>(), &[])
}

/// The same rows as comma-separated text.
pub fn csv<R: AsRef<[S]>, S: AsRef<str>>(rows: &[R]) -> Vec<u8> {
    let quote = |c: &S| {
        let c = c.as_ref();
        if c.contains([',', '\n', '"']) { format!("\"{c}\"") } else { c.to_string() }
    };
    let lines: Vec<String> = rows.iter().map(|r| r.as_ref().iter().map(quote).collect::<Vec<_>>().join(",")).collect();
    (lines.join("\n") + "\n").into_bytes()
}

/// A Word document with one paragraph per line of `lines`, and `more` parts.
pub fn docx(lines: &str, more: &[(&str, &[u8])]) -> Vec<u8> {
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let body: String = lines.lines().map(|l| format!("<w:p><w:r><w:t>{l}</w:t></w:r></w:p>")).collect();
    let doc = format!(r#"<w:document xmlns:w="{w}"><w:body>{body}</w:body></w:document>"#);
    let rels = format!(
        r#"<Relationships xmlns="{PKG}"><Relationship Id="r1" Type="{REL}/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    let mut parts: Vec<(&str, &[u8])> = vec![("_rels/.rels", rels.as_bytes()), ("word/document.xml", doc.as_bytes())];
    parts.extend_from_slice(more);
    zip(&parts)
}
