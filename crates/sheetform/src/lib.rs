//! # sheetform
//!
//! Turns one table into another system's upload form with a saved recipe: a shopping-mall
//! order sheet into a courier's invoice upload form, a staff list into another system's
//! form. The person matches columns once (with suggestions), adds steps where values need
//! fixing (phone numbers, postal codes, dates, joined addresses, fixed values), saves the
//! recipe, and from then on drops only the new source file.
//!
//! - [`open`]: an `.xlsx`, `.csv` or `.tsv` (UTF-8, CP949 or UTF-16) as a grid of text,
//!   with the header row found and merged cells filled.
//! - [`template`]: the target form's sheet name and column order, from a blank form file.
//! - [`suggest`]: a first recipe from the two header rows (names, synonyms, and the steps
//!   a column of that kind usually needs).
//! - [`convert`]: run the recipe, then the form's checks (required columns empty,
//!   values a step could not normalize).
//! - [`write`]: the result as `.xlsx` (every cell typed up front, so `010…` and `06236`
//!   keep their zeros) or CSV (UTF-8 with BOM, or CP949 for older upload pages).
//!
//! Engines: `zipkit` (ZIP), `hanenc` (CP949, encodings), `csvguard` (CSV), `ooxml` (.xlsx
//! writer), `sheetmap` (recipes), and `xlsxread` (a stand-in in [`standin`] until it merges).
#![deny(unsafe_code)]

pub mod json;
pub mod standin;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use sheetmap;
use standin::xlsxread;

use json::Json;
use sheetmap::{ColRef, PhoneStyle, Recipe, Step, Table};
use std::fmt;

/// The recipe file format version.
pub const PLAN_VERSION: i64 = 1;
/// Rows a preview shows.
pub const PREVIEW_ROWS: usize = 10;

/// What went wrong, in words for the person using it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file cannot be read as a table.
    Open(String),
    /// The recipe is not usable with this file.
    Recipe(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Open(e) | Error::Recipe(e) => f.write_str(e),
        }
    }
}

impl From<sheetmap::RecipeError> for Error {
    fn from(e: sheetmap::RecipeError) -> Self {
        Error::Recipe(e.to_string())
    }
}

/// What kind of file a table came from.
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
    /// `xlsx`, `csv`, `tsv`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Xlsx => "xlsx",
            Kind::Csv => "csv",
            Kind::Tsv => "tsv",
        }
    }
}

/// A sheet of a workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetName {
    /// Its name.
    pub name: String,
    /// Hidden in Excel.
    pub hidden: bool,
}

/// Which sheet and header row to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenOptions {
    /// Sheet by name (workbooks); the first visible sheet if none or not found.
    pub sheet: Option<String>,
    /// Header row, from 1; found automatically if none.
    pub header_row: Option<usize>,
}

/// A table read from a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// File kind.
    pub kind: Kind,
    /// Text encoding found (`utf-8`, `cp949`, `utf-16le`, ...), for text files.
    pub encoding: Option<&'static str>,
    /// Sheets (workbooks).
    pub sheets: Vec<SheetName>,
    /// The sheet read.
    pub sheet: usize,
    /// Header row, from 0, in `grid`.
    pub header_row: usize,
    /// Every row as shown (merged cells filled), from the first.
    pub grid: Vec<Vec<String>>,
    /// Column names: the header row, trimmed; blank ones named by column letter, repeated
    /// ones numbered, so each can be picked by name.
    pub headers: Vec<String>,
    /// Remarks for the person (merged cells filled, rows skipped).
    pub notes: Vec<String>,
}

impl Loaded {
    /// Header and data rows (below the header, rows with nothing in them left out).
    pub fn table(&self) -> Table {
        let rows = self
            .grid
            .iter()
            .skip(self.header_row + 1)
            .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
            .cloned()
            .collect();
        Table { header: self.headers.clone(), rows }
    }
}

fn letters(c: usize) -> String {
    ooxml::col_name(c)
}

