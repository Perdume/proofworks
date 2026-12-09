//! 설문 결과 보고서 (surveyreport): survey answers in, a report out.
//!
//! A Google Forms or Naver Form export goes in (CSV in any Korean encoding,
//! or `.xlsx`). The bundle
//!
//! 1. reads it and finds the header row;
//! 2. guesses the kind of every question (with a reason the page shows and
//!    the user can change), learns the options of checkbox questions whose
//!    options contain commas, and marks the columns that identify people
//!    (name, phone, student number) to leave out;
//! 3. counts every question, crosses them by a group question (학년,
//!    응답자 구분, any question), and marks groups of fewer than five
//!    respondents "응답 적음";
//! 4. writes the report as `.hwpx`, `.docx` (bars as `■` text in table cells,
//!    no chart objects) or `.xlsx` (a sheet per question, the cross tables, the
//!    answers), with personal data in free answers masked (`010-****-5678`).
//!
//! Operations, shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]): `inspect`, `analyze`, `report`.
//!
//! The statistics engine (kinds, options, counts, cross tables) is the
//! [`surveystat`] crate (R10-05); this crate reads files, masks, lays out and
//! writes.
#![deny(unsafe_code)]

pub mod json;
pub mod report;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use ::surveystat;
use json::{Json, push_str};
use std::fmt::Write as _;
use surveystat::{ColumnOptions, Kind, Question, Table};
use xlsxread::{SheetState, Workbook};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a report), possibly empty.
    pub data: Vec<u8>,
}

/// Why a file or a request could not be handled, with a message for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Stable code: `empty`, `xls`, `encrypted`, `zip`, `not_xlsx`, `sheet`, `too_big`, `no_rows`, `input`.
    pub code: &'static str,
    /// What to tell the user (Korean).
    pub message: String,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem { code, message: message.into() }
}

// ------------------------------------------------------------------ reading

/// What kind of file was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Excel workbook.
    Xlsx,
    /// Comma-separated text.
    Csv,
    /// Tab-separated text.
    Tsv,
}

impl FileKind {
    /// `xlsx`, `csv` or `tsv`.
    pub fn id(self) -> &'static str {
        match self {
            FileKind::Xlsx => "xlsx",
            FileKind::Csv => "csv",
            FileKind::Tsv => "tsv",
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
    /// Rows of cell texts. Trailing empty cells and rows are dropped.
    pub grid: Vec<Vec<String>>,
}

/// A file read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// What it was.
    pub kind: FileKind,
    /// Text encoding of a CSV/TSV (`utf-8`, `cp949`, ...); `None` for xlsx.
    pub encoding: Option<&'static str>,
    /// Sheets in tab order (one for CSV/TSV).
    pub sheets: Vec<Sheet>,
}

/// Largest input accepted.
pub const MAX_INPUT: usize = 100 << 20;
const MAX_UNPACKED: usize = 400 << 20;

