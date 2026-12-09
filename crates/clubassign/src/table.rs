//! Reading a table: an Excel file (.xlsx), a CSV/TSV file in any Korean encoding, a range
//! pasted from a spreadsheet (tab-separated), or one entry per line. The result is rows of
//! cell text as Excel shows it; [`crate::survey`] finds the columns. [`read_sheets`] reads every
//! sheet of a workbook (the result file handed back for checking).

/// A table as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Rows of cells, blank rows left out.
    pub rows: Vec<Vec<String>>,
    /// `xlsx`, `csv`, `tsv` or `lines`.
    pub format: &'static str,
    /// Sheet read (xlsx).
    pub sheet: String,
    /// Text encoding (text files).
    pub encoding: &'static str,
    /// Notes for the reader.
    pub warnings: Vec<String>,
}

const MAX_INPUT: usize = 16 << 20;
/// Most rows kept from one table.
pub const MAX_ROWS: usize = 20_000;

/// Read a table from file bytes (or pasted text as UTF-8).
pub fn read(bytes: &[u8]) -> Result<Table, String> {
    if bytes.len() > MAX_INPUT {
        return Err("파일이 너무 커요 (16 MB까지)".into());
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("옛 엑셀 파일(.xls)이나 암호가 걸린 엑셀 파일은 아직 읽지 못해요. 엑셀에서 '다른 이름으로 저장'으로 .xlsx나 CSV를 만들거나, 표를 복사해 붙여넣어 주세요".into());
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let (rows, sheet, warnings) = read_xlsx(bytes)?;
        return Ok(Table { rows, format: "xlsx", sheet, encoding: "", warnings });
    }
    let (text, encoding) = decode(bytes);
    let (rows, format) = split_table(&text);
    let mut warnings = Vec::new();
    if rows.len() >= MAX_ROWS {
        warnings.push(format!("앞의 {MAX_ROWS}줄만 읽었어요"));
    }
    Ok(Table { rows, format, sheet: String::new(), encoding, warnings })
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

fn open_xlsx(bytes: &[u8]) -> Result<xlsxread::Workbook, String> {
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
    xlsxread::Workbook::open(&get).map_err(|_| bad())
}

/// Every visible sheet of an `.xlsx` with content: (name, rows of cell text, blank rows left
/// out, at most [`MAX_ROWS`]).
pub fn read_sheets(bytes: &[u8]) -> Result<Vec<(String, Vec<Vec<String>>)>, String> {
    if bytes.len() > MAX_INPUT {
        return Err("파일이 너무 커요 (16 MB까지)".into());
    }
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err("엑셀 통합 문서(.xlsx)가 아니에요".into());
    }
    let wb = open_xlsx(bytes)?;
    let mut out = Vec::new();
    for info in wb.sheets() {
        if info.state != xlsxread::SheetState::Visible {
            continue;
        }
        let t = wb.read(info.index).map_err(|_| format!("'{}' 시트를 읽지 못했어요", info.name))?;
        let mut rows: Vec<Vec<String>> = t
            .rows
            .into_iter()
            .map(|r| r.into_iter().map(|c| c.display.trim().to_string()).collect::<Vec<_>>())
            .filter(|r: &Vec<String>| r.iter().any(|c| !c.is_empty()))
            .collect();
        rows.truncate(MAX_ROWS);
        if !rows.is_empty() {
            out.push((info.name.clone(), rows));
        }
    }
    Ok(out)
}

fn read_xlsx(bytes: &[u8]) -> Result<(Vec<Vec<String>>, String, Vec<String>), String> {
    let mut sheets = read_sheets(bytes)?.into_iter();
    let (sheet, mut rows) = sheets.next().ok_or("엑셀 파일에 내용이 있는 시트가 없어요")?;
    let mut warnings: Vec<String> =
        sheets.map(|(name, _)| format!("시트가 여럿이라 첫 시트만 읽었어요 ('{name}'는 읽지 않음)")).collect();
    if rows.len() >= MAX_ROWS {
        rows.truncate(MAX_ROWS);
        warnings.push(format!("앞의 {MAX_ROWS}줄만 읽었어요"));
    }
    Ok((rows, sheet, warnings))
}

/// Split text into rows of cells: tab-separated (a pasted range), comma-separated with
/// quotes (CSV), or one entry per line.
pub fn split_table(text: &str) -> (Vec<Vec<String>>, &'static str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.iter().any(|l| l.contains('\t')) {
        return (tsv_rows(text), "tsv");
    }
    let commas = lines.iter().filter(|l| l.contains(',')).count();
    if commas > 0 && commas * 2 >= lines.len() {
        return (csv_rows(text, ','), "csv");
    }
    (lines.iter().take(MAX_ROWS).map(|l| vec![l.trim().to_string()]).collect(), "lines")
}

fn tsv_rows(text: &str) -> Vec<Vec<String>> {
    // a range copied from Excel quotes cells that hold tabs, quotes or line breaks
    csv_rows(text, '\t')
}

fn csv_rows(text: &str, sep: char) -> Vec<Vec<String>> {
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
                if rows.len() >= MAX_ROWS {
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

/// A heading compared loosely: no spaces, lower case.
pub fn heading(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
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

/// A cell of a row, or "".
pub fn cell(row: &[String], c: Option<usize>) -> &str {
    c.and_then(|c| row.get(c)).map_or("", |s| s.as_str())
}

/// A whole number in a cell (`3`, `3.0`, `3명`, ` 3 `), if it holds one.
pub fn count(s: &str) -> Option<u32> {
    let t = s.trim().trim_end_matches(['명', '건', '개', '회']).trim();
    if let Ok(n) = t.parse::<u32>() {
        return Some(n);
    }
    let f: f64 = t.parse().ok()?;
    (f >= 0.0 && f.fract() == 0.0 && f < 1e9).then_some(f as u32)
}
