//! 가명처리 적정성 검사 (pseudocheck): who is singled out in a table of people,
//! and how far to generalize so nobody is.
//!
//! A table goes in (`.xlsx`, or CSV in any Korean encoding). The bundle
//!
//! 1. suggests a role for each column: direct identifiers to drop (name,
//!    resident number, phone; `kpii` shapes and header words),
//!    quasi-identifiers with a generalization hierarchy (age, birth date,
//!    sex, region, date, postcode, occupation), sensitive attributes
//!    (diagnosis, income) and the rest;
//! 2. measures the risk now: people alone in their class, people in classes
//!    smaller than k, the riskiest groups shown only generalized;
//! 3. lists every minimal generalization that reaches k (and l) within the
//!    allowed share of deleted rows;
//! 4. writes the processed `.xlsx` with a 처리 내역 sheet, and a review
//!    report (`.hwpx` or `.docx`) with the method and the risk figures. It
//!    never says the result is 적정: the institution's review decides.
//!
//! Operations, shared by the command line and the WebAssembly module of the
//! offline web app ([`run`]): `inspect`, `risk`, `search`, `preview`,
//! `xlsx`, `report`.
//!
//! The risk engine is [`kanon`] (k-anonymity, l-diversity, the
//! generalization lattice and the Korean hierarchies).
#![deny(unsafe_code)]

pub mod json;
pub mod report;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use ::kanon;
use json::{Json, push_str};
use kanon::{Column, Hierarchy, Role, SearchOptions, Suppress};
use std::fmt::Write as _;
use xlsxread::{SheetState, Workbook};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (a workbook, a report), possibly empty.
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
    /// Rows of cell texts. Trailing empty cells and rows are dropped.
    pub grid: Vec<Vec<String>>,
}

/// A file read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// What it was.
    pub kind: Kind,
    /// Text encoding of a CSV/TSV (`utf-8`, `cp949`, ...); `None` for xlsx.
    pub encoding: Option<&'static str>,
    /// Sheets in tab order (one for CSV/TSV).
    pub sheets: Vec<Sheet>,
}

/// Largest input accepted.
pub const MAX_INPUT: usize = 200 << 20;
const MAX_UNPACKED: usize = 600 << 20;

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
        return Err(problem("too_big", "파일이 너무 커요 (200MB까지)."));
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

fn looks_numeric(s: &str) -> bool {
    let t = s.trim().trim_end_matches('%');
    let t = t.strip_prefix('-').unwrap_or(t);
    !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b',' || b == b'.') && t.bytes().any(|b| b.is_ascii_digit())
}

fn looks_dateish(s: &str) -> bool {
    kanon::parse_date(s).is_some()
}

fn header_like(row: &[String]) -> bool {
    let cells: Vec<&str> = row.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
    let mut seen = cells.clone();
    seen.sort_unstable();
    seen.dedup();
    !cells.is_empty() && seen.len() == cells.len() && cells.iter().all(|c| !looks_numeric(c) && !looks_dateish(c))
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

/// The table under the header: column names and cell texts per column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Data {
    /// Sheet index.
    pub sheet: usize,
    /// Header row (0-based in the sheet).
    pub header: usize,
    /// Column names (blank and repeated names made unique).
    pub names: Vec<String>,
    /// Cells per column, one per data row (blank rows left out).
    pub cols: Vec<Vec<String>>,
    /// Data rows.
    pub rows: usize,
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
        return Err(problem("no_rows", "머리글 아래에 자료가 없어요."));
    }
    let body: Vec<&Vec<String>> = grid[hi + 1..].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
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
    let cols: Vec<Vec<String>> = (0..width).map(|c| body.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()).collect();
    if body.is_empty() {
        return Err(problem("no_rows", "머리글 아래에 자료가 없어요."));
    }
    Ok(Data { sheet: si, header: hi, names, cols, rows: body.len() })
}

// ------------------------------------------------------------------ roles

/// Hierarchy choices offered for a quasi-identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum H {
    /// 그대로 → `*`.
    Keep,
    /// 나이.
    Age,
    /// 생년월일, turned into age at the reference date.
    Birth,
    /// 날짜.
    Date,
    /// 지역 (주소).
    Region,
    /// 우편번호.
    Postcode,
    /// 직업 코드.
    Occupation,
    /// 뒤 n자 가림.
    Mask(u8),
}