fn trim_grid(mut grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for row in grid.iter_mut() {
        while row.last().is_some_and(|c| c.trim().is_empty()) {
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
        return Err(problem("too_big", "파일이 너무 커요 (100MB까지)."));
    }
    if input.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        let enc = contains_utf16(input, "EncryptionInfo");
        return Err(if enc {
            problem("encrypted", "암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 푼 뒤 다시 저장해 주세요.")
        } else {
            problem(
                "xls",
                "옛 엑셀 형식(.xls)이에요. 아직 직접 읽지 못해요. 엑셀에서 [다른 이름으로 저장] → 'Excel 통합 문서(.xlsx)'로 저장하거나, 설문 사이트에서 CSV로 내려받아 넣어 주세요.",
            )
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
    if get("xl/workbook.xml").is_none() {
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
    Ok(Book { kind: FileKind::Xlsx, encoding: None, sheets })
}

/// Decode a text file of any Korean encoding (UTF-8 with or without BOM, CP949, UTF-16).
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
        kind: if tsv { FileKind::Tsv } else { FileKind::Csv },
        encoding: Some(encoding),
        sheets: vec![Sheet { name: if tsv { "TSV".into() } else { "CSV".into() }, hidden: false, grid: trim_grid(grid) }],
    }
}

fn unquote(f: &str) -> String {
    if f.len() >= 2 && f.starts_with('"') && f.ends_with('"') { f[1..f.len() - 1].replace("\"\"", "\"") } else { f.to_string() }
}

fn header_like(row: &[String]) -> bool {
    let cells: Vec<&str> = row.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
    let mut seen = cells.clone();
    seen.sort_unstable();
    seen.dedup();
    !cells.is_empty()
        && seen.len() == cells.len()
        && cells.iter().all(|c| surveystat::number(c).is_none() && surveystat::parse_when(c).is_none())
}

/// The header row: among the first 30 rows, the first whose cells are all
/// names (not numbers or dates), distinct, and about as many as the cells of
/// the rows below.
pub fn guess_header(grid: &[Vec<String>]) -> usize {
    let filled = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
    for i in 0..grid.len().min(30) {
        let f = filled(&grid[i]);
        if f == 0 {
            continue;
        }
        let below = grid[i + 1..grid.len().min(i + 8)].iter().map(filled).max().unwrap_or(0);
        if header_like(&grid[i]) && (f >= 2 || below <= 1) && f * 10 >= below * 6 {
            return i;
        }
    }
    grid.iter().position(|r| filled(r) > 0).unwrap_or(0)
}

/// The table under the header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// Sheet index.
    pub sheet: usize,
    /// Header row (0-based in the sheet).
    pub header: usize,
    /// The answers (titles made unique, blank rows left out).
    pub table: Table,
}

/// The table of `sheet` (default: the first visible one with rows) under
/// `header` (default: [`guess_header`]).
pub fn data_of(book: &Book, sheet: Option<usize>, header: Option<usize>) -> Result<Data, Problem> {
    let si = match sheet {
        Some(s) if s < book.sheets.len() => s,
        Some(_) => return Err(problem("input", "그런 시트가 없어요.")),
        None => book.sheets.iter().position(|s| !s.hidden && s.grid.len() > 1).unwrap_or(0),
    };
    let grid = &book.sheets[si].grid;
    let hi = header.unwrap_or_else(|| guess_header(grid));
    if hi >= grid.len() {
        return Err(problem("no_rows", "머리글 아래에 응답이 없어요."));
    }
    let body: Vec<&Vec<String>> = grid[hi + 1..].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    if body.is_empty() {
        return Err(problem("no_rows", "머리글 아래에 응답이 없어요."));
    }
    let width = body.iter().map(|r| r.len()).chain([grid[hi].len()]).max().unwrap_or(0);
    let mut names: Vec<String> = Vec::with_capacity(width);
    for c in 0..width {
        let raw = grid[hi].get(c).map(|s| s.trim().replace(['\n', '\r'], " ")).unwrap_or_default();
        let base = if raw.is_empty() { format!("열 {}", ooxml::col_name(c)) } else { raw };
        let mut n = base.clone();
        let mut k = 2;
        while names.contains(&n) {
            n = format!("{base} ({k})");
            k += 1;
        }
        names.push(n);
    }
    let rows = body.iter().map(|r| (0..width).map(|c| r.get(c).cloned().unwrap_or_default()).collect()).collect();
    Ok(Data { sheet: si, header: hi, table: Table { header: names, rows } })
}

// ------------------------------------------------------------------ people

fn norm_header(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '_' | '-' | '.' | '[' | ']' | '/' | ':'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Header words of columns that identify a respondent.
pub const PERSON_WORDS: &[&str] = &[
    "이름",
    "성명",
    "성함",
    "학생명",
    "학부모명",
    "보호자명",
    "주민",
    "전화",
    "휴대",
    "핸드폰",
    "연락처",
    "이메일",
    "메일",
    "email",
    "학번",
    "사번",
    "수험번호",
    "회원번호",
    "아이디",
    "주소",
    "계좌",
    "name",
    "phone",
];

fn kind_ko(k: kpii::Kind) -> &'static str {
    match k {
        kpii::Kind::Rrn => "주민등록번호",
        kpii::Kind::Frn => "외국인등록번호",
        kpii::Kind::Phone => "전화번호",
        kpii::Kind::Email => "이메일",
        kpii::Kind::Card => "카드번호",
        kpii::Kind::Account => "계좌번호",
        kpii::Kind::BizNo => "사업자등록번호",
        kpii::Kind::Passport => "여권번호",
        kpii::Kind::License => "운전면허번호",
        kpii::Kind::Plate => "차량번호",
        kpii::Kind::Ip => "IP 주소",
        kpii::Kind::Address => "주소",
        kpii::Kind::Name => "이름",
    }
}

/// Why a column identifies people ("전화번호 모양 98%", "머리글 '학번'"), or `None`.
pub fn personal(title: &str, values: &[&str]) -> Option<String> {
    let h = norm_header(title);
    // only a short title is a field name: "전화 상담이 도움이 되었나요?" is a question
    if h.chars().count() <= 12 && PERSON_WORDS.iter().any(|w| h.contains(w)) {
        return Some(format!("머리글 '{}'", title.trim()));
    }
    let sample: Vec<&str> = values.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).take(200).collect();
    if sample.is_empty() {
        return None;
    }
    let opts = kpii::Options::default();
    let mut counts = [0usize; 13];
    for v in &sample {
        let f = kpii::scan_with_hint(v, title, &opts);
        if let Some(x) = f.iter().max_by_key(|x| x.end - x.start) {
            if (x.end - x.start) * 2 >= v.len() {
                counts[x.kind as usize] += 1;
            }
        }
    }
    let (i, &n) = counts.iter().enumerate().max_by_key(|(_, n)| **n)?;
    let share = n as f64 / sample.len() as f64;
    (n > 0 && share >= 0.5).then(|| format!("{} 모양 {:.0}%", kind_ko(kpii::Kind::ALL[i]), share * 100.0))
}

