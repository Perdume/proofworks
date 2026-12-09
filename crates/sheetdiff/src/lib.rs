//! 엑셀 비교 (sheetdiff): what changed between two versions of a list.
//!
//! Old and new versions of a roster, a stock list or a settlement sheet go
//! in (`.xlsx`, or CSV/TSV in any Korean encoding); out come the rows that
//! were added, the rows that were removed and the cells that changed, as a
//! JSON summary for the page, a colour-marked `.xlsx` report and a CSV.
//!
//! Operations, shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]):
//!
//! - `inspect`: one file → its sheets, the header row found, columns, a
//!   preview and key column suggestions;
//! - `compare`: two files ([`pack`]) → the difference as JSON metadata;
//! - `report`: two files → the `.xlsx` report;
//! - `csv`: two files → the difference as one CSV table.
//!
//! Engines: `xlsxread` (cells as Excel shows them), `tablediff` (keyed and
//! row-order comparison), `ooxml` (the report), `zipkit`, `hanenc`,
//! `csvguard`. All are crates of this workspace with no dependencies of
//! their own.
#![deny(unsafe_code)]

pub mod json;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use json::{Json, push_str};
use ooxml::{Fill, Look, SheetOptions, Value as XValue, WorkbookWriter};
use std::fmt::Write as _;
use tablediff::{self as td, AlignOptions, DiffOptions, KOREAN_SYNONYMS, KeyOptions, Normalize, Table};
use xlsxread::{SheetState, Workbook};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a report, a CSV), possibly empty.
    pub data: Vec<u8>,
}

/// Why a file could not be read, with a message for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Stable code: `empty`, `xls`, `encrypted`, `zip`, `not_xlsx`, `sheet`, `too_big`, `input`.
    pub code: &'static str,
    /// What to tell the user (Korean).
    pub message: String,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem { code, message: message.into() }
}

/// What kind of file was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Excel workbook.
    Xlsx,
    /// Comma-separated text.
    Csv,
    /// Tab-separated text.
    Tsv,
}

impl Kind {
    /// `xlsx`, `csv` or `tsv`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Xlsx => "xlsx",
            Kind::Csv => "csv",
            Kind::Tsv => "tsv",
        }
    }
}

/// A sheet as text cells (what Excel shows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    /// Tab name (`CSV` for a text file).
    pub name: String,
    /// Hidden in Excel.
    pub hidden: bool,
    /// Rows of cell texts; row 0 is the file's first row. Trailing empty
    /// cells and rows are dropped.
    pub grid: Vec<Vec<String>>,
}

/// A file read for comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// What it was.
    pub kind: Kind,
    /// Text encoding of a CSV/TSV (`utf-8`, `cp949`, ...); `None` for xlsx.
    pub encoding: Option<&'static str>,
    /// Sheets in tab order (one for CSV/TSV).
    pub sheets: Vec<Sheet>,
}

/// Largest input accepted (each file).
pub const MAX_INPUT: usize = 200 << 20;
/// Largest total of unpacked workbook parts.
const MAX_UNPACKED: usize = 600 << 20;

fn trim_grid(mut grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for row in grid.iter_mut() {
        while row.last().is_some_and(|c| c.is_empty()) {
            row.pop();
        }
    }
    while grid.last().is_some_and(|r| r.is_empty()) {
        grid.pop();
    }
    grid
}

/// Read an `.xlsx`, `.csv` or `.tsv` file.
pub fn read_book(input: &[u8]) -> Result<Book, Problem> {
    if input.is_empty() {
        return Err(problem("empty", "빈 파일이에요."));
    }
    if input.len() > MAX_INPUT {
        return Err(problem("too_big", "파일이 너무 커요 (200MB까지)."));
    }
    if input.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        // Compound File: an old .xls, or an .xlsx protected with a password
        let enc = input.windows(18).any(|w| w == b"E\0n\0c\0r\0y\0p\0t\0i\0o\0") || contains_utf16(input, "EncryptionInfo");
        return Err(if enc {
            problem("encrypted", "암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 푼 뒤 다시 저장해 주세요.")
        } else {
            problem("xls", "옛 엑셀 형식(.xls)이에요. 엑셀에서 [다른 이름으로 저장] → 'Excel 통합 문서(.xlsx)'로 저장한 뒤 넣어 주세요.")
        });
    }
    if input.starts_with(b"PK\x03\x04") || input.starts_with(b"PK\x05\x06") {
        return read_xlsx(input);
    }
    Ok(read_text_table(input))
}

fn contains_utf16(hay: &[u8], needle: &str) -> bool {
    let n: Vec<u8> = needle.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    hay.windows(n.len()).any(|w| w == n.as_slice())
}

fn read_xlsx(input: &[u8]) -> Result<Book, Problem> {
    let broken = || problem("zip", "엑셀 파일이 깨져 있어 읽을 수 없어요. 엑셀에서 열리는지 확인하고 다시 저장해 주세요.");
    let ar = zipkit::read::Archive::open(input).map_err(|_| broken())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let name = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        // only the parts a reader needs
        if !(name.ends_with(".xml") || name.ends_with(".rels")) || name.starts_with("xl/media/") {
            continue;
        }
        let data = ar.extract(input, e, MAX_UNPACKED - total).map_err(|err| match err {
            zipkit::Error::Limit(_) => problem("too_big", "엑셀 파일 안의 내용이 너무 커요."),
            zipkit::Error::Unsupported(_) => problem("encrypted", "이 엑셀 파일은 읽을 수 없는 방식으로 저장되어 있어요."),
            _ => broken(),
        })?;
        total += data.len();
        parts.push((name, data));
    }
    let get = |n: &str| parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_slice());
    if get("xl/workbook.xml").is_none() && get("_rels/.rels").is_none() {
        return Err(problem("not_xlsx", "엑셀 통합 문서(.xlsx)가 아닌 압축 파일이에요."));
    }
    let too_big = || problem("too_big", "엑셀 파일 안의 칸이 너무 많아요.");
    let wb = Workbook::open(&get).map_err(|e| match e {
        xlsxread::Error::Limit(_) => too_big(),
        _ => problem("not_xlsx", "엑셀 통합 문서의 내용을 읽지 못했어요."),
    })?;
    let mut sheets = Vec::new();
    for info in wb.sheets() {
        let t = wb.read(info.index).map_err(|e| match e {
            xlsxread::Error::Limit(_) => too_big(),
            _ => problem("sheet", format!("'{}' 시트를 읽지 못했어요.", info.name)),
        })?;
        let grid = t.rows.into_iter().map(|r| r.into_iter().map(|c| c.display).collect()).collect();
        sheets.push(Sheet { name: info.name.clone(), hidden: info.state != SheetState::Visible, grid: trim_grid(grid) });
    }
    if sheets.is_empty() {
        return Err(problem("not_xlsx", "엑셀 파일에 시트가 없어요."));
    }
    Ok(Book { kind: Kind::Xlsx, encoding: None, sheets })
}