impl H {
    /// Stable id for the page and the CLI.
    pub fn id(self) -> &'static str {
        match self {
            H::Keep => "keep",
            H::Age => "age",
            H::Birth => "birth",
            H::Date => "date",
            H::Region => "region",
            H::Postcode => "postcode",
            H::Occupation => "occupation",
            H::Mask(_) => "mask",
        }
    }
    /// From an id (`mask` takes `n`).
    pub fn from_id(s: &str, n: u8) -> Option<H> {
        Some(match s {
            "keep" => H::Keep,
            "age" => H::Age,
            "birth" => H::Birth,
            "date" => H::Date,
            "region" => H::Region,
            "postcode" => H::Postcode,
            "occupation" => H::Occupation,
            "mask" => H::Mask(n.max(1)),
            _ => return None,
        })
    }
    /// Korean name.
    pub fn label(self) -> &'static str {
        match self {
            H::Keep => "그대로/*",
            H::Age => "나이",
            H::Birth => "생년월일→나이",
            H::Date => "날짜",
            H::Region => "지역",
            H::Postcode => "우편번호",
            H::Occupation => "직업 분류",
            H::Mask(_) => "뒤 가림",
        }
    }
    /// What a value that cannot be read is called ("알 수 없는 지역").
    pub fn what(self) -> &'static str {
        match self {
            H::Age | H::Birth => "나이",
            H::Date => "날짜",
            H::Region => "지역",
            H::Postcode => "우편번호",
            H::Occupation => "직업 코드",
            H::Keep | H::Mask(_) => "값",
        }
    }
    fn hierarchy(self, age_top: Option<u32>) -> Hierarchy {
        match self {
            H::Keep => Hierarchy::Keep,
            H::Age | H::Birth => Hierarchy::Age { top: age_top },
            H::Date => Hierarchy::Date,
            H::Region => Hierarchy::Region,
            H::Postcode => Hierarchy::Postcode,
            H::Occupation => Hierarchy::Occupation,
            H::Mask(n) => Hierarchy::Mask(n as usize),
        }
    }
}

/// The role chosen for a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleSpec {
    /// Direct identifier: dropped.
    Identifier,
    /// Quasi-identifier with a hierarchy.
    Quasi(H),
    /// Sensitive attribute.
    Sensitive,
    /// Kept as it is.
    Other,
}

impl RoleSpec {
    /// `id`, `qi`, `sensitive`, `other`.
    pub fn id(self) -> &'static str {
        match self {
            RoleSpec::Identifier => "id",
            RoleSpec::Quasi(_) => "qi",
            RoleSpec::Sensitive => "sensitive",
            RoleSpec::Other => "other",
        }
    }
    /// Korean description ("지움(식별자)", "준식별자: 나이").
    pub fn label(self) -> String {
        match self {
            RoleSpec::Identifier => "지움(식별자)".into(),
            RoleSpec::Quasi(h) => format!("준식별자: {}", h.label()),
            RoleSpec::Sensitive => "민감 정보".into(),
            RoleSpec::Other => "그대로 둠".into(),
        }
    }
}

fn norm_header(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '_' | '-' | '.' | '[' | ']' | '/'))
        .flat_map(char::to_lowercase)
        .collect()
}

const ID_WORDS: &[&str] = &[
    "이름",
    "성명",
    "성함",
    "환자명",
    "고객명",
    "학생명",
    "주민",
    "외국인등록",
    "전화",
    "휴대",
    "핸드폰",
    "연락처",
    "이메일",
    "메일",
    "email",
    "e-mail",
    "계좌",
    "카드번호",
    "여권",
    "면허",
    "차량번호",
    "상세주소",
    "주소상세",
    "환자번호",
    "회원번호",
    "등록번호",
    "수험번호",
    "사번",
    "아이디",
    "name",
    "phone",
];
const QI_WORDS: &[(&str, H)] = &[
    ("생년월일", H::Birth),
    ("생일", H::Birth),
    ("출생", H::Birth),
    ("나이", H::Age),
    ("연령", H::Age),
    ("age", H::Age),
    ("성별", H::Keep),
    ("남녀", H::Keep),
    ("sex", H::Keep),
    ("gender", H::Keep),
    ("우편", H::Postcode),
    ("시군구", H::Region),
    ("시도", H::Region),
    ("주소", H::Region),
    ("거주", H::Region),
    ("지역", H::Region),
    ("소재지", H::Region),
    ("직업", H::Occupation),
    ("직종", H::Occupation),
    ("학력", H::Keep),
    ("혼인", H::Keep),
    ("결혼", H::Keep),
    ("국적", H::Keep),
    ("학번", H::Mask(3)),
    ("일자", H::Date),
    ("날짜", H::Date),
    ("일시", H::Date),
    ("진료일", H::Date),
    ("입원일", H::Date),
    ("퇴원일", H::Date),
    ("방문일", H::Date),
    ("검사일", H::Date),
    ("접수일", H::Date),
    ("수술일", H::Date),
    ("date", H::Date),
];
const SENSITIVE_WORDS: &[&str] = &[
    "진단",
    "병명",
    "상병",
    "질병",
    "질환",
    "소득",
    "연봉",
    "급여",
    "월급",
    "성적",
    "점수",
    "학점",
    "종교",
    "장애",
    "검사결과",
    "처방",
    "병력",
    "약품",
    "치료",
    "수술명",
    "diagnosis",
];

