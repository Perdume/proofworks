//! Reading an address list as people have it: an Excel workbook (.xlsx), an old Excel file
//! (.xls: the binary 97-2003 format, an HTML table or Excel 2003 XML saved with that name, as
//! school and office systems hand them out), a CSV or text file in any Korean encoding, or
//! rows pasted from a spreadsheet (tab-separated).
//!
//! The result keeps each row's number as the spreadsheet shows it, so a note can say
//! "7행" and the person finds the row.

use crate::hidden;

/// The input as read, before columns are chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// `xlsx`, `xls`, `csv`, `tsv` or `lines`.
    pub format: &'static str,
    /// Sheet names (workbooks) and the index read.
    pub sheets: Vec<String>,
    pub sheet: usize,
    /// Text encoding found (`utf-8`, `cp949`, `utf-16le`, `utf-16be`), empty for workbooks.
    pub encoding: &'static str,
    /// Rows with something in them: (row number as the spreadsheet shows it, from 1; the
    /// text each cell shows, trimmed).
    pub rows: Vec<(usize, Vec<String>)>,
    /// Columns with somebody else's details, by a row above the headings (`보내는 분`).
    pub others: Vec<usize>,
    /// Rows past [`MAX_ROWS`], not read.
    pub cut: usize,
    /// The numbers of rows a workbook does not show (left out by a filter, or hidden).
    pub hidden: Vec<usize>,
}

impl Table {
    /// Take row `n`, if there is something in it.
    fn push(&mut self, n: usize, cells: Vec<String>) {
        if cells.iter().all(|c| c.is_empty()) {
            return;
        }
        if self.rows.len() < MAX_ROWS {
            self.rows.push((n, cells));
        } else {
            self.cut += 1;
        }
    }
}

/// Biggest input read (bytes).
pub const MAX_INPUT: usize = 64 << 20;
/// Most rows read from one list.
pub const MAX_ROWS: usize = 20_000;

/// Open `bytes` (a file named `name`, or pasted text as UTF-8) as a table; `sheet` picks a
/// sheet of a workbook (default: the first shown sheet with something in it).
pub fn open(bytes: &[u8], name: &str, sheet: Option<usize>) -> Result<Table, String> {
    if bytes.len() > MAX_INPUT {
        return Err(String::from("파일이 너무 커요 (64 MB까지 읽어요)"));
    }
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Err(String::from("내용이 없어요. 주소 목록 파일을 넣거나 엑셀에서 복사한 칸을 붙여 넣어 주세요"));
    }
    let lower = name.to_ascii_lowercase();
    if bytes.starts_with(b"%PDF") || bytes.starts_with(&[0x89, b'P', b'N', b'G']) || bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(String::from("주소 목록 파일이 아니에요. 엑셀(.xlsx, .xls), CSV, 텍스트 파일을 넣어 주세요"));
    }
    if lower.ends_with(".hwp") || lower.ends_with(".hwpx") || lower.ends_with(".docx") || lower.ends_with(".doc") {
        return Err(String::from("문서 파일은 읽지 못해요. 주소 표를 엑셀로 옮기거나, 표를 복사해 붙여 넣어 주세요"));
    }
    let textual = lower.ends_with(".csv") || lower.ends_with(".txt") || lower.ends_with(".tsv");
    match xlslegacy::detect(bytes) {
        xlslegacy::Kind::Zip => open_xlsx(bytes, sheet),
        xlslegacy::Kind::Cfb | xlslegacy::Kind::Biff | xlslegacy::Kind::Xml2003 => open_xls(bytes, sheet),
        xlslegacy::Kind::Html if !textual => open_xls(bytes, sheet),
        _ => Ok(open_text(bytes, &lower)),
    }
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    if let Ok(s) = core::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return (s.strip_prefix('\u{feff}').unwrap_or(s).to_string(), "utf-8");
        }
    }
    let d = hanenc::detect(bytes);
    let name = match d.encoding {
        hanenc::Encoding::Cp949 => "cp949",
        hanenc::Encoding::Utf16Le => "utf-16le",
        hanenc::Encoding::Utf16Be => "utf-16be",
        _ => "utf-8",
    };
    let t = hanenc::decode_as(bytes, d.encoding).text;
    (t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t), name)
}