/// Decode a text file of any Korean encoding (UTF-8, CP949, UTF-16).
pub fn decode_text(input: &[u8]) -> (String, &'static str) {
    if let Ok(s) = std::str::from_utf8(input) {
        if !input.contains(&0) {
            let t = s.strip_prefix('\u{feff}').unwrap_or(s);
            return (t.to_string(), if t.is_ascii() { "ascii" } else { "utf-8" });
        }
    }
    let d = hanenc::detect(input);
    let r = hanenc::decode_as(input, d.encoding);
    let t = r.text.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(r.text);
    (t, d.encoding.name())
}

fn read_text_table(input: &[u8]) -> Book {
    let (text, encoding) = decode_text(input);
    // the delimiter that splits the first lines most evenly
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(20).collect();
    let count = |d: char| -> (usize, bool) {
        let ns: Vec<usize> = lines.iter().map(|l| l.matches(d).count()).collect();
        let first = ns.first().copied().unwrap_or(0);
        (first, first > 0 && ns.iter().all(|&n| n == first))
    };
    let (tabs, tabs_even) = count('\t');
    let (commas, commas_even) = count(',');
    let tsv = tabs > 0 && (tabs_even || !commas_even) && (tabs_even || tabs >= commas);
    let grid: Vec<Vec<String>> = if tsv {
        text.lines().map(|l| l.trim_end_matches('\r').split('\t').map(unquote).collect()).collect()
    } else {
        let doc = csvguard::reader::parse(text.as_bytes());
        doc.records.iter().map(|r| r.fields.iter().map(|f| String::from_utf8_lossy(&f.value(doc.src)).into_owned()).collect()).collect()
    };
    Book {
        kind: if tsv { Kind::Tsv } else { Kind::Csv },
        encoding: Some(encoding),
        sheets: vec![Sheet { name: if tsv { "TSV".into() } else { "CSV".into() }, hidden: false, grid: trim_grid(grid) }],
    }
}

fn unquote(f: &str) -> String {
    if f.len() >= 2 && f.starts_with('"') && f.ends_with('"') { f[1..f.len() - 1].replace("\"\"", "\"") } else { f.to_string() }
}

// ------------------------------------------------------------------ header

fn looks_numeric(s: &str) -> bool {
    let t = s.trim().trim_end_matches('%');
    let t = t.strip_prefix('-').unwrap_or(t);
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b',' || b == b'.') && t.bytes().any(|b| b.is_ascii_digit())
}

fn looks_dateish(s: &str) -> bool {
    let t = s.trim();
    t.len() >= 8
        && t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'/' | b'.' | b':' | b' '))
        && t.bytes().filter(|b| b.is_ascii_digit()).count() >= 6
}

/// The header row: among the first 30 rows, the first whose cells are all
/// names (not numbers or dates), distinct, and about as many as the cells of
/// the rows below.
pub fn guess_header(grid: &[Vec<String>]) -> usize {
    let n = grid.len().min(30);
    let filled = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
    let below_max = |i: usize| -> usize { grid[i + 1..grid.len().min(i + 8)].iter().map(filled).max().unwrap_or(0) };
    let mut best: Option<(usize, usize)> = None;
    for i in 0..n {
        let row = &grid[i];
        let f = filled(row);
        if f == 0 {
            continue;
        }
        let names = row.iter().filter(|c| !c.trim().is_empty() && !looks_numeric(c) && !looks_dateish(c)).count();
        let mut seen: Vec<&str> = row.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
        seen.sort_unstable();
        seen.dedup();
        let distinct = seen.len() == f;
        let below = below_max(i);
        if names == f && distinct && (f >= 2 || below <= 1) && f * 10 >= below * 6 {
            return i;
        }
        if best.is_none_or(|(_, bf)| f > bf) {
            best = Some((i, f));
        }
    }
    // nothing looks like names: no header guess beats the first filled row
    grid.iter().position(|r| filled(r) > 0).unwrap_or(0)
}

// ------------------------------------------------------------------ keys

const KEY_HINTS: &[&str] = &[
    "사번",
    "학번",
    "번호",
    "코드",
    "id",
    "아이디",
    "주문",
    "품번",
    "관리",
    "고유",
    "회원",
    "주민",
    "사업자",
    "계좌",
    "이메일",
    "email",
    "no",
    "code",
    "key",
];

fn key_hint(name: &str) -> bool {
    let k = td::header_key(name);
    KEY_HINTS.iter().any(|h| k.contains(h)) && !k.contains("전화") && !k.contains("휴대")
}

/// A key suggestion for the page.
#[derive(Clone, Debug, PartialEq)]
pub struct KeySuggestion {
    /// Columns of the old version.
    pub cols: Vec<usize>,
    /// Their names.
    pub names: Vec<String>,
    /// Share of rows with a distinct non-blank key (worse version).
    pub unique: f64,
    /// Share of blank keys (worse version).
    pub blank: f64,
    /// The name sounds like an identifier (사번, 주문번호, ...).
    pub hint: bool,
    /// The column counts 1, 2, 3, ... (순번): unique, but a deleted row
    /// renumbers everything below it, so it is never recommended.
    pub row_number: bool,
    /// Keys present in both versions / keys in either (1.0: the same keys).
    pub overlap: Option<f64>,
}

/// An identifier name that is not just a running number: `사번` counting
/// 1, 2, 3 in a small list is still a key, `순번` or `번호` is not.
fn strong_id(name: &str) -> bool {
    let k = td::header_key(name);
    key_hint(name) && !["번호", "no", "순번", "연번", "순서", "일련번호", "번", "#"].contains(&k.as_str())
}

fn phone_like(name: &str) -> bool {
    let k = td::header_key(name);
    ["전화", "휴대", "핸드폰", "연락", "팩스", "phone", "tel", "fax", "mobile"].iter().any(|w| k.contains(w))
}