/// A suggested role and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    /// The role.
    pub role: RoleSpec,
    /// Why, in Korean ("이름 모양 98%", "머리글 '나이'").
    pub why: String,
}

fn pii_share(name: &str, values: &[String]) -> Option<(kpii::Kind, f64)> {
    let sample: Vec<&String> = values.iter().filter(|v| !v.trim().is_empty()).take(200).collect();
    if sample.is_empty() {
        return None;
    }
    let opts = kpii::Options::default();
    let mut counts = [0usize; 13];
    for v in &sample {
        let f = kpii::scan_with_hint(v, name, &opts);
        // the whole cell is one finding of a kind (or most of it)
        if let Some(x) = f.iter().max_by_key(|x| x.end - x.start) {
            if (x.end - x.start) * 2 >= v.trim().len() {
                counts[x.kind as usize] += 1;
            }
        }
    }
    let (i, &n) = counts.iter().enumerate().max_by_key(|(_, n)| **n)?;
    (n > 0).then(|| (kpii::Kind::ALL[i], n as f64 / sample.len() as f64))
}

/// Suggest a role for a column from its header and values.
pub fn suggest(name: &str, values: &[String]) -> Suggestion {
    let h = norm_header(name);
    let pii = pii_share(name, values);
    let pct = |s: f64| format!("{:.0}%", s * 100.0);
    if let Some((k, s)) = pii {
        let strong = matches!(
            k,
            kpii::Kind::Rrn
                | kpii::Kind::Frn
                | kpii::Kind::Phone
                | kpii::Kind::Email
                | kpii::Kind::Card
                | kpii::Kind::Account
                | kpii::Kind::Passport
                | kpii::Kind::License
                | kpii::Kind::Plate
                | kpii::Kind::Ip
                | kpii::Kind::Name
        );
        if strong && s >= 0.5 {
            return Suggestion { role: RoleSpec::Identifier, why: format!("{} 모양 {}", kind_ko(k), pct(s)) };
        }
        if k == kpii::Kind::Address && s >= 0.5 && !h.contains("상세") {
            return Suggestion { role: RoleSpec::Quasi(H::Region), why: format!("주소 모양 {}: 시군구까지만 남겨요", pct(s)) };
        }
    }
    if ID_WORDS.iter().any(|w| h.contains(w)) {
        return Suggestion { role: RoleSpec::Identifier, why: format!("머리글 '{name}'") };
    }
    if let Some((_, q)) = QI_WORDS.iter().find(|(w, _)| h.contains(w)) {
        return Suggestion { role: RoleSpec::Quasi(*q), why: format!("머리글 '{name}'") };
    }
    if SENSITIVE_WORDS.iter().any(|w| h.contains(w)) {
        return Suggestion { role: RoleSpec::Sensitive, why: format!("머리글 '{name}'") };
    }
    // values that are all dates
    let filled: Vec<&String> = values.iter().filter(|v| !v.trim().is_empty()).take(200).collect();
    if !filled.is_empty() && filled.iter().all(|v| kanon::parse_date(v).is_some() && !v.trim().bytes().all(|b| b.is_ascii_digit())) {
        return Suggestion { role: RoleSpec::Quasi(H::Date), why: "값이 모두 날짜".into() };
    }
    Suggestion { role: RoleSpec::Other, why: String::new() }
}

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

// ------------------------------------------------------------------ plan

/// What the user chose: roles, the target, the node.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Sheet (default: first with rows).
    pub sheet: Option<usize>,
    /// Header row (default: guessed).
    pub header: Option<usize>,
    /// Role per column; missing columns get the suggestion.
    pub roles: Vec<Option<RoleSpec>>,
    /// Reference date for birth dates (`YYYY-MM-DD`).
    pub ref_date: Option<(i32, u32, u32)>,
    /// Ages from this up are one band ("90세 이상").
    pub age_top: Option<u32>,
    /// Smallest class.
    pub k: usize,
    /// Fewest distinct sensitive values per class.
    pub l: Option<usize>,
    /// Share of rows that may be deleted.
    pub suppress: f64,
    /// Highest level per column (by column index).
    pub max: Vec<Option<u8>>,
    /// Weight per column (by column index).
    pub weights: Vec<f64>,
    /// The chosen node (levels of the quasi columns in column order).
    pub node: Option<Vec<u8>>,
    /// Delete the rows of small classes, or star their quasi values.
    pub mode: Suppress,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            sheet: None,
            header: None,
            roles: Vec::new(),
            ref_date: None,
            age_top: None,
            k: 5,
            l: None,
            suppress: 0.01,
            max: Vec::new(),
            weights: Vec::new(),
            node: None,
            mode: Suppress::Delete,
        }
    }
}