/// Read a workbook or text table.
pub fn open(bytes: &[u8], opts: &OpenOptions) -> Result<Loaded, Error> {
    let mut notes = Vec::new();
    let (kind, encoding, sheets, sheet, mut grid, merged) = if bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
    {
        open_xlsx(bytes, opts)?
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(Error::Open(String::from(
            "옛 엑셀 형식(.xls)이에요. 엑셀에서 열어 \"다른 이름으로 저장 → Excel 통합 문서(.xlsx)\"로 저장한 뒤 다시 놓아 주세요.",
        )));
    } else {
        let (k, e, g) = open_text(bytes)?;
        (k, Some(e), Vec::new(), 0, g, Vec::new())
    };
    if grid.iter().all(|r| r.iter().all(|c| c.trim().is_empty())) {
        return Err(Error::Open(String::from("표에 내용이 없어요.")));
    }
    let header_row = match opts.header_row {
        Some(r) if r >= 1 && r <= grid.len() => r - 1,
        _ => find_header(&grid),
    };
    // fill merged ranges below the header with their top-left value
    let mut filled = 0usize;
    for m in &merged {
        if m.last_row <= header_row && m.first_row < header_row {
            continue;
        }
        let v = grid.get(m.first_row).and_then(|r| r.get(m.first_col)).cloned().unwrap_or_default();
        if v.is_empty() {
            continue;
        }
        for r in m.first_row..=m.last_row.min(grid.len().saturating_sub(1)) {
            let row = &mut grid[r];
            if row.len() <= m.last_col {
                row.resize(m.last_col + 1, String::new());
            }
            for cell in &mut row[m.first_col..=m.last_col] {
                if cell.is_empty() {
                    cell.clone_from(&v);
                    filled += 1;
                }
            }
        }
    }
    if filled > 0 {
        notes.push(format!("병합된 칸 {filled}개에 위 칸 값을 채웠어요."));
    }
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let mut headers: Vec<String> = Vec::with_capacity(width);
    let hrow = grid.get(header_row).cloned().unwrap_or_default();
    for c in 0..width {
        let h = hrow.get(c).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let mut name = if h.is_empty() { format!("{}열", letters(c)) } else { h };
        if headers.contains(&name) {
            let base = name.clone();
            let mut k = 2;
            while headers.contains(&name) {
                name = format!("{base} ({k})");
                k += 1;
            }
        }
        headers.push(name);
    }
    // drop trailing columns that have neither a header nor any data
    while headers.len() > 1 {
        let c = headers.len() - 1;
        let used = hrow.get(c).is_some_and(|s| !s.trim().is_empty())
            || grid.iter().skip(header_row + 1).any(|r| r.get(c).is_some_and(|s| !s.trim().is_empty()));
        if used {
            break;
        }
        headers.pop();
    }
    if header_row > 0 {
        notes.push(format!(
            "{}번째 줄을 머리글로 읽었어요(위 {}줄은 제목으로 보고 건너뜀).",
            header_row + 1,
            header_row
        ));
    }
    Ok(Loaded { kind, encoding, sheets, sheet, header_row, grid, headers, notes })
}

type Opened = (Kind, Option<&'static str>, Vec<SheetName>, usize, Vec<Vec<String>>, Vec<xlsxread::Range>);

fn open_xlsx(bytes: &[u8], opts: &OpenOptions) -> Result<Opened, Error> {
    let bad = |e: &dyn fmt::Display| Error::Open(format!("엑셀 파일을 열 수 없어요 ({e})."));
    let archive = zipkit::read::Archive::open(bytes).map_err(|e| bad(&e))?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &archive.entries {
        let name = String::from_utf8_lossy(&e.name).into_owned();
        if e.is_dir() || !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        let data = archive.extract(bytes, e, 512 << 20).map_err(|e| bad(&e))?;
        total += data.len();
        if total > 1 << 30 {
            return Err(Error::Open(String::from("엑셀 파일이 너무 커요(풀면 1GB 넘음).")));
        }
        parts.push((name.trim_start_matches('/').into(), data));
    }
    let get = |n: &str| parts.iter().find(|(p, _)| p == n).map(|(_, d)| d.as_slice());
    let wb = xlsxread::Workbook::open(&get).map_err(|e| bad(&e))?;
    let sheets: Vec<SheetName> = wb
        .sheets()
        .iter()
        .map(|s| SheetName { name: s.name.clone(), hidden: s.state != xlsxread::SheetState::Visible })
        .collect();
    if sheets.is_empty() {
        return Err(Error::Open(String::from("엑셀 파일에 시트가 없어요.")));
    }
    let idx = opts
        .sheet
        .as_ref()
        .and_then(|n| sheets.iter().position(|s| &s.name == n))
        .or_else(|| sheets.iter().position(|s| !s.hidden))
        .unwrap_or(0);
    let t = wb.read(idx).map_err(|e| bad(&e))?;
    let grid: Vec<Vec<String>> = t.rows.into_iter().map(|r| r.into_iter().map(|c| c.display).collect()).collect();
    Ok((Kind::Xlsx, None, sheets, idx, grid, t.merged))
}

fn open_text(bytes: &[u8]) -> Result<(Kind, &'static str, Vec<Vec<String>>), Error> {
    if bytes.len() > 256 << 20 {
        return Err(Error::Open(String::from("파일이 너무 커요(256MB 넘음).")));
    }
    let det = hanenc::detect(bytes);
    let enc = match det.encoding {
        hanenc::Encoding::Ascii | hanenc::Encoding::Utf8 => "utf-8",
        hanenc::Encoding::Cp949 => "cp949",
        hanenc::Encoding::Utf16Le => "utf-16le",
        hanenc::Encoding::Utf16Be => "utf-16be",
        hanenc::Encoding::Mixed => "mixed",
    };
    let text = hanenc::decode_as(bytes, det.encoding).text;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let first = text.lines().next().unwrap_or("");
    let tsv = first.matches('\t').count() > first.matches(',').count();
    if tsv {
        let grid = text.lines().map(|l| l.split('\t').map(|f| unquote(f.trim_end_matches('\r'))).collect()).collect();
        return Ok((Kind::Tsv, enc, grid));
    }
    let doc = csvguard::parse(text.as_bytes());
    let grid = doc
        .rows()
        .into_iter()
        .map(|r| r.into_iter().map(|f| String::from_utf8_lossy(&f).into_owned()).collect())
        .collect();
    Ok((Kind::Csv, enc, grid))
}

fn unquote(f: &str) -> String {
    match f.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => String::from(f),
    }
}