/// Key column suggestions for two versions, best first; the first is
/// recommended when it is unique and never blank in both.
pub fn suggest_keys(a: &Table, b: &Table, f: &Flags) -> Vec<KeySuggestion> {
    let cands = td::suggest_diff_keys(a, b, &KeyOptions { normalize: f.normalize(), pairs: true });
    let mut out: Vec<KeySuggestion> = cands
        .into_iter()
        .filter(|k| k.unique_ratio > 0.5 && k.blank_ratio < 0.5)
        .map(|k| {
            let names: Vec<String> = k.cols.iter().map(|&c| col_label(&a.header, c)).collect();
            let hint = !names.iter().any(|n| phone_like(n)) && (k.name_hint || names.iter().any(|n| key_hint(n)));
            let row_number = k.row_number && !names.iter().any(|n| strong_id(n));
            KeySuggestion { cols: k.cols, names, unique: k.unique_ratio, blank: k.blank_ratio, hint, row_number, overlap: k.overlap }
        })
        .collect();
    // fully unique first, row numbers last among those, then identifier-like
    // names, then single columns
    out.sort_by(|x, y| {
        let full = |k: &KeySuggestion| k.unique >= 1.0 && k.blank == 0.0;
        full(y)
            .cmp(&full(x))
            .then(x.row_number.cmp(&y.row_number))
            .then(y.hint.cmp(&x.hint))
            .then(y.unique.partial_cmp(&x.unique).unwrap_or(std::cmp::Ordering::Equal))
            .then(x.cols.len().cmp(&y.cols.len()))
            .then(x.cols.cmp(&y.cols))
    });
    out.truncate(8);
    out
}

/// The first suggestion when it is a safe key: unique and never blank in both
/// versions, not a row number, and either named like an identifier or a single
/// column whose keys mostly stay between versions (a column unique by chance,
/// such as an amount, does not).
fn recommended(keys: &[KeySuggestion]) -> Option<&KeySuggestion> {
    keys.first().filter(|k| {
        k.unique >= 1.0 && k.blank == 0.0 && !k.row_number && (k.hint || (k.cols.len() == 1 && k.overlap.is_none_or(|o| o >= 0.5)))
    })
}

fn col_label(header: &[String], c: usize) -> String {
    match header.get(c).map(|s| s.trim()) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => format!("({}열)", ooxml::col_name(c)),
    }
}

// ------------------------------------------------------------------ options

/// Which sheet and header row of one file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    /// Sheet index; `None`: the first visible sheet (or the sheet named like
    /// the other file's).
    pub sheet: Option<usize>,
    /// Header row (0-based); `None`: guessed.
    pub header: Option<usize>,
}

/// How to compare.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyChoice {
    /// The recommended key if there is one, else row order.
    Auto,
    /// Row order (no key).
    Order,
    /// These column names of the old version.
    Names(Vec<String>),
}

/// When two cells count as the same: the page's check boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags {
    /// Spaces before, after and repeated inside a cell do not count.
    pub trim: bool,
    /// `ABC` = `abc`.
    pub ignore_case: bool,
    /// `1,000` = `1000` = `1000.0` (codes such as `007` stay as they are).
    pub number_commas: bool,
    /// Without a key: equal rows pair wherever they are. With a key: no moved
    /// rows.
    pub ignore_row_order: bool,
}

impl Default for Flags {
    fn default() -> Self {
        Flags { trim: true, ignore_case: false, number_commas: true, ignore_row_order: false }
    }
}

impl Flags {
    /// The engine's cell comparison for these flags.
    pub fn normalize(&self) -> Normalize {
        Normalize { spaces: self.trim, ignore_case: self.ignore_case, numbers: self.number_commas, width: false }
    }

    /// The engine's options: columns paired by header, with the usual Korean
    /// synonyms (연락처 = 전화번호, 이름 = 성명) reported as renamed columns.
    pub fn diff_options(&self) -> DiffOptions {
        DiffOptions {
            normalize: self.normalize(),
            ignore_order: self.ignore_row_order,
            align: AlignOptions::with_synonyms(KOREAN_SYNONYMS),
            ..DiffOptions::default()
        }
    }
}

/// Comparison options.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Old version's sheet and header.
    pub a: Pick,
    /// New version's sheet and header.
    pub b: Pick,
    /// Key choice.
    pub key: KeyChoice,
    /// Cell comparison.
    pub diff: Flags,
    /// Most result rows in the metadata (the report and CSV have all).
    pub limit: usize,
    /// File names for the report.
    pub name_a: String,
    /// File names for the report.
    pub name_b: String,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            a: Pick::default(),
            b: Pick::default(),
            key: KeyChoice::Auto,
            diff: Flags::default(),
            limit: 2000,
            name_a: "옛 판".into(),
            name_b: "새 판".into(),
        }
    }
}

/// Options from JSON: `sheet_a`, `sheet_b`, `header_a`, `header_b` (0-based),
/// `key` (`null`/absent: automatic, `[]`: row order, `["사번"]`: these
/// columns), `trim`, `case` (ignore case), `commas` (`1,000` = `1000`),
/// `order` (ignore row order without a key), `limit`, `name_a`, `name_b`.
pub fn options(o: &Json) -> Options {
    let d = Options::default();
    let pick = |s: &str, h: &str| Pick { sheet: o.get(s).and_then(Json::as_usize), header: o.get(h).and_then(Json::as_usize) };
    let key = match o.get("key") {
        Some(Json::Arr(v)) if v.is_empty() => KeyChoice::Order,
        Some(Json::Arr(v)) => KeyChoice::Names(v.iter().filter_map(Json::as_str).map(str::to_string).collect()),
        Some(Json::Str(s)) if s == "order" => KeyChoice::Order,
        Some(Json::Str(s)) if !s.is_empty() && s != "auto" => KeyChoice::Names(vec![s.clone()]),
        _ => KeyChoice::Auto,
    };
    let flag = |k: &str, dflt: bool| o.get(k).and_then(Json::as_bool).unwrap_or(dflt);
    Options {
        a: pick("sheet_a", "header_a"),
        b: pick("sheet_b", "header_b"),
        key,
        diff: Flags {
            trim: flag("trim", d.diff.trim),
            ignore_case: flag("case", d.diff.ignore_case),
            number_commas: flag("commas", d.diff.number_commas),
            ignore_row_order: flag("order", d.diff.ignore_row_order),
        },
        limit: o.get("limit").and_then(Json::as_usize).unwrap_or(d.limit).min(1_000_000),
        name_a: o.get("name_a").and_then(Json::as_str).map_or(d.name_a, str::to_string),
        name_b: o.get("name_b").and_then(Json::as_str).map_or(d.name_b, str::to_string),
    }
}

// ------------------------------------------------------------------ compare

fn first_visible(b: &Book) -> usize {
    b.sheets.iter().position(|s| !s.hidden && !s.grid.is_empty()).or_else(|| b.sheets.iter().position(|s| !s.hidden)).unwrap_or(0)
}

/// One side of a comparison, chosen and split at its header.
pub struct Side {
    /// Sheet index.
    pub sheet: usize,
    /// Sheet name.
    pub sheet_name: String,
    /// Header row in the grid (0-based).
    pub header: usize,
    /// The table.
    pub table: Table,
}