impl Plan {
    /// The plan with another suppression limit.
    pub fn with_suppress(mut self, s: f64) -> Plan {
        self.suppress = s;
        self
    }
}

/// `YYYY-MM-DD` (or any form [`kanon::parse_date`] reads).
pub fn parse_ref_date(s: &str) -> Option<(i32, u32, u32)> {
    kanon::parse_date(s)
}

/// The plan from the page's options JSON.
pub fn plan_from_json(o: &Json) -> Result<Plan, Problem> {
    let bad = |m: &str| problem("input", m.to_string());
    let mut p =
        Plan { sheet: o.get("sheet").and_then(Json::as_usize), header: o.get("header").and_then(Json::as_usize), ..Plan::default() };
    if let Some(cs) = o.get("columns").and_then(Json::as_arr) {
        for c in cs {
            let role = match c.get("role").and_then(Json::as_str) {
                None => None,
                Some("id") => Some(RoleSpec::Identifier),
                Some("sensitive") => Some(RoleSpec::Sensitive),
                Some("other") => Some(RoleSpec::Other),
                Some("qi") => {
                    let n = c.get("mask").and_then(Json::as_usize).unwrap_or(3).min(255) as u8;
                    let h = c.get("hier").and_then(Json::as_str).and_then(|s| H::from_id(s, n)).ok_or_else(|| bad("unknown hierarchy"))?;
                    Some(RoleSpec::Quasi(h))
                }
                Some(_) => return Err(bad("unknown role")),
            };
            p.roles.push(role);
            p.max.push(c.get("max").and_then(Json::as_usize).map(|m| m.min(255) as u8));
            p.weights.push(c.get("weight").and_then(Json::as_f64).unwrap_or(1.0));
        }
    }
    if let Some(r) = o.get("ref_date").and_then(Json::as_str) {
        p.ref_date = Some(parse_ref_date(r).ok_or_else(|| bad("기준일을 YYYY-MM-DD로 적어 주세요."))?);
    }
    p.age_top = o.get("age_top").and_then(Json::as_usize).map(|a| a as u32);
    if let Some(k) = o.get("k").and_then(Json::as_usize) {
        p.k = k.max(1);
    }
    p.l = o.get("l").and_then(Json::as_usize).filter(|&l| l >= 2);
    if let Some(s) = o.get("suppress").and_then(Json::as_f64) {
        p.suppress = s.clamp(0.0, 1.0);
    }
    if let Some(n) = o.get("node").and_then(Json::as_arr) {
        p.node =
            Some(n.iter().map(|v| v.as_usize().map(|x| x.min(255) as u8)).collect::<Option<Vec<u8>>>().ok_or_else(|| bad("bad node"))?);
    }
    if o.get("mode").and_then(Json::as_str) == Some("star") {
        p.mode = Suppress::Star;
    }
    Ok(p)
}

/// A table ready for the engine: the data, the roles, the engine columns.
pub struct Prepared {
    /// The table read.
    pub data: Data,
    /// The role of each column (chosen or suggested).
    pub roles: Vec<RoleSpec>,
    /// Why each role was suggested (empty when chosen).
    pub why: Vec<String>,
    /// Engine columns, one per data column.
    pub cols: Vec<Column>,
    /// Indices of the quasi columns.
    pub qi: Vec<usize>,
    /// Birth dates that could not be turned into an age, per column index.
    pub bad_birth: Vec<(usize, usize)>,
    /// The plan.
    pub plan: Plan,
}

fn age_at(birth: (i32, u32, u32), at: (i32, u32, u32)) -> Option<i32> {
    let a = at.0 - birth.0 - i32::from((at.1, at.2) < (birth.1, birth.2));
    (0..=130).contains(&a).then_some(a)
}

/// Read the file and apply the plan's roles (suggestions where none given).
pub fn prepare(input: &[u8], plan: &Plan) -> Result<Prepared, Problem> {
    let book = read_book(input)?;
    build(data_of(&book, plan.sheet, plan.header)?, plan, true)
}