fn find_header(grid: &[Vec<String>]) -> usize {
    let count = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
    let look = grid.len().min(20);
    let max = grid[..look].iter().map(count).max().unwrap_or(0);
    let need = 2.max((max * 3).div_ceil(5));
    for (i, r) in grid[..look].iter().enumerate() {
        let n = count(r);
        let numeric = r
            .iter()
            .filter(|c| {
                !c.trim().is_empty() && c.trim().replace([',', '.', '-'], "").bytes().all(|b| b.is_ascii_digit())
            })
            .count();
        if n >= need && numeric * 2 < n.max(1) {
            return i;
        }
    }
    grid.iter().position(|r| count(r) > 0).unwrap_or(0)
}

/// The target form: sheet name and columns in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// Sheet name (`Sheet1` for text forms).
    pub sheet: String,
    /// Column headers in order (blank ones dropped from the end).
    pub headers: Vec<String>,
    /// What the form file was.
    pub kind: Kind,
}

/// Read a blank (or filled) form file for its sheet name and header row.
pub fn template(bytes: &[u8], opts: &OpenOptions) -> Result<Template, Error> {
    let l = open(bytes, opts)?;
    let raw = l.grid.get(l.header_row).cloned().unwrap_or_default();
    let mut headers: Vec<String> = raw.iter().map(|h| h.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    while headers.last().is_some_and(String::is_empty) {
        headers.pop();
    }
    for (c, h) in headers.iter_mut().enumerate() {
        if h.is_empty() {
            *h = format!("{}열", letters(c));
        }
    }
    let sheet = if l.kind == Kind::Xlsx { l.sheets[l.sheet].name.clone() } else { String::from("Sheet1") };
    Ok(Template { sheet, headers, kind: l.kind })
}

// ---------- the recipe file ----------

/// Output file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Excel workbook.
    Xlsx,
    /// CSV.
    Csv,
}

/// CSV text encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvEncoding {
    /// UTF-8 with a byte order mark (Excel opens it correctly).
    Utf8Bom,
    /// CP949 (older Korean upload pages).
    Cp949,
}

/// A saved recipe: the column recipe plus the form's own settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Name the person gave it.
    pub title: String,
    /// Source sheet to read (workbooks), if not the first visible one.
    pub source_sheet: Option<String>,
    /// Source header row from 1, if not found automatically.
    pub header_row: Option<usize>,
    /// Output sheet name.
    pub sheet: String,
    /// Output format.
    pub format: Format,
    /// CSV encoding.
    pub csv: CsvEncoding,
    /// Output columns that must not be empty.
    pub required: Vec<String>,
    /// The column recipe.
    pub map: Recipe,
}

impl Plan {
    /// A plan around a column recipe, with the defaults.
    pub fn new(map: Recipe) -> Plan {
        Plan {
            title: String::new(),
            source_sheet: None,
            header_row: None,
            sheet: String::from("Sheet1"),
            format: Format::Xlsx,
            csv: CsvEncoding::Utf8Bom,
            required: Vec::new(),
            map,
        }
    }