fn side(book: &Book, p: Pick, other_name: Option<&str>) -> Result<Side, Problem> {
    let sheet = match p.sheet {
        Some(i) if i < book.sheets.len() => i,
        Some(_) => return Err(problem("sheet", "고른 시트가 이 파일에 없어요.")),
        None => other_name
            .and_then(|n| book.sheets.iter().position(|s| s.name == n && !s.grid.is_empty()))
            .unwrap_or_else(|| first_visible(book)),
    };
    let s = &book.sheets[sheet];
    let header = p.header.unwrap_or_else(|| guess_header(&s.grid));
    Ok(Side { sheet, sheet_name: s.name.clone(), header, table: Table::from_grid(s.grid.clone(), header) })
}

/// A result row: added, removed or changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A row of the new version only.
    Add {
        /// Row in the new table.
        b: usize,
    },
    /// A row of the old version only.
    Del {
        /// Row in the old table.
        a: usize,
    },
    /// A matched row with changed cells.
    Chg {
        /// Row in the old table.
        a: usize,
        /// Row in the new table.
        b: usize,
        /// Changed output columns and the old values.
        cells: Vec<(usize, String)>,
    },
}

/// The columns of the result: the new version's, then those only the old
/// version had.
pub struct Layout {
    /// Column names.
    pub names: Vec<String>,
    /// Old-version column of each.
    pub a: Vec<Option<usize>>,
    /// New-version column of each.
    pub b: Vec<Option<usize>>,
}

/// A finished comparison.
pub struct Comparison {
    /// Old version.
    pub a: Side,
    /// New version.
    pub b: Side,
    /// Files.
    pub book_a: Book,
    /// Files.
    pub book_b: Book,
    /// Key used (old-version columns); empty for row order.
    pub key: Vec<usize>,
    /// Key suggestions.
    pub keys: Vec<KeySuggestion>,
    /// The engine's result.
    pub diff: td::Diff,
    /// Result columns.
    pub layout: Layout,
    /// Result rows, in new-version order with removed rows where they were.
    pub entries: Vec<Entry>,
    /// Options used.
    pub options: Options,
}

/// Compare two files.
pub fn compare(old: &[u8], new: &[u8], o: &Options) -> Result<Comparison, Problem> {
    let book_a = read_book(old).map_err(|p| Problem { message: format!("옛 판: {}", p.message), ..p })?;
    let book_b = read_book(new).map_err(|p| Problem { message: format!("새 판: {}", p.message), ..p })?;
    let a = side(&book_a, o.a, None)?;
    let b = side(&book_b, o.b, (o.a.sheet.is_none() || book_a.kind == Kind::Xlsx).then_some(a.sheet_name.as_str()))?;
    let keys = suggest_keys(&a.table, &b.table, &o.diff);
    let key: Vec<usize> = match &o.key {
        KeyChoice::Order => Vec::new(),
        KeyChoice::Auto => recommended(&keys).map(|k| k.cols.clone()).unwrap_or_default(),
        KeyChoice::Names(names) => {
            let mut cols = Vec::new();
            for n in names {
                let want = td::header_key(n);
                let c = (0..a.table.header.len())
                    .find(|&c| a.table.header[c] == *n)
                    .or_else(|| (0..a.table.header.len()).find(|&c| td::header_key(&a.table.header[c]) == want))
                    .or_else(|| (0..a.table.header.len()).find(|&c| col_label(&a.table.header, c) == *n))
                    .ok_or_else(|| problem("key", format!("옛 판에 '{n}' 열이 없어요.")))?;
                cols.push(c);
            }
            cols
        }
    };
    let opts = o.diff.diff_options();
    let diff = if key.is_empty() {
        td::diff_unkeyed(&a.table, &b.table, &opts)
    } else {
        td::diff_keyed(&a.table, &b.table, &key, &opts).map_err(|e| match e {
            td::Error::KeyColumnNotInB { col, .. } => problem("key", format!("새 판에 '{}' 열이 없어요.", col_label(&a.table.header, col))),
            _ => problem("key", "고른 키 열로 비교할 수 없어요."),
        })?
    };
    let layout = layout(&a.table, &b.table, &diff.columns);
    let entries = entries(&diff, &layout, a.table.rows.len());
    Ok(Comparison { a, b, book_a, book_b, key, keys, diff, layout, entries, options: o.clone() })
}

fn layout(a: &Table, b: &Table, m: &td::ColumnMap) -> Layout {
    let mut names = Vec::new();
    let mut ca = Vec::new();
    let mut cb = Vec::new();
    let wb = b.width();
    for j in 0..wb {
        names.push(col_label(&b.header, j));
        ca.push(m.b_to_a.get(j).copied().flatten());
        cb.push(Some(j));
    }
    for i in 0..a.width() {
        if m.a_to_b.get(i).copied().flatten().is_none() && !ca.contains(&Some(i)) {
            names.push(col_label(&a.header, i));
            ca.push(Some(i));
            cb.push(None);
        }
    }
    Layout { names, a: ca, b: cb }
}

fn entries(d: &td::Diff, l: &Layout, rows_a: usize) -> Vec<Entry> {
    // output column of each (a col) / (b col) for the changes
    let out_of_b = |cb: usize| l.b.iter().position(|x| *x == Some(cb));
    let out_of_a = |ca: usize| l.a.iter().position(|x| *x == Some(ca));
    let mut chg: std::collections::BTreeMap<(usize, usize), Vec<(usize, String)>> = Default::default();
    for c in &d.changed {
        let col = out_of_b(c.col_b).or_else(|| out_of_a(c.col)).unwrap_or(0);
        chg.entry((c.row_b, c.row_a)).or_default().push((col, c.old.clone()));
    }
    // anchor each removed row before the next matched old row's new position
    let mut b_of_a = vec![usize::MAX; rows_a];
    for &(ra, rb) in &d.matched {
        b_of_a[ra] = rb;
    }
    let mut next = vec![usize::MAX; rows_a + 1];
    let mut cur = usize::MAX;
    for ra in (0..rows_a).rev() {
        next[ra] = cur;
        if b_of_a[ra] != usize::MAX {
            cur = b_of_a[ra];
        }
    }
    let mut out: Vec<((usize, u8, usize), Entry)> = Vec::new();
    for &ra in &d.removed_rows {
        let anchor = if ra < rows_a { next[ra] } else { usize::MAX };
        out.push(((anchor, 0, ra), Entry::Del { a: ra }));
    }
    for &rb in &d.added_rows {
        out.push(((rb, 1, rb), Entry::Add { b: rb }));
    }
    for ((rb, ra), mut cells) in chg {
        cells.sort();
        cells.dedup_by_key(|c| c.0);
        out.push(((rb, 1, rb), Entry::Chg { a: ra, b: rb, cells }));
    }
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, e)| e).collect()
}