/// Roles (chosen or suggested) and engine columns for `data`. Without
/// `convert`, birth dates are not turned into ages and the engine columns
/// carry no values (for `inspect`).
fn build(data: Data, plan: &Plan, convert: bool) -> Result<Prepared, Problem> {
    let mut roles = Vec::new();
    let mut why = Vec::new();
    for c in 0..data.names.len() {
        match plan.roles.get(c).copied().flatten() {
            Some(r) => {
                roles.push(r);
                why.push(String::new());
            }
            None => {
                let s = suggest(&data.names[c], &data.cols[c]);
                roles.push(s.role);
                why.push(s.why);
            }
        }
    }
    let mut cols = Vec::new();
    let mut qi = Vec::new();
    let mut bad_birth = Vec::new();
    for c in 0..data.names.len() {
        let name = data.names[c].clone();
        let values = if convert { data.cols[c].clone() } else { Vec::new() };
        let col = match roles[c] {
            RoleSpec::Identifier => Column { name, role: Role::Identifier, values },
            RoleSpec::Sensitive => Column { name, role: Role::Sensitive, values },
            RoleSpec::Other => Column { name, role: Role::Other, values },
            RoleSpec::Quasi(H::Birth) if convert => {
                let at = plan.ref_date.ok_or_else(|| problem("input", "생년월일을 나이로 바꾸려면 기준일이 필요해요."))?;
                let mut bad = 0;
                let values = values
                    .into_iter()
                    .map(|v| match kanon::parse_date(&v).and_then(|b| age_at(b, at)) {
                        Some(a) => a.to_string(),
                        None => {
                            if !v.trim().is_empty() {
                                bad += 1;
                            }
                            v
                        }
                    })
                    .collect();
                if bad > 0 {
                    bad_birth.push((c, bad));
                }
                qi.push(c);
                Column {
                    name: format!("{name}→나이({:04}-{:02}-{:02} 기준)", at.0, at.1, at.2),
                    role: Role::Quasi(H::Birth.hierarchy(plan.age_top)),
                    values,
                }
            }
            RoleSpec::Quasi(h) => {
                qi.push(c);
                Column { name, role: Role::Quasi(h.hierarchy(plan.age_top)), values }
            }
        };
        cols.push(col);
    }
    Ok(Prepared { data, roles, why, cols, qi, bad_birth, plan: plan.clone() })
}

