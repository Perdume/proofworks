//! Reading a statement or roster file into sheets of cells: `.xlsx` (`xlsxread`), the three
//! kinds of old `.xls` banks hand out (`xlslegacy`: BIFF8, HTML in `euc-kr` or UTF-8, Excel
//! 2003 XML), and text tables (CSV or TSV in UTF-8, CP949 or UTF-16; `hanenc`, `csvguard`).

use crate::Error;

/// Largest input file.
pub const MAX_BYTES: usize = 64 << 20;
/// Most cells read from one file (all sheets).
pub const MAX_CELLS: usize = 4_000_000;

/// What kind of file a table came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Excel workbook (`.xlsx`).
    Xlsx,
    /// Excel 97-2003 or 5.0/95 binary workbook.
    Xls,
    /// An HTML table saved with an `.xls` name.
    Html,
    /// Excel 2003 XML.
    Xml2003,
    /// Comma-separated text.
    Csv,
    /// Tab-separated text (also pasted text).
    Tsv,
}

impl Kind {
    /// `xlsx`, `xls`, `html`, `xml2003`, `csv`, `tsv`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Xlsx => "xlsx",
            Kind::Xls => "xls",
            Kind::Html => "html",
            Kind::Xml2003 => "xml2003",
            Kind::Csv => "csv",
            Kind::Tsv => "tsv",
        }
    }
}

/// One cell: the text it shows, and its number or date when the file says so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// The text as shown (number formats applied), trimmed.
    pub text: String,
    /// A number cell's value.
    pub num: Option<f64>,
    /// A date cell: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS`.
    pub date: Option<String>,
    /// Part of the cell right above, which is merged down to here.
    pub above: bool,
}

impl Cell {
    /// A text cell.
    pub fn text(s: &str) -> Cell {
        Cell { text: String::from(s.trim()), ..Cell::default() }
    }
}

/// A sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// Tab name (`Sheet1` for text files).
    pub name: String,
    /// Hidden in Excel.
    pub hidden: bool,
    /// Rows from the first (row 1 is `rows[0]`).
    pub rows: Vec<Vec<Cell>>,
}

/// A whole file.
#[derive(Clone, Debug, PartialEq)]
pub struct Book {
    /// What it was.
    pub kind: Kind,
    /// Text encoding found, for text and HTML files (`utf-8`, `cp949`, `utf-16le`, ...).
    pub encoding: Option<&'static str>,
    /// Day numbers count from 1904 (Excel for Mac of old), not from 1900.
    pub date1904: bool,
    /// Sheets in tab order.
    pub sheets: Vec<Sheet>,
}

fn err(code: &'static str, message: &str) -> Error {
    Error::new(code, message)
}

/// Read a file of any kind this tool takes.
pub fn open(bytes: &[u8]) -> Result<Book, Error> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Err(err("empty", "파일이 비어 있어요."));
    }
    if bytes.len() > MAX_BYTES {
        return Err(err("too_big", "파일이 너무 커요(64MB 넘음)."));
    }
    let kind = xlslegacy::detect(bytes);
    match kind {
        xlslegacy::Kind::Zip => open_xlsx(bytes),
        xlslegacy::Kind::Cfb | xlslegacy::Kind::Biff | xlslegacy::Kind::Html | xlslegacy::Kind::Xml2003 => {
            open_legacy(bytes, kind)
        }
        _ => open_text(bytes),
    }
}

fn from_xlsx_cell(c: xlsxread::Cell) -> Cell {
    let text = String::from(c.display.trim());
    match c.value {
        xlsxread::Value::Num(n, _) => Cell { text, num: Some(n), ..Cell::default() },
        xlsxread::Value::Date { serial, iso } => Cell { text, num: Some(serial), date: Some(iso), above: false },
        _ => Cell { text, ..Cell::default() },
    }
}

fn from_legacy_cell(c: xlslegacy::Cell) -> Cell {
    let text = String::from(c.display.trim());
    match c.value {
        xlslegacy::Value::Num(n, _) => Cell { text, num: Some(n), ..Cell::default() },
        xlslegacy::Value::Date { serial, iso } => Cell { text, num: Some(serial), date: Some(iso), above: false },
        _ => Cell { text, ..Cell::default() },
    }
}