impl Comparison {
    fn val_a(&self, ra: usize, out_col: usize) -> &str {
        self.layout.a[out_col].map_or("", |c| self.a.table.cell(ra, c))
    }
    fn val_b(&self, rb: usize, out_col: usize) -> &str {
        self.layout.b[out_col].map_or("", |c| self.b.table.cell(rb, c))
    }
    /// Values of a result row in layout order.
    pub fn values(&self, e: &Entry) -> Vec<&str> {
        (0..self.layout.names.len())
            .map(|c| match e {
                Entry::Add { b } => self.val_b(*b, c),
                // a column the new version dropped shows the old value
                Entry::Chg { a, b, .. } => {
                    if self.layout.b[c].is_some() {
                        self.val_b(*b, c)
                    } else {
                        self.val_a(*a, c)
                    }
                }
                Entry::Del { a } => self.val_a(*a, c),
            })
            .collect()
    }
    /// Spreadsheet row number (1-based) of an old-version row.
    pub fn line_a(&self, ra: usize) -> usize {
        self.a.header + ra + 2
    }
    /// Spreadsheet row number (1-based) of a new-version row.
    pub fn line_b(&self, rb: usize) -> usize {
        self.b.header + rb + 2
    }
    /// Counts.
    pub fn summary(&self) -> Summary {
        let changed_rows = self.entries.iter().filter(|e| matches!(e, Entry::Chg { .. })).count();
        let changed_cells = self.entries.iter().map(|e| if let Entry::Chg { cells, .. } = e { cells.len() } else { 0 }).sum();
        Summary {
            rows_a: self.a.table.rows.len(),
            rows_b: self.b.table.rows.len(),
            added: self.diff.added_rows.len(),
            removed: self.diff.removed_rows.len(),
            changed_rows,
            changed_cells,
            same: self.diff.matched.len() - changed_rows,
            moved: self.diff.moved.len(),
            dup_keys: self.diff.dup_keys_a.len() + self.diff.dup_keys_b.len(),
            blank_keys: self.diff.blank_keys_a.len() + self.diff.blank_keys_b.len(),
        }
    }
    fn key_text(&self, e: &Entry) -> String {
        if self.key.is_empty() {
            return String::new();
        }
        let parts: Vec<&str> = self
            .key
            .iter()
            .map(|&ca| match e {
                Entry::Del { a } => self.a.table.cell(*a, ca),
                Entry::Add { b } | Entry::Chg { b, .. } => self.diff.columns.a_to_b[ca].map_or("", |cb| self.b.table.cell(*b, cb)),
            })
            .collect();
        parts.join(" / ")
    }
    fn change_text(&self, cells: &[(usize, String)], rb: usize) -> String {
        let mut s = String::new();
        for (c, old) in cells {
            if !s.is_empty() {
                s.push_str("; ");
            }
            let _ = write!(s, "{}: {} → {}", self.layout.names[*c], shown(old), shown(self.val_b(rb, *c)));
        }
        s
    }
    fn key_names(&self) -> Vec<String> {
        self.key.iter().map(|&c| col_label(&self.a.table.header, c)).collect()
    }
    fn option_text(&self) -> String {
        let d = &self.options.diff;
        let mut v = Vec::new();
        if d.trim {
            v.push("앞뒤·겹친 공백 무시");
        }
        if d.ignore_case {
            v.push("대소문자 무시");
        }
        if d.number_commas {
            v.push("숫자 표기 차이 무시(1,000 = 1000)");
        }
        if d.ignore_row_order && self.key.is_empty() {
            v.push("줄 순서 무시");
        }
        if v.is_empty() { "글자 그대로 비교".into() } else { v.join(", ") }
    }
}

fn shown(s: &str) -> &str {
    if s.is_empty() { "(빈칸)" } else { s }
}

/// Counts of a comparison.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Data rows of the old version.
    pub rows_a: usize,
    /// Data rows of the new version.
    pub rows_b: usize,
    /// Rows added.
    pub added: usize,
    /// Rows removed.
    pub removed: usize,
    /// Rows with changed cells.
    pub changed_rows: usize,
    /// Changed cells.
    pub changed_cells: usize,
    /// Matched rows without changes.
    pub same: usize,
    /// Matched rows that moved.
    pub moved: usize,
    /// Keys found more than once.
    pub dup_keys: usize,
    /// Rows with a blank key.
    pub blank_keys: usize,
}

// ------------------------------------------------------------------ JSON

fn push_strs<S: AsRef<str>>(m: &mut String, v: &[S]) {
    m.push('[');
    for (i, s) in v.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(m, s.as_ref());
    }
    m.push(']');
}

fn push_ratio(m: &mut String, x: f64) {
    let _ = write!(m, "{}", (x * 1000.0).round() / 1000.0);
}

fn push_side(m: &mut String, book: &Book, s: &Side) {
    m.push_str("{\"kind\":");
    push_str(m, book.kind.id());
    m.push_str(",\"encoding\":");
    match book.encoding {
        Some(e) => push_str(m, e),
        None => m.push_str("null"),
    }
    m.push_str(",\"sheets\":[");
    for (i, sh) in book.sheets.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"name\":");
        push_str(m, &sh.name);
        let _ = write!(
            m,
            ",\"hidden\":{},\"rows\":{},\"cols\":{}}}",
            sh.hidden,
            sh.grid.len(),
            sh.grid.iter().map(Vec::len).max().unwrap_or(0)
        );
    }
    let _ = write!(m, "],\"sheet\":{},\"header\":{},\"rows\":{},\"columns\":", s.sheet, s.header, s.table.rows.len());
    let names: Vec<String> = (0..s.table.width()).map(|c| col_label(&s.table.header, c)).collect();
    push_strs(m, &names);
    m.push('}');
}

fn push_keys(m: &mut String, keys: &[KeySuggestion]) {
    m.push('[');
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"names\":");
        push_strs(m, &k.names);
        m.push_str(",\"unique\":");
        push_ratio(m, k.unique);
        m.push_str(",\"blank\":");
        push_ratio(m, k.blank);
        let _ = write!(m, ",\"hint\":{},\"row_number\":{}}}", k.hint, k.row_number);
    }
    m.push(']');
}