impl Prepared {
    fn hier(&self, c: usize) -> &Hierarchy {
        match &self.cols[c].role {
            Role::Quasi(h) => h,
            _ => unreachable!("not a quasi column"),
        }
    }
    fn h(&self, c: usize) -> H {
        match self.roles[c] {
            RoleSpec::Quasi(h) => h,
            _ => H::Keep,
        }
    }
    /// Level name of quasi column `c` at `level`.
    pub fn qi_level_name(&self, c: usize, level: u8) -> String {
        self.hier(c).level_name(level as usize)
    }
    /// The node of no generalization.
    pub fn bottom(&self) -> Vec<u8> {
        vec![0; self.qi.len()]
    }
    /// The plan's node, checked against the hierarchies.
    pub fn node(&self) -> Result<Vec<u8>, Problem> {
        let n = self.plan.node.clone().ok_or_else(|| problem("input", "고른 조합이 없어요."))?;
        if n.len() != self.qi.len() || n.iter().zip(&self.qi).any(|(&v, &c)| v as usize >= self.hier(c).levels()) {
            return Err(problem("input", "고른 조합이 열 역할과 맞지 않아요."));
        }
        Ok(n)
    }
    /// The search options of the plan.
    pub fn search_options(&self) -> SearchOptions {
        SearchOptions {
            k: self.plan.k,
            l: self.l(),
            suppress_limit: self.plan.suppress,
            max_levels: self.qi.iter().map(|&c| self.plan.max.get(c).copied().flatten()).collect(),
            weights: self.qi.iter().map(|&c| self.plan.weights.get(c).copied().unwrap_or(1.0)).collect(),
        }
    }
    /// l, only when there is a sensitive column to measure it on.
    pub fn l(&self) -> Option<usize> {
        self.plan.l.filter(|_| self.roles.contains(&RoleSpec::Sensitive))
    }
    /// Rows the suppression limit allows.
    pub fn limit_rows(&self) -> usize {
        (self.plan.suppress * self.data.rows as f64 + 1e-9).floor() as usize
    }
    /// "나이 10세, 성별 그대로, 주소 시도, 진료일 월".
    pub fn node_text(&self, node: &[u8]) -> String {
        self.qi
            .iter()
            .zip(node)
            .map(|(&c, &v)| format!("{} {}", self.data.names[c], self.hier(c).level_name(v as usize)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

// ------------------------------------------------------------------ JSON

fn f64_json(x: f64) -> String {
    if x.is_finite() {
        let s = format!("{:.6}", x);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s.is_empty() || s == "-" { "0".into() } else { s.to_string() }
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

fn risk_json(out: &mut String, r: &kanon::Risk, rows: usize) {
    let _ = write!(
        out,
        "{{\"rows\":{rows},\"classes\":{},\"unique\":{},\"below_k_rows\":{},\"below_l_classes\":{},\"avg_class\":{},\"max_risk\":{}}}",
        r.classes,
        r.unique,
        r.below_k_rows,
        r.below_l_classes,
        f64_json(r.avg_class),
        f64_json(r.max_risk)
    );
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
    let _ = write!(out, "],\"sheet\":{},\"header\":{},\"rows\":{}", data.sheet, data.header, data.rows);
    // header choices: rows that look like headers are shown, data rows are not
    out.push_str(",\"top\":[");
    let grid = &book.sheets[data.sheet].grid;
    for (i, r) in grid.iter().take(15).enumerate() {
        if i > 0 {
            out.push(',');
        }
        if header_like(r) {
            let cells: Vec<&str> = r.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).take(5).collect();
            str_arr(out, &cells);
        } else {
            out.push_str("null");
        }
    }
    out.push_str("]}");
}

fn columns_json(out: &mut String, p: &Prepared) {
    out.push('[');
    for c in 0..p.data.names.len() {
        if c > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_str(out, &p.data.names[c]);
        out.push_str(",\"role\":");
        push_str(out, p.roles[c].id());
        out.push_str(",\"hier\":");
        match p.roles[c] {
            RoleSpec::Quasi(h) => {
                push_str(out, h.id());
                if let H::Mask(n) = h {
                    let _ = write!(out, ",\"mask\":{n}");
                }
                out.push_str(",\"levels\":");
                let names: Vec<String> = (0..p.hier(c).levels()).map(|i| p.hier(c).level_name(i)).collect();
                str_arr(out, &names);
            }
            _ => out.push_str("null"),
        }
        out.push_str(",\"label\":");
        push_str(out, &p.roles[c].label());
        out.push_str(",\"why\":");
        push_str(out, &p.why[c]);
        out.push_str(",\"sample\":");
        let sample: Vec<String> = p.data.cols[c].iter().filter(|v| !v.trim().is_empty()).take(2).map(|v| peek_cell(v)).collect();
        str_arr(out, &sample);
        let filled = p.data.cols[c].iter().filter(|v| !v.trim().is_empty()).count();
        let _ = write!(out, ",\"filled\":{filled}}}");
    }
    out.push(']');
}

/// Unread values per quasi column, with what they are ("지역") and counts.
fn unknown_json(out: &mut String, p: &Prepared) {
    out.push('[');
    let mut first = true;
    for u in kanon::unknown(&p.cols) {
        if !first {
            out.push(',');
        }
        first = false;
        let _ = write!(out, "{{\"column\":{},\"name\":", u.column);
        push_str(out, &p.data.names[u.column]);
        out.push_str(",\"what\":");
        push_str(out, p.h(u.column).what());
        let _ = write!(out, ",\"count\":{},\"examples\":", u.count);
        let ex: Vec<String> = u.examples.iter().take(3).cloned().collect();
        str_arr(out, &ex);
        out.push('}');
    }
    out.push(']');
}

/// `inspect`: the file, its sheets, the columns with suggested roles.
pub fn inspect_json(input: &[u8], plan: &Plan) -> Result<String, Problem> {
    let book = read_book(input)?;
    let p = build(data_of(&book, plan.sheet, plan.header)?, plan, false)?;
    let mut out = String::from("{\"file\":");
    file_json(&mut out, &book, &p.data);
    out.push_str(",\"columns\":");
    columns_json(&mut out, &p);
    out.push('}');
    Ok(out)
}

/// Group the risky people of the bottom node by their values one level up,
/// so the page can show where they are without showing them.
fn risky_json(out: &mut String, p: &Prepared, k: usize) {
    let classes = kanon::classes(&p.cols, &p.bottom());
    // one level up for each quasi column (the value itself for 그대로/*)
    let up: Vec<usize> = p.qi.iter().map(|&c| if p.hier(c).levels() <= 2 { 0 } else { 1 }).collect();
    let mut groups: Vec<(Vec<String>, usize, usize)> = Vec::new();
    let mut index: std::collections::HashMap<Vec<String>, usize> = std::collections::HashMap::new();
    for cl in classes.iter().filter(|c| c.size < k) {
        let key: Vec<String> = cl
            .key
            .iter()
            .zip(&p.qi)
            .zip(&up)
            .map(|((v, &c), &lv)| if lv == 0 { v.clone() } else { p.hier(c).generalize(v, lv).unwrap_or_else(|| "(알 수 없음)".into()) })
            .collect();
        let i = *index.entry(key.clone()).or_insert_with(|| {
            groups.push((key, 0, 0));
            groups.len() - 1
        });
        groups[i].2 += cl.size;
        if cl.size == 1 {
            groups[i].1 += 1;
        }
    }
    groups.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)).then(a.0.cmp(&b.0)));
    out.push_str("{\"levels\":");
    let names: Vec<String> = p.qi.iter().zip(&up).map(|(&c, &lv)| p.hier(c).level_name(lv)).collect();
    str_arr(out, &names);
    let _ = write!(out, ",\"groups\":{},\"top\":[", groups.len());
    for (i, (key, uniq, below)) in groups.iter().take(10).enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"key\":");
        str_arr(out, key);
        let _ = write!(out, ",\"unique\":{uniq},\"below_k\":{below}}}");
    }
    out.push_str("]}");
}