/// A cell shown with most of it hidden: the first quarter of its characters
/// (at least one, at most four), the rest `*`.
pub fn peek_cell(v: &str) -> String {
    let cs: Vec<char> = v.trim().chars().collect();
    if cs.is_empty() {
        return String::new();
    }
    let keep = cs.len().div_ceil(4).clamp(1, 4).min(cs.len().saturating_sub(1).max(1));
    cs[..keep].iter().collect::<String>() + &"*".repeat(cs.len() - keep)
}

/// Mask personal data in an answer (`010-****-5678`, `홍*동`); returns the
/// text and how many items were masked.
pub fn mask_text(v: &str) -> (String, usize) {
    let opts = kpii::Options::default();
    let f = kpii::scan(v, &opts);
    if f.is_empty() {
        return (v.to_string(), 0);
    }
    (kpii::mask(v, &f, kpii::Style::Partial).text, f.len())
}

// ------------------------------------------------------------------ settings

/// Free answers in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
    /// Every answer.
    All,
    /// The first n answers.
    Limit(usize),
    /// None (the count only).
    None,
}

/// What the user chose (the page's options JSON, the CLI's flags).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Sheet (default: first with rows).
    pub sheet: Option<usize>,
    /// Header row (default: guessed).
    pub header: Option<usize>,
    /// Per column: kind, options, scale.
    pub columns: Vec<ColumnOptions>,
    /// Per column: in the report or not (default: not for personal and timestamp columns).
    pub include: Vec<Option<bool>>,
    /// Report order of the columns (the rest follow in column order).
    pub order: Vec<usize>,
    /// Group question for the cross tables.
    pub group: Option<usize>,
    /// Report title.
    pub title: String,
    /// Organization.
    pub org: String,
    /// Survey period as written (default: from the timestamps).
    pub period: Option<String>,
    /// Free answers.
    pub texts: TextMode,
    /// Longest free answers first.
    pub longest_first: bool,
    /// Hide the numbers of groups under [`SMALL`] respondents.
    pub hide_small: bool,
    /// Report date (`YYYY-MM-DD`), written on the cover line.
    pub date: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            sheet: None,
            header: None,
            columns: Vec::new(),
            include: Vec::new(),
            order: Vec::new(),
            group: None,
            title: String::new(),
            org: String::new(),
            period: None,
            texts: TextMode::Limit(30),
            longest_first: false,
            hide_small: false,
            date: None,
        }
    }
}

/// Groups smaller than this are marked "응답 적음".
pub const SMALL: usize = 5;