/// The comparison as the page's JSON: `a`, `b` (file, sheet, header, rows,
/// columns), `mode` (`key`/`order`), `key`, `keys` (suggestions),
/// `recommended`, `options`, `columns`, `columns_added`, `columns_removed`,
/// `columns_renamed`, `summary`, `dup_keys`, `rows` (`t`: add/del/chg, `a`/`b`:
/// spreadsheet row numbers, `k`: key text, `v`: values, `c`: changed columns
/// and old values) and `truncated`.
pub fn comparison_json(c: &Comparison) -> String {
    let mut m = String::with_capacity(4096);
    m.push_str("{\"a\":");
    push_side(&mut m, &c.book_a, &c.a);
    m.push_str(",\"b\":");
    push_side(&mut m, &c.book_b, &c.b);
    m.push_str(",\"mode\":");
    push_str(&mut m, if c.key.is_empty() { "order" } else { "key" });
    m.push_str(",\"key\":");
    push_strs(&mut m, &c.key_names());
    m.push_str(",\"keys\":");
    push_keys(&mut m, &c.keys);
    m.push_str(",\"recommended\":");
    match recommended(&c.keys) {
        Some(k) => push_strs(&mut m, &k.names),
        None => m.push_str("null"),
    }
    let d = &c.options.diff;
    let _ = write!(
        m,
        ",\"options\":{{\"trim\":{},\"case\":{},\"commas\":{},\"order\":{}}}",
        d.trim, d.ignore_case, d.number_commas, d.ignore_row_order
    );
    m.push_str(",\"columns\":");
    push_strs(&mut m, &c.layout.names);
    let cols = &c.diff.columns;
    let added: Vec<String> = cols.added.iter().map(|&j| col_label(&c.b.table.header, j)).collect();
    let removed: Vec<String> = cols.removed.iter().map(|&i| col_label(&c.a.table.header, i)).collect();
    m.push_str(",\"columns_added\":");
    push_strs(&mut m, &added);
    m.push_str(",\"columns_removed\":");
    push_strs(&mut m, &removed);
    m.push_str(",\"columns_renamed\":[");
    for (i, f) in cols.fuzzy.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_strs(&mut m, &[col_label(&c.a.table.header, f.union), col_label(&c.b.table.header, f.col)]);
    }
    m.push(']');
    let s = c.summary();
    let _ = write!(
        m,
        ",\"summary\":{{\"rows_a\":{},\"rows_b\":{},\"added\":{},\"removed\":{},\"changed_rows\":{},\"changed_cells\":{},\"same\":{},\"moved\":{},\"dup_keys\":{},\"blank_keys\":{}}}",
        s.rows_a, s.rows_b, s.added, s.removed, s.changed_rows, s.changed_cells, s.same, s.moved, s.dup_keys, s.blank_keys
    );
    m.push_str(",\"dup_keys\":[");
    let mut first = true;
    for (side, list, line) in [("a", &c.diff.dup_keys_a, 0u8), ("b", &c.diff.dup_keys_b, 1u8)] {
        for dk in list {
            if !first {
                m.push(',');
            }
            first = false;
            m.push_str("{\"side\":");
            push_str(&mut m, side);
            m.push_str(",\"key\":");
            push_str(&mut m, &dk.key.join(" / "));
            m.push_str(",\"rows\":[");
            for (i, r) in dk.rows.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                let _ = write!(m, "{}", if line == 0 { c.line_a(*r) } else { c.line_b(*r) });
            }
            m.push_str("]}");
        }
    }
    m.push_str("],\"rows\":[");
    for (i, e) in c.entries.iter().take(c.options.limit).enumerate() {
        if i > 0 {
            m.push(',');
        }
        match e {
            Entry::Add { b } => {
                let _ = write!(m, "{{\"t\":\"add\",\"b\":{}", c.line_b(*b));
            }
            Entry::Del { a } => {
                let _ = write!(m, "{{\"t\":\"del\",\"a\":{}", c.line_a(*a));
            }
            Entry::Chg { a, b, .. } => {
                let _ = write!(m, "{{\"t\":\"chg\",\"a\":{},\"b\":{}", c.line_a(*a), c.line_b(*b));
            }
        }
        m.push_str(",\"k\":");
        push_str(&mut m, &c.key_text(e));
        m.push_str(",\"v\":");
        push_strs(&mut m, &c.values(e));
        if let Entry::Chg { cells, .. } = e {
            m.push_str(",\"c\":[");
            for (j, (col, old)) in cells.iter().enumerate() {
                if j > 0 {
                    m.push(',');
                }
                let _ = write!(m, "[{col},");
                push_str(&mut m, old);
                m.push(']');
            }
            m.push(']');
        }
        m.push('}');
    }
    let _ = write!(m, "],\"truncated\":{}}}", c.entries.len() > c.options.limit);
    m
}

// ------------------------------------------------------------------ report

/// A report cell: a canonical number stays a number, anything else is text
/// in the text format (so `00123` stays text when edited), empty stays empty.
fn cell(s: &str, fill: Fill) -> (XValue<'_>, Look) {
    if s.is_empty() {
        (XValue::Empty, Look { fill, ..Look::default() })
    } else if ooxml::number_shape(s).is_some() {
        (XValue::Number(s), Look { fill, ..Look::default() })
    } else {
        (XValue::Text(s), Look { fill, text: true, ..Look::default() })
    }
}