    /// Read a recipe file.
    pub fn from_json(s: &str) -> Result<Plan, Error> {
        let v = json::parse(s.trim_start_matches('\u{feff}'))
            .map_err(|e| Error::Recipe(format!("레시피 파일을 읽을 수 없어요 ({e}).")))?;
        Plan::from_value(&v)
    }

    /// Read a recipe file's JSON value.
    pub fn from_value(v: &Json) -> Result<Plan, Error> {
        let bad = |w: &str| Error::Recipe(format!("레시피 파일이 아니에요 ({w})."));
        match v.get("sheetform").and_then(Json::as_i64) {
            Some(PLAN_VERSION) => {}
            Some(n) => return Err(Error::Recipe(format!("이 프로그램이 모르는 레시피 파일 버전이에요 ({n})."))),
            None => return Err(bad("sheetform 버전 없음")),
        }
        let src = v.get("source");
        let tgt = v.get("target").ok_or_else(|| bad("target 없음"))?;
        let map = Recipe::from_json(&v.get("map").ok_or_else(|| bad("map 없음"))?.to_string())?;
        let opt_str = |x: Option<&Json>| x.and_then(Json::as_str).map(String::from);
        Ok(Plan {
            title: v.str_or("title", "").into(),
            source_sheet: opt_str(src.and_then(|s| s.get("sheet"))),
            header_row: src
                .and_then(|s| s.get("header_row"))
                .and_then(Json::as_i64)
                .filter(|n| *n >= 1)
                .map(|n| n as usize),
            sheet: tgt.str_or("sheet", "Sheet1").into(),
            format: match tgt.str_or("format", "xlsx") {
                "xlsx" => Format::Xlsx,
                "csv" => Format::Csv,
                _ => return Err(bad("format")),
            },
            csv: match tgt.str_or("csv", "utf-8-bom") {
                "utf-8-bom" => CsvEncoding::Utf8Bom,
                "cp949" => CsvEncoding::Cp949,
                _ => return Err(bad("csv")),
            },
            required: match tgt.get("required") {
                None => Vec::new(),
                Some(a) => a
                    .as_arr()
                    .ok_or_else(|| bad("required"))?
                    .iter()
                    .map(|x| x.as_str().map(String::from).ok_or_else(|| bad("required")))
                    .collect::<Result<_, _>>()?,
            },
            map,
        })
    }

    /// The recipe file as a JSON value (canonical order).
    pub fn to_value(&self) -> Json {
        let opt = |x: &Option<String>| x.as_ref().map(|s| json::s(s)).unwrap_or(Json::Null);
        json::obj(vec![
            ("sheetform", Json::Num(PLAN_VERSION as f64)),
            ("title", json::s(&self.title)),
            (
                "source",
                json::obj(vec![
                    ("sheet", opt(&self.source_sheet)),
                    ("header_row", self.header_row.map(json::n).unwrap_or(Json::Null)),
                ]),
            ),
            (
                "target",
                json::obj(vec![
                    ("sheet", json::s(&self.sheet)),
                    ("format", json::s(if self.format == Format::Xlsx { "xlsx" } else { "csv" })),
                    ("csv", json::s(if self.csv == CsvEncoding::Utf8Bom { "utf-8-bom" } else { "cp949" })),
                    ("required", json::strs(&self.required)),
                ]),
            ),
            ("map", json::parse(&self.map.to_json()).unwrap_or(Json::Null)),
        ])
    }

    /// The recipe file text.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    /// Open options from the plan's source settings.
    pub fn open_options(&self) -> OpenOptions {
        OpenOptions { sheet: self.source_sheet.clone(), header_row: self.header_row }
    }
}

// ---------- suggestions ----------