fn str_list(j: Option<&Json>) -> Option<Vec<String>> {
    let a = j?.as_arr()?;
    let v: Vec<String> = a.iter().filter_map(Json::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    (!v.is_empty()).then_some(v)
}

/// Options pasted as text: one per line (or separated by `|`).
pub fn paste_list(s: &str) -> Vec<String> {
    let sep: &[char] = if s.contains('\n') { &['\n'] } else { &['|'] };
    s.split(sep).map(|x| x.trim().trim_start_matches(['-', '•', '·', '○', '□', '☐']).trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// The settings from the page's options JSON.
pub fn settings_from_json(o: &Json) -> Result<Settings, Problem> {
    let bad = |m: &str| problem("input", m.to_string());
    let mut s = Settings {
        sheet: o.get("sheet").and_then(Json::as_usize),
        header: o.get("header").and_then(Json::as_usize),
        ..Settings::default()
    };
    if let Some(cs) = o.get("columns").and_then(Json::as_arr) {
        for c in cs {
            let kind = match c.get("kind").and_then(Json::as_str) {
                None | Some("") => None,
                Some(k) => Some(Kind::from_id(k).ok_or_else(|| bad("unknown kind"))?),
            };
            s.columns.push(ColumnOptions {
                kind,
                choices: str_list(c.get("choices")),
                scale: str_list(c.get("scale")),
                reverse: c.get("reverse").and_then(Json::as_bool).unwrap_or(false),
            });
            s.include.push(c.get("include").and_then(Json::as_bool));
        }
    }
    if let Some(a) = o.get("order").and_then(Json::as_arr) {
        s.order = a.iter().filter_map(Json::as_usize).collect();
    }
    s.group = o.get("group").and_then(Json::as_usize);
    s.title = o.get("title").and_then(Json::as_str).unwrap_or("").trim().to_string();
    s.org = o.get("org").and_then(Json::as_str).unwrap_or("").trim().to_string();
    s.period = o.get("period").and_then(Json::as_str).map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
    s.texts = match o.get("texts").and_then(Json::as_str) {
        Some("all") => TextMode::All,
        Some("none") => TextMode::None,
        _ => TextMode::Limit(o.get("text_limit").and_then(Json::as_usize).unwrap_or(30).max(1)),
    };
    s.longest_first = o.get("text_order").and_then(Json::as_str) == Some("longest");
    s.hide_small = o.get("hide_small").and_then(Json::as_bool).unwrap_or(false);
    s.date = o.get("date").and_then(Json::as_str).map(str::to_string);
    Ok(s)
}

// ------------------------------------------------------------------ the survey

/// A table read, with its questions and the settings applied.
pub struct Survey {
    /// The file.
    pub book_kind: FileKind,
    /// CSV encoding.
    pub encoding: Option<&'static str>,
    /// The table read.
    pub data: Data,
    /// One question per column.
    pub questions: Vec<Question>,
    /// Why each column identifies people (`None`: it does not).
    pub personal: Vec<Option<String>>,
    /// In the report.
    pub include: Vec<bool>,
    /// Report order (included columns).
    pub order: Vec<usize>,
    /// The settings.
    pub settings: Settings,
}

/// Read the file and apply the settings.
pub fn prepare(input: &[u8], settings: &Settings) -> Result<Survey, Problem> {
    let book = read_book(input)?;
    survey_of(&book, settings)
}

fn survey_of(book: &Book, settings: &Settings) -> Result<Survey, Problem> {
    let data = data_of(book, settings.sheet, settings.header)?;
    let t = &data.table;
    let questions = surveystat::questions(t, &settings.columns);
    let personal: Vec<Option<String>> = (0..t.header.len())
        .map(|c| if questions[c].kind == Kind::Timestamp { None } else { personal(&t.header[c], &t.column(c)) })
        .collect();
    let include: Vec<bool> = (0..t.header.len())
        .map(|c| {
            settings.include.get(c).copied().flatten().unwrap_or_else(|| {
                personal[c].is_none() && questions[c].kind != Kind::Timestamp && t.column(c).iter().any(|v| !v.trim().is_empty())
            })
        })
        .collect();
    let mut order: Vec<usize> = Vec::new();
    for &c in &settings.order {
        if c < include.len() && include[c] && !order.contains(&c) {
            order.push(c);
        }
    }
    for (c, &inc) in include.iter().enumerate() {
        if inc && !order.contains(&c) {
            order.push(c);
        }
    }
    if let Some(g) = settings.group {
        if g >= t.header.len() {
            return Err(problem("input", "교차 기준 문항이 없어요."));
        }
    }
    Ok(Survey { book_kind: book.kind, encoding: book.encoding, data, questions, personal, include, order, settings: settings.clone() })
}

fn ymd(d: (i32, u32, u32)) -> String {
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

impl Survey {
    /// Respondents (answer rows).
    pub fn respondents(&self) -> usize {
        self.data.table.rows.len()
    }
    /// First and last answer date, from the first timestamp column.
    pub fn period_auto(&self) -> Option<(String, String)> {
        let q = self.questions.iter().find(|q| q.kind == Kind::Timestamp)?;
        let ds: Vec<(i32, u32, u32)> =
            self.data.table.column(q.column).iter().filter_map(|v| surveystat::parse_when(v)).map(|(d, _)| d).collect();
        let lo = ds.iter().min()?;
        let hi = ds.iter().max()?;
        Some((ymd(*lo), ymd(*hi)))
    }
    /// The period as written in the report.
    pub fn period(&self) -> String {
        if let Some(p) = &self.settings.period {
            return p.clone();
        }
        match self.period_auto() {
            Some((a, b)) if a == b => a,
            Some((a, b)) => format!("{a} ~ {b}"),
            None => String::new(),
        }
    }
    /// The group question, when it can group (not a checkbox or free text).
    pub fn group(&self) -> Option<&Question> {
        let q = self.questions.get(self.settings.group?)?;
        groupable(q).then_some(q)
    }
}

/// Can a question group respondents (one answer each, a few options)?
pub fn groupable(q: &Question) -> bool {
    matches!(q.kind, Kind::Single | Kind::Likert | Kind::Scale | Kind::Grid | Kind::Date) && !q.choices.is_empty() && q.choices.len() <= 30
}

// ------------------------------------------------------------------ analysis

/// One question counted, ready for the report.
pub struct QResult {
    /// Index of the question (= column).
    pub q: usize,
    /// Counts (counted kinds, dates by month).
    pub freq: Option<surveystat::Freq>,
    /// Mean and spread (scored kinds).
    pub stats: Option<surveystat::Stats>,
    /// Free answers in the report (masked), and how many there are in all.
    pub texts: Vec<String>,
    /// Free answers in all (after leaving out "없음" answers).
    pub texts_total: usize,
    /// Answers outside the option list (masked), with counts.
    pub other: Vec<(String, usize)>,
}

/// One cross table.
pub struct CrossResult {
    /// Target question.
    pub q: usize,
    /// The table.
    pub cross: surveystat::Cross,
}

/// A report item: a question, or a grid shown as one table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// Index into [`Analysis::results`].
    Question(usize),
    /// Grid stem and indices into [`Analysis::results`] of its rows.
    Grid(String, Vec<usize>),
}

/// Everything the report says, computed once.
pub struct Analysis {
    /// Results in report order.
    pub results: Vec<QResult>,
    /// Report items in order.
    pub items: Vec<Item>,
    /// Group question and its cross tables.
    pub cross: Option<(usize, Vec<CrossResult>)>,
    /// Personal data masked in the answers of the columns in the report.
    pub masked: usize,
    /// Columns left out because they identify people: (title, why).
    pub excluded: Vec<(String, String)>,
}

/// Count everything the report shows.
pub fn analyze(s: &Survey) -> Analysis {
    let t = &s.data.table;
    let mut results = Vec::new();
    let mut masked = 0;
    for &c in &s.order {
        let q = &s.questions[c];
        let freq = (q.kind.counted() || matches!(q.kind, Kind::Date | Kind::Timestamp)).then(|| surveystat::frequency(t, q, None));
        let stats = surveystat::stats(t, q, None);
        let mut texts = Vec::new();
        let mut texts_total = 0;
        if q.kind == Kind::Text {
            let all = surveystat::texts(t, q, s.settings.longest_first);
            texts_total = all.len();
            let take = match s.settings.texts {
                TextMode::All => all.len(),
                TextMode::Limit(n) => n.min(all.len()),
                TextMode::None => 0,
            };
            for (_, x) in all.into_iter().take(take) {
                texts.push(mask_text(&x).0);
            }
        }
        let mut other = Vec::new();
        if let Some(f) = &freq {
            for (label, n) in &f.other {
                other.push((mask_text(label).0, *n));
            }
        }
        // personal data anywhere in the column's answers: the 원자료 sheet holds them all
        if !matches!(q.kind, Kind::Timestamp | Kind::Number | Kind::Scale | Kind::Likert) {
            masked += t.column(c).iter().map(|v| mask_text(v).1).sum::<usize>();
        }
        results.push(QResult { q: c, freq, stats, texts, texts_total, other });
    }
    // grids: one item at the first row's place
    let mut items: Vec<Item> = Vec::new();
    for (i, r) in results.iter().enumerate() {
        let q = &s.questions[r.q];
        match (&q.grid, q.kind) {
            (Some((stem, _)), Kind::Grid) => {
                if let Some(Item::Grid(_, v)) = items.iter_mut().find(|it| matches!(it, Item::Grid(st, _) if st == stem)) {
                    v.push(i);
                } else {
                    items.push(Item::Grid(stem.clone(), vec![i]));
                }
            }
            _ => items.push(Item::Question(i)),
        }
    }
    let cross = s.group().map(|g| {
        let tables = results
            .iter()
            .filter(|r| r.q != g.column)
            .filter(|r| {
                let q = &s.questions[r.q];
                q.kind.counted() || q.kind == Kind::Number
            })
            .map(|r| CrossResult { q: r.q, cross: surveystat::crosstab(t, g, &s.questions[r.q]) })
            .collect();
        (g.column, tables)
    });
    let excluded = (0..t.header.len())
        .filter(|&c| !s.include[c])
        .filter_map(|c| s.personal[c].as_ref().map(|why| (t.header[c].clone(), why.clone())))
        .collect();
    Analysis { results, items, cross, masked, excluded }
}

// ------------------------------------------------------------------ JSON

/// A number for JSON (6 decimals, trailing zeros cut).
pub fn f64_json(x: f64) -> String {
    if x.is_finite() {
        let s = format!("{:.6}", x);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" || s == "-0" { "0".into() } else { s.to_string() }
    } else {
        "null".into()
    }
}

fn str_arr<S: AsRef<str>>(out: &mut String, v: &[S]) {
    out.push('[');
    for (i, s) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(out, s.as_ref());
    }
    out.push(']');
}

fn file_json(out: &mut String, book: &Book, data: &Data) {
    out.push_str("{\"kind\":");
    push_str(out, book.kind.id());
    out.push_str(",\"encoding\":");
    match book.encoding {
        Some(e) => push_str(out, e),
        None => out.push_str("null"),
    }
    out.push_str(",\"sheets\":[");
    for (i, s) in book.sheets.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_str(out, &s.name);
        let _ = write!(out, ",\"rows\":{},\"hidden\":{}}}", s.grid.len(), s.hidden);
    }
    let _ = write!(out, "],\"sheet\":{},\"header\":{},\"rows\":{}", data.sheet, data.header, data.table.rows.len());
    out.push_str(",\"top\":[");
    let grid = &book.sheets[data.sheet].grid;
    for (i, r) in grid.iter().take(15).enumerate() {
        if i > 0 {
            out.push(',');
        }
        if header_like(r) {
            let cells: Vec<&str> = r.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).take(4).collect();
            str_arr(out, &cells);
        } else {
            out.push_str("null");
        }
    }
    out.push_str("]}");
}