/// The `.xlsx` report: 요약, 새 판(표시) with added rows green and changed
/// cells yellow, 바뀐 칸, 추가된 줄, 삭제된 줄.
pub fn report_xlsx(c: &Comparison) -> Vec<u8> {
    let s = c.summary();
    let mut w = WorkbookWriter::new();
    let bold = Look { bold: true, ..Look::default() };
    let look = |fill: Fill| Look { fill, ..Look::default() };
    // 요약
    w.start_sheet("요약", SheetOptions::default());
    fn t(s: &str) -> XValue<'_> {
        XValue::Text(s)
    }
    w.push_row_styled(&[(t("엑셀 비교 보고서"), bold)]);
    w.push_row(&[]);
    let sheet_a = format!("{} · {}", c.options.name_a, c.a.sheet_name);
    let sheet_b = format!("{} · {}", c.options.name_b, c.b.sheet_name);
    w.push_row_styled(&[(t("옛 판"), bold), (t(&sheet_a), Look::default())]);
    w.push_row_styled(&[(t("새 판"), bold), (t(&sheet_b), Look::default())]);
    let basis =
        if c.key.is_empty() { "줄 순서 (키 열 없음)".to_string() } else { format!("키 열: {}", c.key_names().join(" + ")) };
    w.push_row_styled(&[(t("비교 기준"), bold), (t(&basis), Look::default())]);
    let opts = c.option_text();
    w.push_row_styled(&[(t("비교 옵션"), bold), (t(&opts), Look::default())]);
    w.push_row(&[]);
    let nums: Vec<(String, String, Fill)> = vec![
        ("추가된 줄".into(), s.added.to_string(), Fill::Added),
        ("삭제된 줄".into(), s.removed.to_string(), Fill::Removed),
        ("바뀐 줄".into(), s.changed_rows.to_string(), Fill::Changed),
        ("바뀐 칸".into(), s.changed_cells.to_string(), Fill::Changed),
        ("그대로인 줄".into(), s.same.to_string(), Fill::None),
        ("옛 판 줄 수".into(), s.rows_a.to_string(), Fill::None),
        ("새 판 줄 수".into(), s.rows_b.to_string(), Fill::None),
    ];
    w.push_row_styled(&[(t("구분"), bold), (t("개수"), bold)]);
    for (label, n, fill) in &nums {
        w.push_row_styled(&[(t(label), look(*fill)), (XValue::Number(n), Look::default())]);
    }
    let cols = &c.diff.columns;
    let mut notes: Vec<(String, String)> = Vec::new();
    if !cols.added.is_empty() {
        notes.push(("새로 생긴 열".into(), cols.added.iter().map(|&j| col_label(&c.b.table.header, j)).collect::<Vec<_>>().join(", ")));
    }
    if !cols.removed.is_empty() {
        notes.push(("없어진 열".into(), cols.removed.iter().map(|&i| col_label(&c.a.table.header, i)).collect::<Vec<_>>().join(", ")));
    }
    if !cols.fuzzy.is_empty() {
        let v: Vec<String> = cols
            .fuzzy
            .iter()
            .map(|f| format!("{} → {}", col_label(&c.a.table.header, f.union), col_label(&c.b.table.header, f.col)))
            .collect();
        notes.push(("이름이 달라도 같은 열로 본 열".into(), v.join(", ")));
    }
    for (side, list) in [("옛 판", &c.diff.dup_keys_a), ("새 판", &c.diff.dup_keys_b)] {
        for dk in list.iter().take(50) {
            let lines: Vec<String> = dk.rows.iter().map(|&r| if side == "옛 판" { c.line_a(r) } else { c.line_b(r) }.to_string()).collect();
            notes.push((
                format!("{side} 중복 키"),
                format!("'{}'가 {}번 있어요 ({}행)", dk.key.join(" / "), dk.rows.len(), lines.join(", ")),
            ));
        }
    }
    if s.blank_keys > 0 {
        notes.push(("키가 빈 줄".into(), format!("{}줄 (키가 비어 있어, 다른 칸이 모두 같은 줄끼리만 짝지었어요)", s.blank_keys)));
    }
    if !notes.is_empty() {
        w.push_row(&[]);
        w.push_row_styled(&[(t("참고"), bold)]);
        for (k, v) in &notes {
            w.push_row(&[t(k), t(v)]);
        }
    }
    // 새 판(표시)
    let change_col = "바뀐 내용";
    w.start_sheet("새 판(표시)", SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: true });
    let wb = c.b.table.width();
    let mut head: Vec<(XValue<'_>, Look)> = Vec::new();
    let b_names: Vec<String> = (0..wb).map(|j| col_label(&c.b.table.header, j)).collect();
    for n in &b_names {
        head.push((t(n), Look::default()));
    }
    head.push((t(change_col), Look::default()));
    w.push_row_styled(&head);
    let mut state: Vec<Option<&Entry>> = vec![None; c.b.table.rows.len()];
    for e in &c.entries {
        match e {
            Entry::Add { b } | Entry::Chg { b, .. } => state[*b] = Some(e),
            Entry::Del { .. } => {}
        }
    }
    for rb in 0..c.b.table.rows.len() {
        let note: String;
        let mut row: Vec<(XValue<'_>, Look)> = (0..wb).map(|j| cell(c.b.table.cell(rb, j), Fill::None)).collect();
        match state[rb] {
            Some(Entry::Add { .. }) => {
                for cell in row.iter_mut() {
                    cell.1.fill = Fill::Added;
                }
                note = "추가된 줄".into();
            }
            Some(Entry::Chg { cells, .. }) => {
                for (oc, _) in cells {
                    if let Some(j) = c.layout.b[*oc] {
                        while row.len() <= j {
                            row.push((XValue::Empty, Look::default()));
                        }
                        row[j].1.fill = Fill::Changed;
                    }
                }
                note = c.change_text(cells, rb);
            }
            _ => note = String::new(),
        }
        while row.len() < wb {
            row.push((XValue::Empty, Look::default()));
        }
        let fill = match state[rb] {
            Some(Entry::Add { .. }) => Fill::Added,
            Some(Entry::Chg { .. }) => Fill::Changed,
            _ => Fill::None,
        };
        row.push((t(&note), Look { fill, ..Look::default() }));
        w.push_row_styled(&row);
    }
    // 바뀐 칸
    w.start_sheet("바뀐 칸", SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: true });
    let first = if c.key.is_empty() { "새 판 행" } else { "키" };
    w.push_row(&[t(first), t("열"), t("이전 값"), t("새 값"), t("옛 판 행"), t("새 판 행")]);
    for e in &c.entries {
        if let Entry::Chg { a, b, cells } = e {
            let key = if c.key.is_empty() { c.line_b(*b).to_string() } else { c.key_text(e) };
            let la = c.line_a(*a).to_string();
            let lb = c.line_b(*b).to_string();
            for (oc, old) in cells {
                let new = c.val_b(*b, *oc);
                w.push_row_styled(&[
                    cell(&key, Fill::None),
                    (t(&c.layout.names[*oc]), Look::default()),
                    cell(old, Fill::None),
                    cell(new, Fill::Changed),
                    (XValue::Number(&la), Look::default()),
                    (XValue::Number(&lb), Look::default()),
                ]);
            }
        }
    }
    // 추가된 줄 / 삭제된 줄
    for (title, fill, want_add) in [("추가된 줄", Fill::Added, true), ("삭제된 줄", Fill::Removed, false)] {
        w.start_sheet(title, SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: true });
        let mut head: Vec<XValue<'_>> = vec![t(if want_add { "새 판 행" } else { "옛 판 행" })];
        head.extend(c.layout.names.iter().map(|n| t(n)));
        w.push_row(&head);
        for e in &c.entries {
            let line = match (e, want_add) {
                (Entry::Add { b }, true) => c.line_b(*b),
                (Entry::Del { a }, false) => c.line_a(*a),
                _ => continue,
            };
            let ls = line.to_string();
            let vals = c.values(e);
            let mut row: Vec<(XValue<'_>, Look)> = vec![(XValue::Number(&ls), Look::default())];
            row.extend(vals.iter().map(|v| cell(v, fill)));
            w.push_row_styled(&row);
        }
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for p in &pkg.parts {
        // names are ASCII and unique: cannot fail
        let _ = z.add_file(p.name.as_bytes(), &p.data, &opt);
    }
    z.finish(b"")
}

/// The difference as one CSV table (UTF-8 with BOM, opens in Excel):
/// 구분, 옛 판 행, 새 판 행, the columns, 바뀐 내용.
pub fn report_csv(c: &Comparison) -> Vec<u8> {
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(c.entries.len() + 1);
    let mut head = vec!["구분".to_string(), "옛 판 행".into(), "새 판 행".into()];
    head.extend(c.layout.names.iter().cloned());
    head.push("바뀐 내용".into());
    rows.push(head);
    for e in &c.entries {
        let (kind, la, lb, note) = match e {
            Entry::Add { b } => ("추가", String::new(), c.line_b(*b).to_string(), String::new()),
            Entry::Del { a } => ("삭제", c.line_a(*a).to_string(), String::new(), String::new()),
            Entry::Chg { a, b, cells } => ("바뀜", c.line_a(*a).to_string(), c.line_b(*b).to_string(), c.change_text(cells, *b)),
        };
        let mut r = vec![kind.to_string(), la, lb];
        r.extend(c.values(e).into_iter().map(str::to_string));
        r.push(note);
        rows.push(r);
    }
    let mut out = vec![0xEF, 0xBB, 0xBF];
    let body = csvguard::writer::write(rows.iter().map(|r| r.iter().map(|s| s.as_bytes())), csvguard::writer::WriteOptions::default())
        .unwrap_or_default();
    out.extend_from_slice(&body);
    out
}

// ------------------------------------------------------------------ inspect

/// One file's sheets, header row, columns, a preview and key suggestions.
/// Options: `sheet`, `header` (0-based; default first visible sheet and the
/// guessed header).
pub fn inspect(input: &[u8], o: &Json) -> Result<String, Problem> {
    let book = read_book(input)?;
    let s = side(&book, Pick { sheet: o.get("sheet").and_then(Json::as_usize), header: o.get("header").and_then(Json::as_usize) }, None)?;
    let mut m = String::new();
    m.push_str("{\"file\":");
    push_side(&mut m, &book, &s);
    m.push_str(",\"guess\":");
    let _ = write!(m, "{}", guess_header(&book.sheets[s.sheet].grid));
    m.push_str(",\"top\":[");
    // the first rows of the sheet, header included, for choosing the header
    for (i, r) in book.sheets[s.sheet].grid.iter().take(12).enumerate() {
        if i > 0 {
            m.push(',');
        }
        let cells: Vec<&str> = r.iter().take(30).map(String::as_str).collect();
        push_strs(&mut m, &cells);
    }
    m.push_str("],\"keys\":");
    push_keys(&mut m, &suggest_keys(&s.table, &s.table, &Flags::default()));
    m.push('}');
    Ok(m)
}

// ------------------------------------------------------------------ framing

/// Two files in one buffer: `[u32 LE: length of the first][first][second]`.
pub fn pack(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + a.len() + b.len());
    v.extend_from_slice(&(a.len() as u32).to_le_bytes());
    v.extend_from_slice(a);
    v.extend_from_slice(b);
    v
}