const GROUPS: &[(&str, &[&str])] = &[
    (
        "recipient",
        &[
            "수령인",
            "수령인명",
            "수령자",
            "수취인",
            "수취인명",
            "받는분",
            "받는사람",
            "받는분성명",
            "받는분이름",
            "수하인",
            "수하인명",
            "고객명",
            "성명",
            "이름",
            "name",
            "recipient",
        ],
    ),
    (
        "orderer",
        &["주문자", "주문자명", "구매자", "구매자명", "보내는분", "보내는사람", "보내는분성명", "송하인", "송하인명"],
    ),
    (
        "phone",
        &[
            "휴대폰",
            "휴대폰번호",
            "핸드폰",
            "핸드폰번호",
            "휴대전화",
            "연락처",
            "연락처1",
            "전화번호",
            "전화",
            "수령인연락처",
            "수령인연락처1",
            "수령인휴대폰",
            "수취인연락처",
            "수취인연락처1",
            "받는분전화번호",
            "받는분휴대폰",
            "받는분연락처",
            "수하인전화번호",
            "수하인휴대폰",
            "phone",
            "mobile",
            "tel",
        ],
    ),
    (
        "phone2",
        &[
            "연락처2",
            "전화번호2",
            "기타연락처",
            "추가연락처",
            "수령인연락처2",
            "수취인연락처2",
            "받는분기타연락처",
            "받는분전화번호2",
        ],
    ),
    (
        "zip",
        &[
            "우편번호",
            "우편",
            "새우편번호",
            "우편번호5자리",
            "받는분우편번호",
            "수령인우편번호",
            "수취인우편번호",
            "zip",
            "zipcode",
            "postcode",
            "postalcode",
        ],
    ),
    (
        "address",
        &[
            "주소",
            "배송지",
            "배송주소",
            "배송지주소",
            "받는분주소",
            "수령인주소",
            "수취인주소",
            "수하인주소",
            "기본주소",
            "주소1",
            "도로명주소",
            "address",
        ],
    ),
    ("address2", &["상세주소", "나머지주소", "주소2", "상세", "배송지상세주소", "받는분상세주소", "수령인상세주소"]),
    (
        "product",
        &["상품명", "품명", "품목", "품목명", "상품", "제품명", "내품명", "물품명", "상품이름", "product", "item"],
    ),
    ("option", &["옵션", "옵션명", "옵션정보", "선택옵션", "상품옵션", "option"]),
    ("qty", &["수량", "개수", "주문수량", "내품수량", "구매수량", "qty", "quantity"]),
    (
        "memo",
        &[
            "배송메모",
            "배송메세지",
            "배송메시지",
            "메모",
            "요청사항",
            "배송요청사항",
            "배송시요청사항",
            "비고",
            "특기사항",
            "message",
            "memo",
        ],
    ),
    ("order_no", &["주문번호", "상품주문번호", "주문코드", "주문id", "주문고유번호", "orderno", "orderid", "order"]),
    ("amount", &["금액", "결제금액", "판매가", "가격", "상품금액", "총금액", "주문금액", "price", "amount"]),
    ("date", &["주문일", "주문일자", "주문일시", "결제일", "결제일시", "날짜", "일자", "date"]),
    ("email", &["이메일", "메일", "email", "e-mail"]),
    ("invoice", &["송장번호", "운송장번호", "운송장", "송장"]),
];