fn open_text(bytes: &[u8], lower: &str) -> Table {
    let (text, encoding) = decode(bytes);
    let mut t = Table { encoding, ..Table::default() };
    // a .csv may hold a tab in a cell: its first line with either tells
    let tabs = |l: &str| l.matches('\t').count() > l.matches(',').count();
    let tabbed = if lower.ends_with(".csv") { text.lines().find(|l| l.contains(['\t', ','])).is_some_and(tabs) } else { text.contains('\t') };
    if tabbed || lower.ends_with(".tsv") {
        t.format = "tsv";
        for (i, cells) in copied_rows(&text).into_iter().enumerate() {
            t.push(i + 1, cells);
        }
        return t;
    }
    let commas = text.lines().filter(|l| !l.trim().is_empty()).take(20).filter(|l| l.contains(',')).count();
    let lines = text.lines().filter(|l| !l.trim().is_empty()).take(20).count();
    if lower.ends_with(".csv") || (lines > 0 && commas * 2 > lines && !lower.ends_with(".txt")) {
        t.format = "csv";
        // a record is one row of the spreadsheet, however many lines its cells have
        for (i, r) in csvguard::parse(text.as_bytes()).rows().iter().enumerate() {
            t.push(i + 1, r.iter().map(|f| String::from_utf8_lossy(f).trim().to_string()).collect());
        }
        return t;
    }
    t.format = "lines";
    for (i, line) in text.lines().enumerate() {
        t.push(i + 1, vec![line.trim().to_string()]);
    }
    t
}

/// The rows of cells copied from a spreadsheet: tabs between cells, and quotes around a cell
/// with a line break, a tab or a quote in it.
fn copied_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![Vec::new()];
    let mut rest = text;
    loop {
        let (cell, after) = quoted(rest).unwrap_or_else(|| {
            let (cell, after) = rest.split_at(rest.find(['\t', '\n']).unwrap_or(rest.len()));
            (cell.to_string(), after)
        });
        if let Some(row) = rows.last_mut() {
            row.push(cell.trim().to_string());
        }
        if let Some(r) = after.strip_prefix('\t') {
            rest = r;
        } else if let Some(r) = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')) {
            rows.push(Vec::new());
            rest = r;
        } else {
            return rows;
        }
    }
}

/// A cell in quotes at the start of `text`, and what follows it. `None`: a quote that does
/// not close at the end of a cell is a character like any other (`"한빛" 상사`).
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut rest = text.strip_prefix('"')?;
    let mut cell = String::new();
    loop {
        let (part, after) = rest.split_once('"')?;
        cell.push_str(part);
        match after.strip_prefix('"') {
            Some(r) => {
                cell.push('"');
                rest = r;
            }
            None => return (after.is_empty() || after.starts_with(['\t', '\n']) || after.starts_with("\r\n")).then_some((cell, after)),
        }
    }
}

/// The sheet to read (`sheet`, or the first shown one with something in it) and its table.
fn pick(sheets: &[(String, bool)], sheet: Option<usize>, mut grid: impl FnMut(usize) -> Result<Table, String>) -> Result<(usize, Table), String> {
    if sheets.is_empty() {
        return Err(String::from("엑셀 파일에 시트가 없어요"));
    }
    if let Some(i) = sheet {
        if i < sheets.len() {
            return Ok((i, grid(i)?));
        }
    }
    let mut first_shown = None;
    for (i, (_, shown)) in sheets.iter().enumerate() {
        if !*shown {
            continue;
        }
        let t = grid(i)?;
        if !t.rows.is_empty() {
            return Ok((i, t));
        }
        first_shown.get_or_insert(i);
    }
    match first_shown {
        Some(i) => Ok((i, Table::default())),
        None => Err(String::from("엑셀 파일에 보이는 시트가 없어요")),
    }
}