/// Split a [`pack`]ed buffer.
pub fn unpack(v: &[u8]) -> Option<(&[u8], &[u8])> {
    let n = u32::from_le_bytes(v.get(..4)?.try_into().ok()?) as usize;
    let rest = &v[4..];
    (n <= rest.len()).then(|| rest.split_at(n))
}

fn error(p: &Problem) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, p.code);
    m.push_str(",\"message\":");
    push_str(&mut m, &p.message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// Run an operation by name: `inspect` (one file), `compare`, `report`,
/// `csv` (two files, [`pack`]ed). Errors come back as `{"error","message"}`
/// metadata, never as a panic across the WebAssembly boundary.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|_| "options are not UTF-8".to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error(&problem("input", format!("options: {e}"))),
    };
    match op {
        "inspect" => match inspect(input, &o) {
            Ok(meta) => Output { meta, data: Vec::new() },
            Err(p) => error(&p),
        },
        "compare" | "report" | "csv" => {
            let Some((a, b)) = unpack(input) else {
                return error(&problem("input", "two files expected"));
            };
            match compare(a, b, &options(&o)) {
                Ok(c) => match op {
                    "compare" => Output { meta: comparison_json(&c), data: Vec::new() },
                    "report" => {
                        let data = report_xlsx(&c);
                        Output { meta: format!("{{\"bytes\":{}}}", data.len()), data }
                    }
                    _ => {
                        let data = report_csv(&c);
                        Output { meta: format!("{{\"bytes\":{}}}", data.len()), data }
                    }
                },
                Err(p) => error(&p),
            }
        }
        _ => error(&problem("input", format!("unknown operation {op}"))),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`, what crosses the WebAssembly boundary.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// Read back a report's cell texts per sheet (for the gate; uses the same
/// xlsx reader as the input side).
pub fn read_report(xlsx: &[u8]) -> Result<Vec<(String, Vec<Vec<String>>)>, Problem> {
    let b = read_book(xlsx)?;
    Ok(b.sheets.into_iter().map(|s| (s.name, s.grid)).collect())
}

/// Reader re-exported for the gate.
pub use xlsxread::Workbook as XlsxWorkbook;

#[cfg(test)]
mod tests {
    use super::*;

    fn g(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn header_guess() {
        assert_eq!(guess_header(&g(&[&["사번", "이름"], &["1", "가"]])), 0);
        assert_eq!(guess_header(&g(&[&["2026년 재고 현황"], &[], &["품번", "품명", "수량"], &["A1", "볼트", "3"]])), 2);
        assert_eq!(guess_header(&g(&[&["1", "2"], &["3", "4"]])), 0);
        assert_eq!(guess_header(&g(&[&["작성일", "2026-12-01"], &["품번", "품명", "수량"], &["A1", "볼트", "3"]])), 1);
    }

    #[test]
    fn pack_roundtrip() {
        let p = pack(b"abc", b"de");
        assert_eq!(unpack(&p), Some((&b"abc"[..], &b"de"[..])));
        assert_eq!(unpack(&[1, 0]), None);
        assert_eq!(unpack(&[9, 0, 0, 0, 1]), None);
    }

    #[test]
    fn csv_compare() {
        let a = "사번,이름,부서\n1,가,영업\n2,나,총무\n3,다,개발\n";
        let b = "사번,이름,부서\n1,가,영업\n3,다,기획\n4,라,개발\n";
        let c = compare(a.as_bytes(), b.as_bytes(), &Options::default()).unwrap();
        assert_eq!(c.key, vec![0]);
        let s = c.summary();
        assert_eq!((s.added, s.removed, s.changed_rows, s.changed_cells, s.same), (1, 1, 1, 1, 1));
        assert!(matches!(c.entries[0], Entry::Del { a: 1 }));
        let x = report_xlsx(&c);
        let sheets = read_report(&x).unwrap();
        assert_eq!(sheets.len(), 5);
        assert_eq!(sheets[1].1[2], vec!["3", "다", "기획", "부서: 개발 → 기획"]);
        let csv = String::from_utf8(report_csv(&c)).unwrap();
        assert!(csv.starts_with("\u{feff}구분,옛 판 행,새 판 행,사번,이름,부서,바뀐 내용\r\n삭제,3,,2,나,총무,\r\n"), "{csv}");
    }
}