/// A header in a comparable form: lower case, without spaces, brackets' contents and punctuation.
pub fn header_key(h: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in h.chars() {
        match c {
            '(' | '[' | '（' | '［' | '<' => depth += 1,
            ')' | ']' | '）' | '］' | '>' => depth = (depth as i32 - 1).max(0) as usize,
            c if depth > 0 => {
                let _ = c;
            }
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    out
}

fn group_of(h: &str) -> Option<&'static str> {
    let k = header_key(h);
    let kk = header_key(&h.replace(['(', ')', '（', '）'], ""));
    for (g, names) in GROUPS {
        if names.iter().any(|n| header_key(n) == k || header_key(n) == kk) {
            return Some(g);
        }
    }
    // looser: the key ends with or contains a group word (받는분 핸드폰 → phone)
    let order: [&str; 10] =
        ["phone2", "phone", "zip", "address2", "address", "qty", "memo", "option", "order_no", "date"];
    for g in order {
        let names = GROUPS.iter().find(|(x, _)| *x == g).map(|(_, n)| *n).unwrap_or(&[]);
        if names.iter().filter(|n| n.chars().count() >= 2).any(|n| k.ends_with(&header_key(n))) {
            return Some(g);
        }
    }
    None
}

/// A first recipe for `target` columns from `source` headers: each target column gets the
/// source column with the same name, else one of the same kind (synonyms such as
/// 수령인/받는분/수취인), plus the steps that kind usually needs (phone numbers and postal
/// codes normalized; an address joined with its detail column when the form has no
/// detail column of its own). Columns with no match are left empty for the person.
pub fn suggest(source: &[String], target: &[String]) -> Recipe {
    let mut columns = Vec::new();
    let src_keys: Vec<String> = source.iter().map(|s| header_key(s)).collect();
    let src_groups: Vec<Option<&str>> = source.iter().map(|s| group_of(s)).collect();
    let target_has = |g: &str| target.iter().any(|t| group_of(t) == Some(g));
    for t in target {
        let tk = header_key(t);
        let tg = group_of(t);
        let mut found =
            source.iter().position(|s| s == t).or_else(|| src_keys.iter().position(|k| !k.is_empty() && *k == tk));
        if found.is_none() {
            if let Some(g) = tg {
                found = src_groups.iter().position(|x| *x == Some(g));
                if found.is_none() && g == "recipient" {
                    found = src_groups.iter().position(|x| *x == Some("orderer"));
                }
            }
        }
        let mut steps = Vec::new();
        if let Some(i) = found {
            let col = ColRef::Name(source[i].clone());
            let detail = src_groups.iter().position(|x| *x == Some("address2"));
            match (tg, detail) {
                (Some("address"), Some(d)) if !target_has("address2") => {
                    steps.push(Step::Join { cols: vec![col, ColRef::Name(source[d].clone())], sep: String::from(" ") });
                }
                _ => steps.push(Step::Col(col)),
            }
            match tg {
                Some("phone" | "phone2") => steps.push(Step::Phone(PhoneStyle::Hyphen)),
                Some("zip") => steps.push(Step::Zip5),
                Some("qty") => steps.push(Step::Number),
                _ => {}
            }
        }
        columns.push(sheetmap::Column { name: t.clone(), steps });
    }
    Recipe { version: sheetmap::VERSION, columns, rows: Vec::new() }
}

// ---------- converting ----------

/// A finding on the converted table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warn {
    /// `required` (empty required cell), `phone`, `zip5`, `date`, `number` (a value a step
    /// could not normalize, kept as it was), `cp949` (a character CP949 lacks, replaced).
    pub kind: &'static str,
    /// Output data row from 0 (the file row is `row + 2`).
    pub row: usize,
    /// Output column from 0.
    pub col: usize,
    /// The value as written.
    pub value: String,
}

impl Warn {
    /// One line for the person: `3번째 줄 받는분전화번호: '010-123-456' 전화번호로 알아볼 수 없음`.
    pub fn message(&self, header: &[String]) -> String {
        let col = header.get(self.col).map(String::as_str).unwrap_or("?");
        let what = match self.kind {
            "required" => "꼭 채워야 하는 칸이 비어 있음",
            "phone" => "전화번호로 알아볼 수 없어 그대로 둠",
            "zip5" => "5자리 우편번호로 알아볼 수 없어 그대로 둠",
            "date" => "날짜로 알아볼 수 없어 그대로 둠",
            "number" => "숫자로 알아볼 수 없어 그대로 둠",
            "cp949" => "옛 한글 방식(CP949)에 없는 글자를 바꿈",
            _ => "확인 필요",
        };
        if self.value.is_empty() {
            format!("{}번째 줄 {col}: {what}", self.row + 1)
        } else {
            format!("{}번째 줄 {col}: '{}' {what}", self.row + 1, self.value)
        }
    }
}

/// A converted table and what to check in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Converted {
    /// The output table.
    pub table: Table,
    /// Findings in row order.
    pub warnings: Vec<Warn>,
    /// Output columns that are numbers (their recipe ends in `number`).
    pub numeric: Vec<bool>,
}

/// Run the plan on a loaded table.
pub fn convert(src: &Loaded, plan: &Plan) -> Result<Converted, Error> {
    let (table, ws) = sheetmap::run(&plan.map, &src.table())?;
    let mut warnings: Vec<Warn> = ws
        .into_iter()
        .map(|w| Warn {
            kind: w.why,
            row: w.row,
            col: w.col,
            value: table.rows.get(w.row).and_then(|r| r.get(w.col)).cloned().unwrap_or_default(),
        })
        .collect();
    let req: Vec<usize> = plan.required.iter().filter_map(|n| table.header.iter().position(|h| h == n)).collect();
    for (ri, r) in table.rows.iter().enumerate() {
        for &c in &req {
            if r.get(c).is_none_or(|v| v.trim().is_empty()) {
                warnings.push(Warn { kind: "required", row: ri, col: c, value: String::new() });
            }
        }
    }
    warnings.sort_by_key(|w| (w.row, w.col));
    warnings.dedup_by(|a, b| a.row == b.row && a.col == b.col && a.kind == b.kind);
    let numeric = plan.map.columns.iter().map(|c| matches!(c.steps.last(), Some(Step::Number))).collect();
    Ok(Converted { table, warnings, numeric })
}

