//! The batch input: an `.xlsx` or CSV/TSV file with one student per row and
//! one area per column, the columns guessed from their headers.

use crate::engine::{RuleSet, SheetState, Workbook};
use crate::{Checked, Settings, check_text};

/// Why a file could not be read, with a message for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Stable code: `empty`, `xls`, `encrypted`, `zip`, `not_xlsx`, `sheet`, `too_big`.
    pub code: &'static str,
    /// What to tell the teacher (Korean).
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
    /// Rows of cell texts; trailing empty cells and rows dropped.
    pub grid: Vec<Vec<String>>,
}

/// A file read for checking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// What it was.
    pub kind: Kind,
    /// Text encoding of a CSV/TSV; `None` for xlsx.
    pub encoding: Option<&'static str>,
    /// Sheets in tab order (one for CSV/TSV).
    pub sheets: Vec<Sheet>,
}

/// Largest input accepted.
pub const MAX_INPUT: usize = 100 << 20;
/// Largest total of unpacked workbook parts.
const MAX_UNPACKED: usize = 400 << 20;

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
        return Err(problem("too_big", "파일이 너무 커요 (100MB까지)."));
    }
    if input.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        let enc = contains_utf16(input, "EncryptionInfo");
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
    let wb = Workbook::open(&get).map_err(|_| problem("not_xlsx", "엑셀 통합 문서의 내용을 읽지 못했어요."))?;
    let mut sheets = Vec::new();
    for info in wb.sheets() {
        let t = wb.read(info.index).map_err(|_| problem("sheet", format!("'{}' 시트를 읽지 못했어요.", info.name)))?;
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
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let tsv = first.matches('\t').count() > first.matches(',').count();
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

// ------------------------------------------------------------------ layout

/// A column of the sheet and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// 0-based column.
    pub col: usize,
    /// Header text.
    pub name: String,
    /// Area to check it as, if any.
    pub area: Option<String>,
    /// How the area was chosen: `name` (header), `length` (long texts),
    /// `chosen` (by the teacher), empty when not checked.
    pub guessed: &'static str,
    /// Identifies the student (번호, 이름, …).
    pub label: bool,
    /// Non-empty cells below the header.
    pub filled: usize,
}

/// Where the header is and what each column holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// 0-based header row.
    pub header: usize,
    /// Every column up to the widest row.
    pub columns: Vec<Column>,
}

fn key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '[' | ']' | '·' | '_' | '-' | '.'))
        .collect::<String>()
        .to_lowercase()
}

const LABELS: &[&str] = &["번호", "이름", "성명", "학번", "반", "학생", "학년"];

/// Subject names that, as a header, mean 과목별 세특.
const SUBJECTS: &[&str] = &[
    "국어",
    "수학",
    "영어",
    "사회",
    "과학",
    "한국사",
    "역사",
    "도덕",
    "윤리",
    "지리",
    "정치",
    "경제",
    "물리",
    "화학",
    "생명과학",
    "지구과학",
    "통합사회",
    "통합과학",
    "정보",
    "기술",
    "가정",
    "기술가정",
    "음악",
    "미술",
    "체육",
    "한문",
    "일본어",
    "중국어",
    "독일어",
    "프랑스어",
    "스페인어",
    "문학",
    "독서와작문",
    "화법",
    "언어와매체",
    "확률과통계",
    "미적분",
    "기하",
    "탐구",
    "실험",
];

/// The area a header names, if the rule set has it.
pub fn area_for_header(name: &str, rs: &RuleSet) -> Option<&'static str> {
    let k = key(name);
    if k.is_empty() {
        return None;
    }
    // the first id of a list the rule set has
    let has = |ids: &[&'static str]| ids.iter().copied().find(|id| rs.limit(id).is_some());
    let free = k.contains("자유학기");
    if k.contains("개인별") {
        has(&["individual_note"])
    } else if k.contains("세특") || k.contains("세부능력") || k.contains("과목별") || k.contains("교과") || k.contains("성취")
    {
        has(&["subject_note", "subject_achievement"])
    } else if k.contains("행특") || k.contains("행동특성") || k.contains("종합의견") {
        has(&["behavior"])
    } else if free && k.contains("진로") {
        has(&["free_career"])
    } else if k.contains("주제선택") {
        has(&["free_topic"])
    } else if free && (k.contains("예술") || k.contains("체육")) {
        has(&["free_arts"])
    } else if free && k.contains("동아리") {
        has(&["free_club"])
    } else if k.contains("자율") || k.contains("자치") {
        has(&["autonomous", "activities"])
    } else if k.contains("동아리") {
        has(&["club", "activities"])
    } else if k.contains("창체") || k.contains("창의적") {
        has(&["activities"])
    } else if k.contains("진로") {
        has(&["career"])
    } else if k.contains("봉사") {
        has(&["volunteer"])
    } else if k.contains("일상생활") {
        has(&["daily_life"])
    } else if k.contains("독서") {
        has(&["reading_common"])
    } else if k.contains("출결") {
        has(&["attendance_note"])
    } else if k.contains("수상") {
        has(&["award_name"])
    } else if k.contains("자격") {
        has(&["license"])
    } else if SUBJECTS.iter().any(|s| k == *s || (k.starts_with(s) && k.chars().count() <= s.chars().count() + 3)) {
        has(&["subject_note", "subject_achievement"])
    } else {
        None
    }
}

