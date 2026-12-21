//! Reading a table: an Excel workbook (.xlsx), an old Excel file (.xls: Excel 97-2003, an
//! HTML table or Excel 2003 XML saved with that name, as school and government systems hand
//! them out), a CSV/TSV file in any Korean encoding, or a range pasted from a spreadsheet.
//! The result is rows of cell text as Excel shows it; [`crate::import`] finds the columns.

/// A table as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Rows of cells, blank rows left out.
    pub rows: Vec<Vec<String>>,
    /// `xlsx`, `xls`, `csv`, `tsv` or `lines`.
    pub format: &'static str,
    /// Sheet read (workbooks).
    pub sheet: String,
    /// Text encoding (text files).
    pub encoding: &'static str,
    /// Notes for the reader.
    pub warnings: Vec<String>,
}

const MAX_INPUT: usize = 16 << 20;
/// Most rows kept from one table.
pub const MAX_ROWS: usize = 50_000;

/// Read a table from file bytes (or pasted text as UTF-8).
pub fn read(bytes: &[u8]) -> Result<Table, String> {
    if bytes.len() > MAX_INPUT {
        return Err("파일이 너무 커요 (16 MB까지)".into());
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let sheets = xlsx_sheets(bytes)?;
        return Ok(first_sheet(sheets, "xlsx"));
    }
    match xlslegacy::detect(bytes) {
        xlslegacy::Kind::Cfb | xlslegacy::Kind::Biff | xlslegacy::Kind::Xml2003 | xlslegacy::Kind::Html => {
            let sheets = xls_sheets(bytes)?;
            return Ok(first_sheet(sheets, "xls"));
        }
        _ => {}
    }
    let (text, encoding) = decode(bytes);
    let (mut rows, format) = split_table(&text);
    let mut warnings = Vec::new();
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        warnings.push(format!("앞의 {MAX_ROWS}줄만 읽었어요"));
    }
    Ok(Table { rows, format, sheet: String::new(), encoding, warnings })
}

fn first_sheet(sheets: Vec<Sheet>, format: &'static str) -> Table {
    let mut it = sheets.into_iter();
    let Some((sheet, mut rows)) = it.next() else {
        return Table { format, warnings: vec!["내용이 있는 시트가 없어요".into()], ..Table::default() };
    };
    let mut warnings: Vec<String> =
        it.map(|(name, _)| format!("시트가 여럿이라 첫 시트만 읽었어요 ('{name}' 시트는 읽지 않음)")).collect();
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        warnings.push(format!("앞의 {MAX_ROWS}줄만 읽었어요"));
    }
    Table { rows, format, sheet, encoding: "", warnings }
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return (s.strip_prefix('\u{feff}').unwrap_or(s).to_string(), "utf-8");
        }
    }
    let d = hanenc::detect(bytes);
    let t = hanenc::decode_as(bytes, d.encoding).text;
    (t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t), d.encoding.name())
}

fn keep(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.into_iter()
        .map(|r| r.into_iter().map(|c| c.trim().to_string()).collect::<Vec<_>>())
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .take(MAX_ROWS + 1)
        .collect()
}

/// A sheet's name and rows.
pub type Sheet = (String, Vec<Vec<String>>);

/// Every visible sheet of an `.xlsx` with content.
pub fn xlsx_sheets(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let bad = || "엑셀 파일을 열지 못했어요 (손상되었거나 암호가 걸린 파일일 수 있어요)".to_string();
    let ar = zipkit::read::Archive::open(bytes).map_err(|_| bad())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let name = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        if !(name.ends_with(".xml") || name.ends_with(".rels")) || name.starts_with("xl/media/") {
            continue;
        }
        let data = ar.extract(bytes, e, (128usize << 20).saturating_sub(total)).map_err(|_| bad())?;
        total += data.len();
        parts.push((name, data));
    }
    let get = |n: &str| parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_slice());
    if get("xl/workbook.xml").is_none() {
        return Err("엑셀 통합 문서(.xlsx)가 아닌 압축 파일이에요".into());
    }
    let wb = xlsxread::Workbook::open(&get).map_err(|_| bad())?;
    let mut out = Vec::new();
    for info in wb.sheets() {
        if info.state != xlsxread::SheetState::Visible {
            continue;
        }
        let t = wb.read(info.index).map_err(|_| format!("'{}' 시트를 읽지 못했어요", info.name))?;
        let rows = keep(t.rows.into_iter().map(|r| r.into_iter().map(|c| c.display).collect()).collect());
        if !rows.is_empty() {
            out.push((info.name.clone(), rows));
        }
    }
    Ok(out)
}

/// Every visible sheet of an old `.xls` (any of the three kinds) with content.
pub fn xls_sheets(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let wb = xlslegacy::open(bytes).map_err(|e| match e {
        xlslegacy::Error::Encrypted(_) => {
            "암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 풀고 저장한 뒤 다시 넣어 주세요".to_string()
        }
        _ => "옛 엑셀 파일(.xls)을 열지 못했어요. 엑셀에서 '다른 이름으로 저장'으로 .xlsx를 만들어 넣어 주세요"
            .to_string(),
    })?;
    let mut out = Vec::new();
    for info in wb.sheets() {
        if info.state != xlslegacy::SheetState::Visible {
            continue;
        }
        let t = wb.read(info.index).map_err(|_| format!("'{}' 시트를 읽지 못했어요", info.name))?;
        let rows = keep(t.rows.into_iter().map(|r| r.into_iter().map(|c| c.display).collect()).collect());
        if !rows.is_empty() {
            out.push((info.name.clone(), rows));
        }
    }
    Ok(out)
}

/// Split text into rows of cells: tab-separated (a pasted range), comma-separated with
/// quotes (CSV), or one entry per line.
pub fn split_table(text: &str) -> (Vec<Vec<String>>, &'static str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.iter().any(|l| l.contains('\t')) {
        return (rows(text, '\t'), "tsv");
    }
    let commas = lines.iter().filter(|l| l.contains(',')).count();
    if commas > 0 && commas * 2 >= lines.len() {
        return (rows(text, ','), "csv");
    }
    (lines.iter().take(MAX_ROWS + 1).map(|l| vec![l.trim().to_string()]).collect(), "lines")
}

/// Rows of a CSV (or a range copied from Excel, which quotes cells holding the separator,
/// quotes or line breaks).
fn rows(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            c if c == sep => row.push(std::mem::take(&mut cell).trim().to_string()),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell).trim().to_string());
                if row.iter().any(|c| !c.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                if rows.len() > MAX_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    row.push(cell.trim().to_string());
    if row.iter().any(|c| !c.is_empty()) {
        rows.push(row);
    }
    rows
}

/// Cell text compared loosely: spaces trimmed and runs of spaces made one, full-width
/// spaces and no-break spaces counted as spaces.
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.trim().chars() {
        if c.is_whitespace() || c == '\u{3000}' || c == '\u{a0}' {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// A name compared loosely: no spaces at all, lower case ("사회와 문화" = "사회와문화").
pub fn key(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && *c != '\u{3000}' && *c != '\u{a0}').collect::<String>().to_lowercase()
}

/// Excel's column letters for index `c` (0 = A).
pub fn col_letter(c: usize) -> String {
    let mut n = c + 1;
    let mut s = Vec::new();
    while n > 0 {
        let r = (n - 1) % 26;
        s.push(b'A' + r as u8);
        n = (n - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}