/// A written output file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The file.
    pub bytes: Vec<u8>,
    /// `xlsx` or `csv`.
    pub ext: &'static str,
    /// Characters replaced for CP949, as findings.
    pub warnings: Vec<Warn>,
}

/// Write the converted table in the plan's format.
pub fn write(c: &Converted, plan: &Plan) -> Result<Written, Error> {
    match plan.format {
        Format::Xlsx => Ok(Written { bytes: write_xlsx(c, &plan.sheet)?, ext: "xlsx", warnings: Vec::new() }),
        Format::Csv => {
            let (bytes, warnings) = write_csv(c, plan.csv)?;
            Ok(Written { bytes, ext: "csv", warnings })
        }
    }
}

fn write_xlsx(c: &Converted, sheet: &str) -> Result<Vec<u8>, Error> {
    let mut w = ooxml::WorkbookWriter::new();
    let text_columns = (0..c.table.header.len()).filter(|&i| !c.numeric.get(i).copied().unwrap_or(false)).collect();
    w.start_sheet(sheet, ooxml::SheetOptions { header_rows: 1, text_columns, autofilter: false });
    let head: Vec<ooxml::Value> = c.table.header.iter().map(|h| ooxml::Value::Text(h)).collect();
    w.push_row(&head);
    for r in &c.table.rows {
        let cells: Vec<ooxml::Value> = r
            .iter()
            .enumerate()
            .map(|(i, v)| {
                if v.is_empty() {
                    ooxml::Value::Empty
                } else if c.numeric.get(i).copied().unwrap_or(false) && ooxml::number_shape(v).is_some() {
                    ooxml::Value::Number(v)
                } else {
                    ooxml::Value::Text(v)
                }
            })
            .collect();
        w.push_row(&cells);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions { method: zipkit::write::Method::Deflate(6), ..Default::default() };
    for p in &pkg.parts {
        z.add_file(p.name.as_bytes(), &p.data, &opt)
            .map_err(|e| Error::Open(format!("엑셀 파일을 만들 수 없어요 ({e}).")))?;
    }
    Ok(z.finish(b""))
}

fn write_csv(c: &Converted, enc: CsvEncoding) -> Result<(Vec<u8>, Vec<Warn>), Error> {
    let mut rows: Vec<&Vec<String>> = vec![&c.table.header];
    rows.extend(c.table.rows.iter());
    let rows: Vec<Vec<&str>> =
        rows.iter().map(|r| if r.is_empty() { vec![""] } else { r.iter().map(String::as_str).collect() }).collect();
    let text = csvguard::write(rows, csvguard::WriteOptions::default())
        .map_err(|e| Error::Open(format!("CSV를 만들 수 없어요 ({e}).")))?;
    let text = String::from_utf8(text).map_err(|_| Error::Open(String::from("CSV를 만들 수 없어요.")))?;
    match enc {
        CsvEncoding::Utf8Bom => Ok((hanenc::utf8::encode_with_bom(&text), Vec::new())),
        CsvEncoding::Cp949 => {
            let mut warnings = Vec::new();
            for (ri, r) in c.table.rows.iter().enumerate() {
                for (ci, v) in r.iter().enumerate() {
                    if !v.chars().all(hanenc::cp949::can_encode) {
                        warnings.push(Warn { kind: "cp949", row: ri, col: ci, value: v.clone() });
                    }
                }
            }
            let e = hanenc::cp949::encode(&text, hanenc::cp949::Fallback::Similar);
            Ok((e.bytes, warnings))
        }
    }
}

/// [`open`], [`convert`] and [`write`] in one call, for a source file and a plan.
pub fn run_file(source: &[u8], plan: &Plan) -> Result<(Loaded, Converted, Written), Error> {
    let l = open(source, &plan.open_options())?;
    let c = convert(&l, plan)?;
    let w = write(&c, plan)?;
    Ok((l, c, w))
}

/// Read back an output file as a table of text (header and rows), for checks.
pub fn reread(bytes: &[u8]) -> Result<Table, Error> {
    let l = open(bytes, &OpenOptions { sheet: None, header_row: Some(1) })?;
    let mut t = l.table();
    let raw = l.grid.first().cloned().unwrap_or_default();
    t.header = raw;
    let w = t.header.len();
    for r in &mut t.rows {
        r.resize(w.max(r.len()), String::new());
        while r.len() > w && r.last().is_some_and(String::is_empty) {
            r.pop();
        }
    }
    Ok(t)
}

/// The example recipe shipped with the app (generic column names, no particular mall or
/// courier): order sheet → courier upload form.
pub fn example_plan() -> Plan {
    let c = |n: &str| ColRef::Name(String::from(n));
    let col = |name: &str, steps: Vec<Step>| sheetmap::Column { name: String::from(name), steps };
    let map = Recipe {
        version: sheetmap::VERSION,
        columns: vec![
            col("받는분", vec![Step::Col(c("수령인")), Step::Trim]),
            col("전화번호", vec![Step::Col(c("연락처")), Step::Phone(PhoneStyle::Hyphen)]),
            col("우편번호", vec![Step::Col(c("우편번호")), Step::Zip5]),
            col("주소", vec![Step::Join { cols: vec![c("주소"), c("상세주소")], sep: String::from(" ") }]),
            col("상품명", vec![Step::Join { cols: vec![c("상품명"), c("옵션")], sep: String::from(" / ") }]),
            col("수량", vec![Step::Col(c("수량")), Step::Number, Step::IfEmpty(String::from("1"))]),
            col("배송메모", vec![Step::Col(c("배송메모"))]),
            col("운임", vec![Step::Const(String::from("선불"))]),
        ],
        rows: Vec::new(),
    };
    Plan {
        title: String::from("예시: 주문서 → 택배 송장"),
        sheet: String::from("송장"),
        required: vec![String::from("받는분"), String::from("전화번호"), String::from("주소")],
        ..Plan::new(map)
    }
}

// ---------- reports (the WASM API and `sheetform --json` share these) ----------

/// The source as the app shows it: sheets, header row (from 1), columns, row count, the
/// first rows, and remarks.
pub fn loaded_meta(l: &Loaded) -> Json {
    let t = l.table();
    let preview: Vec<Json> = t.rows.iter().take(PREVIEW_ROWS).map(|r| json::strs(r)).collect();
    json::obj(vec![
        ("kind", json::s(l.kind.id())),
        ("encoding", l.encoding.map(json::s).unwrap_or(Json::Null)),
        (
            "sheets",
            Json::Arr(
                l.sheets
                    .iter()
                    .map(|s| json::obj(vec![("name", json::s(&s.name)), ("hidden", Json::Bool(s.hidden))]))
                    .collect(),
            ),
        ),
        ("sheet", json::n(l.sheet)),
        ("header_row", json::n(l.header_row + 1)),
        ("headers", json::strs(&l.headers)),
        ("rows", json::n(t.rows.len())),
        ("preview", Json::Arr(preview)),
        ("notes", json::strs(&l.notes)),
    ])
}

/// Warnings listed in a report at most.
pub const MAX_LISTED: usize = 1000;

/// A conversion as the app shows it.
pub fn converted_meta(l: &Loaded, plan: &Plan, c: &Converted, w: Option<&Written>) -> Json {
    let mut all: Vec<&Warn> = c.warnings.iter().collect();
    if let Some(w) = w {
        all.extend(w.warnings.iter());
    }
    all.sort_by_key(|x| (x.row, x.col));
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for x in &all {
        match counts.iter_mut().find(|(k, _)| *k == x.kind) {
            Some(e) => e.1 += 1,
            None => counts.push((x.kind, 1)),
        }
    }
    counts.sort();
    let listed: Vec<Json> = all
        .iter()
        .take(MAX_LISTED)
        .map(|x| {
            json::obj(vec![
                ("kind", json::s(x.kind)),
                ("row", json::n(x.row)),
                ("col", json::n(x.col)),
                ("value", json::s(&x.value)),
                ("message", json::s(&x.message(&c.table.header))),
            ])
        })
        .collect();
    json::obj(vec![
        ("source", loaded_meta(l)),
        ("columns", json::strs(&c.table.header)),
        ("rows", json::n(c.table.rows.len())),
        ("preview", Json::Arr(c.table.rows.iter().take(PREVIEW_ROWS).map(|r| json::strs(r)).collect())),
        ("warning_count", json::n(all.len())),
        ("counts", Json::Obj(counts.into_iter().map(|(k, v)| (String::from(k), json::n(v))).collect())),
        ("warnings", Json::Arr(listed)),
        ("explain", json::s(&sheetmap::explain(&plan.map))),
        ("ext", w.map(|w| json::s(w.ext)).unwrap_or(Json::Null)),
    ])
}

/// A template as the app shows it.
pub fn template_meta(t: &Template) -> Json {
    json::obj(vec![("kind", json::s(t.kind.id())), ("sheet", json::s(&t.sheet)), ("headers", json::strs(&t.headers))])
}