fn qi_json(out: &mut String, p: &Prepared) {
    out.push('[');
    for (i, &c) in p.qi.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"column\":{c},\"name\":");
        push_str(out, &p.data.names[c]);
        out.push_str(",\"hier\":");
        push_str(out, p.h(c).id());
        out.push_str(",\"levels\":");
        let names: Vec<String> = (0..p.hier(c).levels()).map(|i| p.hier(c).level_name(i)).collect();
        str_arr(out, &names);
        out.push('}');
    }
    out.push(']');
}

fn common_json(out: &mut String, p: &Prepared) {
    // a common hand generalization: 나이 10세, 지역 시도, 날짜 월, the rest as is
    let node: Vec<u8> =
        p.qi.iter()
            .map(|&c| match p.h(c) {
                H::Age | H::Birth => 2,
                H::Region => 1,
                H::Date => 1,
                H::Postcode => 2,
                H::Occupation => 1,
                H::Keep | H::Mask(_) => 0,
            })
            .collect();
    let r = kanon::risk(&p.cols, &node, p.plan.k, p.l());
    out.push_str("{\"node\":");
    out.push_str(&format!("{node:?}").replace(' ', ""));
    out.push_str(",\"text\":");
    push_str(out, &p.node_text(&node));
    out.push_str(",\"risk\":");
    risk_json(out, &r, p.data.rows);
    out.push('}');
}

/// `risk`: the risk now, the riskiest groups, values that could not be read.
pub fn risk_report(p: &Prepared) -> String {
    let r = kanon::risk(&p.cols, &p.bottom(), p.plan.k, p.l());
    let mut out = String::from("{\"columns\":");
    columns_json(&mut out, p);
    out.push_str(",\"qi\":");
    qi_json(&mut out, p);
    let _ = write!(out, ",\"k\":{},\"l\":{},\"risk\":", p.plan.k, p.l().map_or("null".into(), |l| l.to_string()));
    risk_json(&mut out, &r, p.data.rows);
    out.push_str(",\"risky\":");
    risky_json(&mut out, p, p.plan.k);
    out.push_str(",\"unknown\":");
    unknown_json(&mut out, p);
    out.push_str(",\"bad_birth\":[");
    for (i, (c, n)) in p.bad_birth.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"column\":{c},\"count\":{n}}}");
    }
    out.push_str("],\"common\":");
    if p.qi.is_empty() {
        out.push_str("null");
    } else {
        common_json(&mut out, p);
    }
    out.push('}');
    out
}

/// `search`: every minimal passing node with its figures. A lattice too large
/// to search is reported in `refused` (limit some columns first), not as "no
/// candidate".
pub fn search_report(p: &Prepared) -> (String, Vec<kanon::Candidate>, Option<String>) {
    let o = p.search_options();
    let (cands, refused) = match p.qi.is_empty() {
        true => (Vec::new(), None),
        false => match kanon::try_search(&p.cols, &o) {
            Ok((c, _)) => (c, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        },
    };
    let mut out = String::from("{\"qi\":");
    qi_json(&mut out, p);
    out.push_str(",\"refused\":");
    match &refused {
        Some(m) => push_str(&mut out, m),
        None => out.push_str("null"),
    }
    let _ = write!(
        out,
        ",\"k\":{},\"l\":{},\"suppress\":{},\"limit_rows\":{},\"rows\":{},\"candidates\":[",
        o.k,
        o.l.map_or("null".into(), |l| l.to_string()),
        f64_json(o.suppress_limit),
        p.limit_rows(),
        p.data.rows
    );
    for (i, c) in cands.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"node\":{}", format!("{:?}", c.node).replace(' ', ""));
        out.push_str(",\"levels\":");
        let names: Vec<String> = p.qi.iter().zip(&c.node).map(|(&q, &v)| p.hier(q).level_name(v as usize)).collect();
        str_arr(&mut out, &names);
        let _ = write!(
            out,
            ",\"suppressed\":{},\"classes\":{},\"avg_class\":{},\"below_l_classes\":{},\"loss\":{},\"weighted_loss\":{}}}",
            c.suppressed,
            c.classes,
            f64_json(c.avg_class),
            c.below_l_classes,
            f64_json(c.loss),
            f64_json(c.weighted_loss)
        );
    }
    out.push_str("]}");
    (out, cands, refused)
}

/// Class-size bands for the bar chart: label and people in classes of that size.
pub const BANDS: &[(usize, usize, &str)] = &[
    (1, 1, "1명"),
    (2, 2, "2명"),
    (3, 4, "3~4명"),
    (5, 9, "5~9명"),
    (10, 19, "10~19명"),
    (20, 49, "20~49명"),
    (50, usize::MAX, "50명 이상"),
];