fn question_json(out: &mut String, s: &Survey, c: usize) {
    let q = &s.questions[c];
    let t = &s.data.table;
    let _ = write!(out, "{{\"column\":{c},\"title\":");
    push_str(out, &q.title);
    out.push_str(",\"kind\":");
    push_str(out, q.kind.id());
    out.push_str(",\"kind_label\":");
    push_str(out, q.kind.label());
    out.push_str(",\"guess\":");
    push_str(out, q.guess.kind.id());
    out.push_str(",\"confidence\":");
    push_str(out, q.guess.confidence.id());
    out.push_str(",\"reason\":");
    push_str(out, &q.guess.reason);
    let _ = write!(out, ",\"forced\":{},\"given\":{}", q.forced, q.given);
    out.push_str(",\"choices\":");
    str_arr(out, &q.choices);
    out.push_str(",\"unsure\":");
    str_arr(out, &q.unsure);
    out.push_str(",\"scores\":[");
    for (i, x) in q.scores.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&x.map_or("null".into(), f64_json));
    }
    out.push(']');
    out.push_str(",\"grid\":");
    match &q.grid {
        Some((stem, row)) if q.kind == Kind::Grid => {
            out.push_str("{\"stem\":");
            push_str(out, stem);
            out.push_str(",\"row\":");
            push_str(out, row);
            out.push('}');
        }
        _ => out.push_str("null"),
    }
    let col = t.column(c);
    let filled = col.iter().filter(|v| !v.trim().is_empty()).count();
    let _ = write!(out, ",\"filled\":{filled},\"include\":{},\"groupable\":{}", s.include[c], groupable(q));
    out.push_str(",\"personal\":");
    match &s.personal[c] {
        Some(w) => push_str(out, w),
        None => out.push_str("null"),
    }
    out.push_str(",\"sample\":");
    let sample: Vec<String> = col
        .iter()
        .filter(|v| !v.trim().is_empty())
        .take(3)
        .map(|v| if s.personal[c].is_some() { peek_cell(v) } else { mask_text(v.trim()).0 })
        .map(|v| if v.chars().count() > 40 { v.chars().take(39).collect::<String>() + "…" } else { v })
        .collect();
    str_arr(out, &sample);
    out.push('}');
}