/// Copy the top cell of every range merged over several rows into the empty cells below it
/// (a class or group column merged over its members), and mark what belongs to the cell above.
/// Another value left inside a range stays. Ranges within one row (titles) stay.
fn fill_merged(rows: &mut [Vec<Cell>], merged: &[(usize, usize, usize, usize)]) {
    for &(r0, c0, r1, c1) in merged {
        if r1 <= r0 || r0 >= rows.len() {
            continue;
        }
        let Some(top) = rows[r0].get(c0).cloned() else { continue };
        if top.text.is_empty() {
            continue;
        }
        let last = r1.min(rows.len() - 1);
        for r in r0..=last {
            if rows[r].len() <= c1 {
                rows[r].resize(c1 + 1, Cell::default());
            }
            let (up, row) = rows.split_at_mut(r);
            for (c, cell) in row[0].iter_mut().enumerate().take(c1 + 1).skip(c0) {
                if !cell.text.is_empty() && cell.text != top.text {
                    continue;
                }
                let above = r > r0 && up[r - 1][c].text == top.text && (r - 1 == r0 || up[r - 1][c].above);
                *cell = Cell { above, ..top.clone() };
            }
        }
    }
}

fn open_xlsx(bytes: &[u8]) -> Result<Book, Error> {
    let bad = |e: &dyn core::fmt::Display| {
        Error::new("zip", &format!("엑셀(.xlsx) 파일을 열 수 없어요. 파일이 손상되었을 수 있어요 ({e})."))
    };
    let archive = zipkit::read::Archive::open(bytes).map_err(|e| bad(&e))?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &archive.entries {
        let name = String::from_utf8_lossy(&e.name).into_owned();
        if e.is_dir() || !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        let data = archive.extract(bytes, e, 256 << 20).map_err(|e| bad(&e))?;
        total += data.len();
        if total > 512 << 20 {
            return Err(err("too_big", "엑셀 파일이 너무 커요(풀면 512MB 넘음)."));
        }
        parts.push((name.trim_start_matches('/').into(), data));
    }
    let get = |n: &str| parts.iter().find(|(p, _)| p == n).map(|(_, d)| d.as_slice());
    if get("xl/workbook.xml").is_none() {
        if get("word/document.xml").is_some() {
            return Err(err("not_table", "워드 문서예요. 통장 거래내역이나 명단 엑셀을 놓아 주세요."));
        }
        return Err(err("zip", "압축 파일이지만 엑셀 파일이 아니에요."));
    }
    let wb = xlsxread::Workbook::open(&get).map_err(|e| bad(&e))?;
    let mut sheets = Vec::new();
    let mut cells = 0usize;
    for (i, s) in wb.sheets().iter().enumerate() {
        let t = wb.read(i).map_err(|e| bad(&e))?;
        let merged: Vec<_> = t.merged.iter().map(|m| (m.first_row, m.first_col, m.last_row, m.last_col)).collect();
        let mut rows: Vec<Vec<Cell>> =
            t.rows.into_iter().map(|r| r.into_iter().map(from_xlsx_cell).collect()).collect();
        cells += rows.iter().map(Vec::len).sum::<usize>();
        if cells > MAX_CELLS {
            return Err(err("too_big", "칸이 너무 많아요(400만 칸 넘음)."));
        }
        fill_merged(&mut rows, &merged);
        sheets.push(Sheet { name: s.name.clone(), hidden: s.state != xlsxread::SheetState::Visible, rows });
    }
    if sheets.is_empty() {
        return Err(err("sheet", "엑셀 파일에 시트가 없어요."));
    }
    Ok(Book { kind: Kind::Xlsx, encoding: None, date1904: wb.date1904, sheets })
}