/// People per class-size band of the classes kept at `node`.
pub fn bands(p: &Prepared, node: &[u8]) -> Vec<usize> {
    let l = p.l();
    let mut v = vec![0usize; BANDS.len()];
    for c in kanon::classes(&p.cols, node) {
        if c.size < p.plan.k || l.is_some_and(|l| c.distinct < l) {
            continue;
        }
        if let Some(i) = BANDS.iter().position(|&(a, b, _)| c.size >= a && c.size <= b) {
            v[i] += c.size;
        }
    }
    v
}

/// `preview`: the chosen node's figures, a few rows before and after, the bands.
pub fn preview_report(p: &Prepared) -> Result<String, Problem> {
    let node = p.node()?;
    let r = kanon::risk(&p.cols, &node, p.plan.k, p.l());
    let t = kanon::apply(&p.cols, &node, p.plan.k, p.l(), p.plan.mode);
    let mut out = String::from("{\"node\":");
    out.push_str(&format!("{node:?}").replace(' ', ""));
    out.push_str(",\"text\":");
    push_str(&mut out, &p.node_text(&node));
    out.push_str(",\"risk\":");
    risk_json(&mut out, &r, p.data.rows);
    let _ = write!(out, ",\"removed\":{},\"mode\":", t.removed.len());
    push_str(&mut out, if p.plan.mode == Suppress::Star { "star" } else { "delete" });
    out.push_str(",\"names\":");
    let names: Vec<&str> = p.qi.iter().map(|&c| p.data.names[c].as_str()).collect();
    str_arr(&mut out, &names);
    // five rows kept, before and after, quasi columns only
    out.push_str(",\"rows\":[");
    let removed: std::collections::HashSet<usize> = t.removed.iter().copied().collect();
    let out_index: Vec<usize> = {
        // position of each kept quasi column in the output table
        let kept: Vec<usize> = (0..p.cols.len()).filter(|&c| p.roles[c] != RoleSpec::Identifier).collect();
        p.qi.iter().map(|q| kept.iter().position(|k| k == q).unwrap_or(0)).collect()
    };
    let mut shown = 0;
    let mut out_row = 0usize;
    for r in 0..p.data.rows {
        let gone = removed.contains(&r) && p.plan.mode == Suppress::Delete;
        if !gone && !removed.contains(&r) && shown < 5 {
            if shown > 0 {
                out.push(',');
            }
            let before: Vec<&str> = p.qi.iter().map(|&c| p.data.cols[c][r].as_str()).collect();
            let after: Vec<&str> = out_index.iter().map(|&i| t.rows[out_row][i].as_str()).collect();
            out.push_str("{\"before\":");
            str_arr(&mut out, &before);
            out.push_str(",\"after\":");
            str_arr(&mut out, &after);
            out.push('}');
            shown += 1;
        }
        if !gone {
            out_row += 1;
        }
    }
    out.push_str("],\"bands\":[");
    for (i, (n, (_, _, lab))) in bands(p, &node).iter().zip(BANDS).enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"label\":");
        push_str(&mut out, lab);
        let _ = write!(out, ",\"people\":{n}}}");
    }
    out.push_str("]}");
    Ok(out)
}

fn error(p: &Problem) -> Output {
    let mut meta = String::from("{\"error\":");
    push_str(&mut meta, p.code);
    meta.push_str(",\"message\":");
    push_str(&mut meta, &p.message);
    meta.push('}');
    Output { meta, data: Vec::new() }
}

/// Run an operation by name: `inspect`, `risk`, `search`, `preview`, `xlsx`,
/// `report`. `opts` is the plan as JSON ([`plan_from_json`]); `report` also
/// takes `"format": "hwpx" | "docx"`.
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|_| "options are not UTF-8".to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error(&problem("input", format!("options: {e}"))),
    };
    let plan = match plan_from_json(&o) {
        Ok(p) => p,
        Err(e) => return error(&e),
    };
    if op == "inspect" {
        return match inspect_json(input, &plan) {
            Ok(meta) => Output { meta, data: Vec::new() },
            Err(p) => error(&p),
        };
    }
    let p = match prepare(input, &plan) {
        Ok(p) => p,
        Err(e) => return error(&e),
    };
    let r: Result<Output, Problem> = match op {
        "risk" => Ok(Output { meta: risk_report(&p), data: Vec::new() }),
        "search" => Ok(Output { meta: search_report(&p).0, data: Vec::new() }),
        "preview" => preview_report(&p).map(|meta| Output { meta, data: Vec::new() }),
        "xlsx" => {
            report::processed_xlsx(&p).map(|(data, rows)| Output { meta: format!("{{\"bytes\":{},\"rows\":{rows}}}", data.len()), data })
        }
        "report" => {
            let docx = o.get("format").and_then(Json::as_str) == Some("docx");
            report::review(&p, docx).map(|data| Output { meta: format!("{{\"bytes\":{}}}", data.len()), data })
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