/// Every column as a question (kind, reason, options, personal, included), a JSON array.
pub fn columns_json(s: &Survey) -> String {
    let mut out = String::from("[");
    for c in 0..s.questions.len() {
        if c > 0 {
            out.push(',');
        }
        question_json(&mut out, s, c);
    }
    out.push(']');
    out
}

/// `inspect`: the file, its sheets, every column as a question.
pub fn inspect_json(input: &[u8], settings: &Settings) -> Result<String, Problem> {
    let book = read_book(input)?;
    let s = survey_of(&book, settings)?;
    let mut out = String::from("{\"file\":");
    file_json(&mut out, &book, &s.data);
    let _ = write!(out, ",\"respondents\":{}", s.respondents());
    out.push_str(",\"period\":");
    match s.period_auto() {
        Some((a, b)) => {
            out.push_str("{\"from\":");
            push_str(&mut out, &a);
            out.push_str(",\"to\":");
            push_str(&mut out, &b);
            out.push('}');
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"questions\":[");
    for c in 0..s.questions.len() {
        if c > 0 {
            out.push(',');
        }
        question_json(&mut out, &s, c);
    }
    out.push_str("],\"order\":");
    out.push_str(&format!("{:?}", s.order).replace(' ', ""));
    out.push('}');
    Ok(out)
}

fn stats_json(out: &mut String, st: &Option<surveystat::Stats>) {
    match st {
        None => out.push_str("null"),
        Some(x) => {
            let _ = write!(out, "{{\"n\":{},\"mean\":", x.n);
            push_str(out, &surveystat::round_half_up(x.mean, 2));
            out.push_str(",\"sd\":");
            match x.sd {
                Some(sd) => push_str(out, &surveystat::round_half_up(sd, 2)),
                None => out.push_str("null"),
            }
            out.push_str(",\"median\":");
            push_str(out, &surveystat::score_text(x.median));
            out.push_str(",\"min\":");
            push_str(out, &surveystat::score_text(x.min));
            out.push_str(",\"max\":");
            push_str(out, &surveystat::score_text(x.max));
            let _ = write!(
                out,
                ",\"mean_raw\":{},\"sd_raw\":{},\"median_raw\":{}}}",
                f64_json(x.mean),
                x.sd.map_or("null".into(), f64_json),
                f64_json(x.median)
            );
        }
    }
}

fn result_json(out: &mut String, s: &Survey, r: &QResult) {
    let q = &s.questions[r.q];
    let _ = write!(out, "{{\"column\":{},\"title\":", r.q);
    push_str(out, &q.title);
    out.push_str(",\"kind\":");
    push_str(out, q.kind.id());
    out.push_str(",\"kind_label\":");
    push_str(out, q.kind.label());
    let col = s.data.table.column(r.q);
    let answered = col.iter().filter(|v| !v.trim().is_empty()).count();
    let _ = write!(out, ",\"answered\":{answered},\"missing\":{}", col.len() - answered);
    out.push_str(",\"rows\":");
    match &r.freq {
        Some(f) => {
            out.push('[');
            for (i, label) in q.choices.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"label\":");
                push_str(out, label);
                let n = f.counts[i];
                let _ = write!(out, ",\"count\":{n},\"pct\":");
                push_str(out, &surveystat::pct(n, f.answered));
                if q.kind == Kind::Check {
                    out.push_str(",\"pct_mentions\":");
                    push_str(out, &surveystat::pct(n, f.mentions));
                }
                if let Some(Some(sc)) = q.scores.get(i) {
                    let _ = write!(out, ",\"score\":{}", f64_json(*sc));
                }
                out.push('}');
            }
            let _ = write!(out, "],\"mentions\":{},\"other_respondents\":{},\"other_pct\":", f.mentions, f.other_respondents);
            push_str(out, &surveystat::pct(f.other_respondents, f.answered));
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"other\":[");
    for (i, (label, n)) in r.other.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"label\":");
        push_str(out, label);
        let _ = write!(out, ",\"count\":{n}}}");
    }
    out.push_str("],\"stats\":");
    stats_json(out, &r.stats);
    let _ = write!(out, ",\"texts_total\":{},\"texts\":", r.texts_total);
    str_arr(out, &r.texts);
    out.push_str(",\"grid\":");
    match &q.grid {
        Some((stem, row)) if q.kind == Kind::Grid => {
            out.push_str("{\"stem\":");
            push_str(out, stem);
            out.push_str(",\"row\":");
            push_str(out, row);
            out.push('}');
        }
        _ => out.push_str("null"),
    }
    out.push('}');
}