fn is_label(name: &str) -> bool {
    let k = key(name);
    !k.is_empty() && LABELS.iter().any(|l| k == *l || (k.contains(l) && k.chars().count() <= 4))
}

/// The layout with the header at row `header`.
pub fn layout_at(grid: &[Vec<String>], rs: &RuleSet, header: usize) -> Layout {
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    let head = grid.get(header).cloned().unwrap_or_default();
    let body = grid.get(header + 1..).unwrap_or(&[]);
    let mut columns = Vec::with_capacity(width);
    for col in 0..width {
        let name = head.get(col).cloned().unwrap_or_default();
        let cells: Vec<&str> = body.iter().filter_map(|r| r.get(col)).map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        let filled = cells.len();
        let label = is_label(&name);
        let mut area = if label { None } else { area_for_header(&name, rs) };
        let mut guessed = if area.is_some() { "name" } else { "" };
        if area.is_none() && !label && filled > 0 {
            let avg = cells.iter().map(|s| s.chars().count()).sum::<usize>() / filled;
            if avg >= 40 {
                area = ["subject_note", "subject_achievement"].into_iter().find(|id| rs.limit(id).is_some());
                guessed = "length";
            }
        }
        columns.push(Column { col, name, area: area.map(str::to_string), guessed, label, filled });
    }
    Layout { header, columns }
}

/// Guess the header row: among the first 10 rows with at least two cells,
/// the first that names the most areas and student columns; else the first
/// non-empty row. (A title row above the table has one cell.)
pub fn guess_layout(grid: &[Vec<String>], rs: &RuleSet) -> Layout {
    let n = grid.len().min(10);
    let score = |r: &Vec<String>| -> usize {
        if r.iter().filter(|c| !c.trim().is_empty()).count() < 2 {
            return 0;
        }
        r.iter().filter(|c| area_for_header(c, rs).is_some() || is_label(c)).count()
    };
    let best = (0..n).map(|i| (score(&grid[i]), i)).filter(|(s, _)| *s > 0).max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    let header = best.map(|(_, i)| i).or_else(|| grid.iter().position(|r| r.iter().any(|c| !c.trim().is_empty()))).unwrap_or(0);
    layout_at(grid, rs, header)
}

/// The sheet to check: the first visible one with an area column.
pub fn best_sheet(book: &Book, rs: &RuleSet) -> usize {
    book.sheets
        .iter()
        .position(|s| !s.hidden && guess_layout(&s.grid, rs).columns.iter().any(|c| c.area.is_some()))
        .or_else(|| book.sheets.iter().position(|s| !s.hidden))
        .unwrap_or(0)
}

// ------------------------------------------------------------------ results

/// One checked cell.
#[derive(Clone, Debug)]
pub struct CellResult {
    /// 0-based column.
    pub col: usize,
    /// Area id.
    pub area: String,
    /// The text.
    pub text: String,
    /// The result.
    pub checked: Checked,
}

impl CellResult {
    /// Over the limit or with findings.
    pub fn problem(&self) -> bool {
        self.checked.over() || !self.checked.findings.is_empty()
    }
}

/// One student row.
#[derive(Clone, Debug)]
pub struct RowResult {
    /// 0-based sheet row.
    pub row: usize,
    /// 번호, 이름 … joined, or `N행`.
    pub label: String,
    /// Checked cells, non-empty ones only.
    pub cells: Vec<CellResult>,
}

/// The sheet's results.
#[derive(Clone, Debug, Default)]
pub struct Results {
    /// Rows with at least one checked cell.
    pub rows: Vec<RowResult>,
}

/// Counts for the summary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Student rows.
    pub students: usize,
    /// Checked cells.
    pub cells: usize,
    /// Cells over the limit.
    pub over: usize,
    /// Cells with findings.
    pub flagged: usize,
    /// Findings.
    pub findings: usize,
    /// Cells with no problem.
    pub clean: usize,
}

impl Results {
    /// Counts.
    pub fn totals(&self) -> Totals {
        let mut t = Totals { students: self.rows.len(), ..Totals::default() };
        for c in self.rows.iter().flat_map(|r| &r.cells) {
            t.cells += 1;
            t.over += usize::from(c.checked.over());
            t.flagged += usize::from(!c.checked.findings.is_empty());
            t.findings += c.checked.findings.len();
            t.clean += usize::from(!c.problem());
        }
        t
    }
}

/// Check every area cell below the header.
pub fn check_sheet(sheet: &Sheet, layout: &Layout, s: &Settings) -> Results {
    let mut rows = Vec::new();
    for (r, row) in sheet.grid.iter().enumerate().skip(layout.header + 1) {
        let mut cells = Vec::new();
        for c in layout.columns.iter().filter(|c| c.area.is_some()) {
            let text = row.get(c.col).map(String::as_str).unwrap_or("");
            if text.trim().is_empty() {
                continue;
            }
            let area = c.area.clone().unwrap_or_default();
            let checked = check_text(text, s, &area);
            cells.push(CellResult { col: c.col, area, text: text.to_string(), checked });
        }
        if cells.is_empty() {
            continue;
        }
        let parts: Vec<&str> =
            layout.columns.iter().filter(|c| c.label).filter_map(|c| row.get(c.col)).map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        let label = if parts.is_empty() { format!("{}행", r + 1) } else { parts.join(" ") };
        rows.push(RowResult { row: r, label, cells });
    }
    Results { rows }
}