fn open_legacy(bytes: &[u8], kind: xlslegacy::Kind) -> Result<Book, Error> {
    let wb = match xlslegacy::open(bytes) {
        Ok(wb) => wb,
        Err(xlslegacy::Error::Encrypted(_)) => {
            return Err(err(
                "encrypted",
                "암호가 걸린 파일이에요. 엑셀에서 암호를 풀어 저장하거나, 안올림 \"파일 암호 열기\"로 푼 뒤 놓아 주세요.",
            ));
        }
        Err(xlslegacy::Error::Unsupported(what)) => {
            return Err(Error::new(
                "not_table",
                &format!("표 파일이 아니에요({what}). 은행에서 받은 엑셀·CSV 파일을 놓아 주세요."),
            ));
        }
        Err(e) => {
            return Err(Error::new("input", &format!("옛 엑셀(.xls) 파일을 읽을 수 없어요 ({e}).")));
        }
    };
    let k = match kind {
        xlslegacy::Kind::Html => Kind::Html,
        xlslegacy::Kind::Xml2003 => Kind::Xml2003,
        _ => Kind::Xls,
    };
    let encoding = match k {
        Kind::Html => Some(wb.charset.name()),
        _ => None,
    };
    let mut sheets = Vec::new();
    let mut cells = 0usize;
    for s in wb.sheets() {
        let limits = xlslegacy::Limits::default();
        let t = wb
            .read_with(s.index, &limits)
            .map_err(|e| Error::new("input", &format!("옛 엑셀(.xls) 시트를 읽을 수 없어요 ({e}).")))?;
        let merged: Vec<_> = t.merged.iter().map(|m| (m.first_row, m.first_col, m.last_row, m.last_col)).collect();
        let mut rows: Vec<Vec<Cell>> =
            t.rows.into_iter().map(|r| r.into_iter().map(from_legacy_cell).collect()).collect();
        cells += rows.iter().map(Vec::len).sum::<usize>();
        if cells > MAX_CELLS {
            return Err(err("too_big", "칸이 너무 많아요(400만 칸 넘음)."));
        }
        fill_merged(&mut rows, &merged);
        sheets.push(Sheet { name: s.name.clone(), hidden: s.state != xlslegacy::SheetState::Visible, rows });
    }
    if sheets.is_empty() {
        return Err(err("sheet", "파일에 표가 없어요."));
    }
    Ok(Book { kind: k, encoding, date1904: wb.date1904, sheets })
}

fn open_text(bytes: &[u8]) -> Result<Book, Error> {
    let det = hanenc::detect(bytes);
    let enc = match det.encoding {
        hanenc::Encoding::Ascii | hanenc::Encoding::Utf8 => "utf-8",
        hanenc::Encoding::Cp949 => "cp949",
        hanenc::Encoding::Utf16Le => "utf-16le",
        hanenc::Encoding::Utf16Be => "utf-16be",
        _ => "utf-8",
    };
    let dec = hanenc::decode_as(bytes, det.encoding);
    let text = dec.text.strip_prefix('\u{feff}').unwrap_or(&dec.text);
    let printable = text.chars().take(4096).filter(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')).count();
    if printable > 8 || dec.errors > text.chars().count() / 4 + 2 {
        return Err(err("not_table", "표 파일이 아니에요. 은행에서 받은 엑셀(.xls·.xlsx)이나 CSV 파일을 놓아 주세요."));
    }
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let tabs = text.lines().take(50).map(|l| l.matches('\t').count()).sum::<usize>();
    let commas = text.lines().take(50).map(|l| l.matches(',').count()).sum::<usize>();
    let tsv = tabs > 0 && (tabs >= commas || first.contains('\t'));
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let kind;
    if tsv || commas == 0 {
        kind = Kind::Tsv;
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            rows.push(line.split('\t').map(|f| Cell::text(&unquote(f))).collect());
        }
    } else {
        kind = Kind::Csv;
        let doc = csvguard::parse(text.as_bytes());
        for r in doc.rows() {
            rows.push(r.into_iter().map(|f| Cell::text(&String::from_utf8_lossy(&f))).collect());
        }
    }
    while rows.last().is_some_and(|r| r.iter().all(|c| c.text.is_empty())) {
        rows.pop();
    }
    if rows.iter().map(Vec::len).sum::<usize>() > MAX_CELLS {
        return Err(err("too_big", "칸이 너무 많아요(400만 칸 넘음)."));
    }
    let sheets = vec![Sheet { name: String::from("Sheet1"), hidden: false, rows }];
    Ok(Book { kind, encoding: Some(enc), date1904: false, sheets })
}

fn unquote(f: &str) -> String {
    let t = f.trim();
    match t.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(inner) if t.len() >= 2 => inner.replace("\"\"", "\""),
        _ => String::from(f),
    }
}