fn cross_json(out: &mut String, s: &Survey, g: usize, tables: &[CrossResult]) {
    let gq = &s.questions[g];
    let _ = write!(out, "{{\"group\":{g},\"title\":");
    push_str(out, &gq.title);
    out.push_str(",\"groups\":");
    str_arr(out, &gq.choices);
    let _ = write!(out, ",\"small\":{},\"hide_small\":{},\"tables\":[", SMALL, s.settings.hide_small);
    for (i, ct) in tables.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let q = &s.questions[ct.q];
        let _ = write!(out, "{{\"column\":{},\"title\":", ct.q);
        push_str(out, &q.title);
        out.push_str(",\"kind\":");
        push_str(out, q.kind.id());
        out.push_str(",\"labels\":");
        str_arr(out, &q.choices);
        out.push_str(",\"rows\":[");
        for (k, label) in ct.cross.groups.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            let base = ct.cross.base[k];
            let small = base < SMALL;
            out.push_str("{\"group\":");
            push_str(out, label);
            let _ = write!(out, ",\"base\":{base},\"small\":{small},\"counts\":");
            out.push_str(&format!("{:?}", ct.cross.counts[k]).replace(' ', ""));
            out.push_str(",\"pcts\":");
            let p: Vec<String> = ct.cross.counts[k].iter().map(|&n| surveystat::pct(n, base)).collect();
            str_arr(out, &p);
            out.push_str(",\"stats\":");
            stats_json(out, &ct.cross.means[k]);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push_str("]}");
}