fn cells<'a>(rows: impl Iterator<Item = &'a str>) -> Vec<String> {
    rows.map(|s| s.trim().to_string()).collect()
}

fn open_xlsx(bytes: &[u8], sheet: Option<usize>) -> Result<Table, String> {
    let bad = |why: &str| format!("엑셀 파일을 열지 못했어요 ({why}). 손상된 파일일 수 있어요");
    let lim = zipkit::read::Limits { max_entries: 10_000, max_central_dir: 16 << 20 };
    let ar = zipkit::read::Archive::open_with(bytes, &lim).map_err(|e| bad(&e.to_string()))?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    let mut workbook = false;
    for e in &ar.entries {
        let name = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        workbook |= name == "xl/workbook.xml";
        let wanted = name == "_rels/.rels"
            || name == "xl/workbook.xml"
            || name == "xl/_rels/workbook.xml.rels"
            || name == "xl/sharedStrings.xml"
            || name == "xl/styles.xml"
            || (name.starts_with("xl/worksheets/") && name.ends_with(".xml"));
        if !wanted || e.is_dir() {
            continue;
        }
        let data = ar.extract(bytes, e, 256 << 20).map_err(|e| bad(&e.to_string()))?;
        total += data.len();
        if total > 512 << 20 {
            return Err(String::from("엑셀 파일이 너무 커요 (풀면 512 MB 넘음)"));
        }
        parts.push((name, data));
    }
    if !workbook {
        return Err(String::from("압축 파일이지만 엑셀 파일이 아니에요. 엑셀(.xlsx, .xls), CSV 파일을 넣어 주세요"));
    }
    let get = |n: &str| parts.iter().find(|(p, _)| p == n).map(|(_, d)| d.as_slice());
    let wb = xlsxread::Workbook::open(&get).map_err(|e| bad(&e.to_string()))?;
    let infos: Vec<(String, bool)> =
        wb.sheets().iter().map(|s| (s.name.clone(), s.state == xlsxread::SheetState::Visible)).collect();
    let (sheet, t) = pick(&infos, sheet, |i| {
        let mut t = Table::default();
        for (r, row) in wb.read(i).map_err(|e| bad(&e.to_string()))?.rows.iter().enumerate() {
            t.push(r + 1, cells(row.iter().map(|c| c.display.as_str())));
        }
        t.hidden = wb.sheet_part(i).and_then(get).map(hidden::xlsx).unwrap_or_default().iter().map(|r| r + 1).collect();
        Ok(t)
    })?;
    Ok(Table { format: "xlsx", sheets: infos.into_iter().map(|s| s.0).collect(), sheet, ..t })
}

fn open_xls(bytes: &[u8], sheet: Option<usize>) -> Result<Table, String> {
    let wb = xlslegacy::open(bytes).map_err(|e| match e {
        xlslegacy::Error::Encrypted(_) => {
            String::from("암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 풀고 저장한 뒤 다시 넣어 주세요")
        }
        e => format!("옛 엑셀 파일(.xls)을 열지 못했어요 ({e}). 엑셀에서 .xlsx로 저장해 넣어 보세요"),
    })?;
    let infos: Vec<(String, bool)> =
        wb.sheets().iter().map(|s| (s.name.clone(), s.state == xlslegacy::SheetState::Visible)).collect();
    let (sheet, t) = pick(&infos, sheet, |i| {
        let mut t = Table::default();
        for (r, row) in wb.read(i).map_err(|e| format!("옛 엑셀 파일(.xls)의 시트를 읽지 못했어요 ({e})"))?.rows.iter().enumerate() {
            t.push(r + 1, cells(row.iter().map(|c| c.display.as_str())));
        }
        t.hidden = hidden::xls(bytes, i).iter().map(|r| r + 1).collect();
        Ok(t)
    })?;
    Ok(Table { format: "xls", sheets: infos.into_iter().map(|s| s.0).collect(), sheet, ..t })
}