/// `analyze`: what the preview and the report show.
pub fn analysis_json(s: &Survey, a: &Analysis) -> String {
    let mut out = String::new();
    let _ = write!(out, "{{\"respondents\":{},\"title\":", s.respondents());
    push_str(&mut out, &report::title(s));
    out.push_str(",\"period\":");
    push_str(&mut out, &s.period());
    let _ = write!(out, ",\"masked\":{},\"excluded\":[", a.masked);
    for (i, (name, why)) in a.excluded.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"title\":");
        push_str(&mut out, name);
        out.push_str(",\"why\":");
        push_str(&mut out, why);
        out.push('}');
    }
    out.push_str("],\"questions\":[");
    for (i, r) in a.results.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        result_json(&mut out, s, r);
    }
    out.push_str("],\"items\":[");
    for (i, it) in a.items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match it {
            Item::Question(k) => {
                let _ = write!(out, "{{\"question\":{k}}}");
            }
            Item::Grid(stem, ks) => {
                out.push_str("{\"grid\":");
                push_str(&mut out, stem);
                out.push_str(",\"questions\":");
                out.push_str(&format!("{ks:?}").replace(' ', ""));
                out.push('}');
            }
        }
    }
    out.push_str("],\"cross\":");
    match &a.cross {
        Some((g, tables)) => cross_json(&mut out, s, *g, tables),
        None => out.push_str("null"),
    }
    out.push('}');
    out
}

fn error(p: &Problem) -> Output {
    let mut meta = String::from("{\"error\":");
    push_str(&mut meta, p.code);
    meta.push_str(",\"message\":");
    push_str(&mut meta, &p.message);
    meta.push('}');
    Output { meta, data: Vec::new() }
}

/// Report formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 한글.
    Hwpx,
    /// Word.
    Docx,
    /// Excel.
    Xlsx,
}

impl Format {
    /// From an id or a file extension.
    pub fn from_id(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "hwpx" => Some(Format::Hwpx),
            "docx" => Some(Format::Docx),
            "xlsx" => Some(Format::Xlsx),
            _ => None,
        }
    }
    /// The extension.
    pub fn ext(self) -> &'static str {
        match self {
            Format::Hwpx => "hwpx",
            Format::Docx => "docx",
            Format::Xlsx => "xlsx",
        }
    }
}

/// Run an operation by name: `inspect`, `analyze`, `report`. `opts` is the
/// settings as JSON ([`settings_from_json`]); `report` also takes
/// `"format": "hwpx" | "docx" | "xlsx"`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|_| "options are not UTF-8".to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error(&problem("input", format!("options: {e}"))),
    };
    let settings = match settings_from_json(&o) {
        Ok(p) => p,
        Err(e) => return error(&e),
    };
    if op == "inspect" {
        return match inspect_json(input, &settings) {
            Ok(meta) => Output { meta, data: Vec::new() },
            Err(p) => error(&p),
        };
    }
    let s = match prepare(input, &settings) {
        Ok(s) => s,
        Err(e) => return error(&e),
    };
    let a = analyze(&s);
    let r: Result<Output, Problem> = match op {
        "analyze" => Ok(Output { meta: analysis_json(&s, &a), data: Vec::new() }),
        "report" => {
            let f = o.get("format").and_then(Json::as_str).and_then(Format::from_id).unwrap_or(Format::Hwpx);
            report::write(&s, &a, f).map(|data| Output { meta: format!("{{\"bytes\":{},\"masked\":{}}}", data.len(), a.masked), data })
        }
        _ => Err(problem("input", format!("unknown operation {op}"))),
    };
    r.unwrap_or_else(|e| error(&e))
}

/// `[u32 LE: JSON length][JSON][bytes]`, what crosses the WebAssembly boundary.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}
