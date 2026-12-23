//! apidata (공공데이터 → 엑셀): JSON and XML answers of public data APIs to one Excel table.
//!
//! Students, researchers and civil servants download answers from 공공데이터포털
//! (data.go.kr), 서울 열린데이터광장, odcloud and the like, and want them in Excel. Online
//! converters upload the file, break nested records, lose the one record that comes as an
//! object instead of a list, and turn `01110` into `1110`. This crate is the engine of the
//! offline page `apps/apidata` and of the `apidata` command line:
//!
//! - [`read_page`] reads one answer with [`treeflat`] (UTF-8, UTF-16), first decoding it
//!   with [`hanenc`] when it is EUC-KR (CP949), as some older APIs still send;
//! - [`convert`] puts the pages of one request into one table ([`treeflat::Merged`]),
//!   leaves out and re-types the columns the person asked for, and says what is wrong
//!   (an API error explained in Korean, pages still missing for `totalCount`);
//! - [`write`] writes the table as an `.xlsx` ([`ooxml`] + [`zipkit`]): numbers as numbers,
//!   codes, leading zeros and long numbers as text, and a second sheet `정보` saying where
//!   each value came from; or as a CSV for Excel.
//!
//! ```
//! let xml = "<response><header><resultCode>00</resultCode></header><body><items>\
//!   <item><sggCd>11110</sggCd><bonbun>0123</bonbun><dealAmount>    82,500</dealAmount></item>\
//!   </items><totalCount>1</totalCount></body></response>";
//! let c = apidata::convert(&[apidata::Input { name: "trade.xml", bytes: xml.as_bytes() }], &Default::default());
//! assert!(c.ok);
//! let out = apidata::write(&c, apidata::Target::Xlsx);
//! assert_eq!(out.filename, "trade.xlsx");
//! assert_eq!(apidata::cell_out(&c.table, 0, 2).as_deref(), Some("82500")); // a number
//! assert_eq!(apidata::cell_out(&c.table, 0, 1).as_deref(), Some("0123")); // its 0 kept
//! ```
#![deny(unsafe_code)]

pub mod json;
pub mod report;
pub mod wasm;

pub use hanenc;
pub use ooxml;
pub use treeflat;
pub use zipkit;

use std::borrow::Cow;

use ooxml::{Look, SheetOptions, Value, WorkbookWriter};
use treeflat::{ApiError, Arrays, Check, ColumnKind, Header, Merged, Options, Report, Severity, Table, TextWhy};

/// One file as given: its name (for messages and the output name) and its bytes.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

/// What to make of the answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Where the records are (`response.body.items.item`, `data`, `$`); `None` finds them.
    pub path: Option<String>,
    /// What to do with an array inside a record.
    pub arrays: Arrays,
    /// Columns to leave out, by name.
    pub drops: Vec<String>,
    /// Columns to keep as text even when every value is a number, by name.
    pub as_text: Vec<String>,
}

impl Settings {
    fn options(&self) -> Options {
        Options { path: self.path.clone(), arrays: self.arrays.clone() }
    }
}

/// The file to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// An Excel workbook: numbers as numbers, codes as text, a second sheet `정보`.
    #[default]
    Xlsx,
    /// CSV for Excel: UTF-8 with a byte order mark, CRLF.
    Csv,
}

impl Target {
    pub fn from_code(s: &str) -> Option<Target> {
        match s {
            "xlsx" => Some(Target::Xlsx),
            "csv" | "excel-csv" => Some(Target::Csv),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Target::Xlsx => "xlsx",
            Target::Csv => "csv",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Target::Xlsx => ".xlsx",
            Target::Csv => ".csv",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Target::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Target::Csv => "text/csv",
        }
    }
}

/// One problem found, with the file it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The kebab-case name: [`treeflat::Check::id`], or one of this crate's own
    /// (`decoded-cp949`, `no-table`, `thousands-separators`, `numbers-as-text`,
    /// `excel-limit`, `csv-formula`, `csv-zeros`, `unknown-column`).
    pub id: &'static str,
    pub severity: Severity,
    /// What is wrong and what was done about it, in Korean.
    pub message: String,
    /// Index of the file it is about ([`Converted::pages`]); `None` for the whole table.
    pub file: Option<usize>,
    /// Line in that file (1-based), 0 for the whole file.
    pub line: u32,
    /// How many times it was seen.
    pub count: u32,
}

impl Finding {
    /// `apidata/<id>`.
    pub fn rule(&self) -> String {
        format!("apidata/{}", self.id)
    }

    fn engine(f: treeflat::Finding, file: Option<usize>) -> Finding {
        Finding { id: f.check.id(), severity: f.severity(), message: f.message, file, line: f.line, count: f.count }
    }

    fn own(id: &'static str, severity: Severity, file: Option<usize>, message: String) -> Finding {
        Finding { id, severity, message, file, line: 0, count: 1 }
    }
}

/// A column as the table has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnInfo {
    /// The path below the record: `fcstValue`, `addr.road`, `photos[0].url`.
    pub name: String,
    pub kind: ColumnKind,
    /// Why numbers stay text ([`TextWhy::about`]).
    pub why: Option<TextWhy>,
    /// Kept as text because the person asked ([`Settings::as_text`]).
    pub forced: bool,
    /// Cells with a value.
    pub filled: usize,
}

/// One answer read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub name: String,
    pub format: Option<treeflat::Format>,
    /// `utf-8`, `utf-8-bom`, `utf-16le`, `utf-16be`, or `cp949` when this crate decoded it.
    pub encoding: Option<&'static str>,
    /// The `encoding` of the XML declaration, as written.
    pub declared_encoding: Option<String>,
    /// Bytes CP949 could not decode (written as U+FFFD), when [`Page::encoding`] is `cp949`.
    pub decode_errors: usize,
    pub record_path: Option<String>,
    pub records: usize,
    pub rows: usize,
    /// The page's own columns (before the pages are put together).
    pub columns: Vec<ColumnInfo>,
    pub header: Header,
    pub api_error: Option<ApiError>,
    /// Other lists in the answer, with their lengths.
    pub candidates: Vec<(String, usize)>,
    /// No high finding: the answer was read and is data.
    pub ok: bool,
}

/// The answers put together.
#[derive(Clone, Debug)]
pub struct Converted {
    pub pages: Vec<Page>,
    /// The table to write: columns of every page joined by name, the dropped ones left out.
    pub table: Table,
    /// [`Converted::table`]'s columns, described.
    pub columns: Vec<ColumnInfo>,
    /// Columns left out ([`Settings::drops`]) that the answers had.
    pub dropped: Vec<String>,
    /// Records of every page together.
    pub records: usize,
    /// Sorted: high first, then file, then line.
    pub findings: Vec<Finding>,
    /// No high finding: every file was read and there is a table to write.
    pub ok: bool,
}

/// Reads one answer, decoding EUC-KR (CP949) first when it is not UTF-8.
pub fn read_page(name: &str, bytes: &[u8], opts: &Options) -> (Page, Table, Vec<treeflat::Finding>) {
    let first = treeflat::read(bytes, opts);
    let report = match legacy_text(bytes, &first) {
        Some((text, errors)) => {
            let mut r = treeflat::read_str(&text, opts);
            // The declaration was right: the bytes were EUC-KR and were read as such.
            r.findings.retain(|f| f.check != Check::DeclaredEncoding);
            r.declared_encoding = first.declared_encoding.clone();
            let mut p = page_of(name, r);
            p.0.encoding = Some("cp949");
            p.0.decode_errors = errors;
            return p;
        }
        None => first,
    };
    page_of(name, report)
}

/// The text of an answer saved in EUC-KR (CP949), with the bytes CP949 could not decode,
/// when treeflat refused it as not UTF-8.
fn legacy_text(bytes: &[u8], r: &Report) -> Option<(String, usize)> {
    if !r.findings.iter().any(|f| f.check == Check::NotUtf8) {
        return None;
    }
    let declared = r.declared_encoding.as_deref().is_some_and(korean_legacy);
    let d = hanenc::detect(bytes);
    let enc = match d.encoding {
        hanenc::Encoding::Cp949 | hanenc::Encoding::Mixed if declared || d.confidence >= hanenc::Confidence::Medium => {
            d.encoding
        }
        _ if declared => hanenc::Encoding::Cp949,
        _ => return None,
    };
    let dec = hanenc::decode_as(bytes, enc);
    Some((dec.text, dec.errors))
}

/// An encoding name that means EUC-KR or one of its supersets.
fn korean_legacy(name: &str) -> bool {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    matches!(n.as_str(), "euckr" | "cp949" | "ms949" | "uhc" | "windows949" | "xwindows949" | "ksc56011987" | "ksc5601")
}

fn page_of(name: &str, mut r: Report) -> (Page, Table, Vec<treeflat::Finding>) {
    for f in &mut r.findings {
        if f.check == Check::ApiError {
            if let Some(e) = &r.api_error {
                let said = if e.message.is_empty() { String::new() } else { format!(" [{}]", e.message) };
                f.message = format!("API 오류 {}: {}{said}", e.code, e.explain);
            }
        }
    }
    let table = std::mem::take(&mut r.table);
    let page = Page {
        name: String::from(name),
        format: r.format,
        encoding: r.encoding.map(|e| e.as_str()),
        declared_encoding: r.declared_encoding.clone(),
        decode_errors: 0,
        record_path: r.record_path.clone(),
        records: r.records,
        rows: table.rows.len(),
        columns: describe(&table, &[]),
        header: r.header.clone(),
        api_error: r.api_error.clone(),
        candidates: r.candidates.clone(),
        ok: r.ok(),
    };
    (page, table, r.findings)
}

/// Describes `table`'s columns; `forced` names the ones kept as text on request.
fn describe(table: &Table, forced: &[usize]) -> Vec<ColumnInfo> {
    let mut filled = vec![0usize; table.columns.len()];
    for row in &table.rows {
        for (c, cell) in row.iter().enumerate() {
            if cell.as_ref().is_some_and(|x| !x.text.is_empty()) {
                filled[c] += 1;
            }
        }
    }
    table
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| ColumnInfo {
            name: c.name.clone(),
            kind: c.kind,
            why: c.why,
            forced: forced.contains(&i),
            filled: filled[i],
        })
        .collect()
}

/// Reads every answer and puts them into one table.
pub fn convert(inputs: &[Input<'_>], settings: &Settings) -> Converted {
    let opts = settings.options();
    let mut merged = Merged::new();
    let mut pages = Vec::with_capacity(inputs.len());
    let mut own: Vec<Finding> = Vec::new();
    for (i, inp) in inputs.iter().enumerate() {
        let (page, table, findings) = read_page(inp.name, inp.bytes, &opts);
        if page.encoding == Some("cp949") {
            let lost = if page.decode_errors > 0 {
                format!(" 읽을 수 없는 바이트 {}곳은 �로 바꿨어요", page.decode_errors)
            } else {
                String::new()
            };
            let sev = if page.decode_errors > 0 { Severity::Medium } else { Severity::Low };
            own.push(Finding::own(
                "decoded-cp949",
                sev,
                Some(i),
                format!("옛 한글 방식(EUC-KR·CP949)으로 저장된 파일이라 한글로 바꿔 읽었어요.{lost}"),
            ));
        }
        merged.add(Report {
            format: page.format,
            encoding: None,
            declared_encoding: None,
            namespaces: Vec::new(),
            record_path: page.record_path.clone(),
            records: page.records,
            candidates: Vec::new(),
            header: page.header.clone(),
            api_error: page.api_error.clone(),
            table,
            findings,
        });
        pages.push(page);
    }
    let (mut table, per_page, together) = merged.finish();
    let mut findings: Vec<Finding> = per_page.into_iter().map(|(i, f)| Finding::engine(f, Some(i))).collect();
    findings.extend(together.into_iter().map(|f| Finding::engine(f, None)));
    findings.extend(own);

    // Columns kept as text on request, then the ones left out.
    let mut forced = Vec::new();
    for name in &settings.as_text {
        match table.column(name) {
            Some(c) => {
                if table.columns[c].kind == ColumnKind::Number {
                    table.columns[c].kind = ColumnKind::Text;
                    table.columns[c].why = None;
                    forced.push(name.clone());
                }
            }
            None => findings.push(Finding::own(
                "unknown-column",
                Severity::Low,
                None,
                format!("글자로 둘 열 '{name}'이(가) 표에 없어요"),
            )),
        }
    }
    let mut dropped = Vec::new();
    for name in &settings.drops {
        match table.column(name) {
            Some(c) => {
                table.columns.remove(c);
                for row in &mut table.rows {
                    row.remove(c);
                }
                dropped.push(name.clone());
            }
            None => findings.push(Finding::own(
                "unknown-column",
                Severity::Low,
                None,
                format!("뺄 열 '{name}'이(가) 표에 없어요"),
            )),
        }
    }
    let forced_at: Vec<usize> = forced.iter().filter_map(|n| table.column(n)).collect();
    let columns = describe(&table, &forced_at);
    findings.extend(thousands_separators(&table));
    let records = merged_records(&pages);
    if table.columns.is_empty() && pages.iter().all(|p| p.ok) {
        let why = if pages.iter().any(|p| p.records > 0) {
            "모든 열을 뺐어요"
        } else {
            "결과가 0건이거나 목록을 찾지 못했어요"
        };
        findings.push(Finding::own("no-table", Severity::High, None, format!("표로 만들 내용이 없어요({why})")));
    }
    findings.sort_by(|a, b| {
        b.severity.cmp(&a.severity).then(a.file.map_or(usize::MAX, |f| f).cmp(&b.file.map_or(usize::MAX, |f| f)))
    });
    let ok = !findings.iter().any(|f| f.severity == Severity::High);
    Converted { pages, table, columns, dropped, records, findings, ok }
}

/// Names the number columns with commas in them: `140,144` may be a list of bus routes too.
fn thousands_separators(table: &Table) -> Option<Finding> {
    let mut first: Vec<Option<&str>> = vec![None; table.columns.len()];
    for row in &table.rows {
        for (c, cell) in row.iter().enumerate() {
            if let Some(x) = cell.as_ref().filter(|x| x.text.contains(',')) {
                first[c].get_or_insert(x.text.trim());
            }
        }
    }
    let columns = table.columns.iter().zip(first).filter(|(c, _)| c.kind == ColumnKind::Number);
    let said: Vec<String> = columns
        .filter_map(|(c, x)| x.map(|x| format!("{}({x} → {})", c.name, treeflat::number_text(x).unwrap_or_default())))
        .collect();
    if said.is_empty() {
        return None;
    }
    let message = format!(
        "쉼표를 천 단위 구분으로 읽고 숫자로 바꾼 열이에요: {}. 여러 값을 쉼표로 이은 열이면 '글자로 두기'를 골라 주세요",
        first_five(&said)
    );
    Some(Finding::own("thousands-separators", Severity::Low, None, message))
}

/// `a, b, c, d, e 외 2개`.
fn first_five<S: AsRef<str>>(names: &[S]) -> String {
    let shown: Vec<&str> = names.iter().take(5).map(AsRef::as_ref).collect();
    let more = if names.len() > 5 { format!(" 외 {}개", names.len() - 5) } else { String::new() };
    format!("{}{more}", shown.join(", "))
}

fn merged_records(pages: &[Page]) -> usize {
    pages.iter().map(|p| p.records).sum()
}

/// The number in `text` as Excel stores and shows it exactly ([`ooxml::number_shape`]):
/// thousands separators, white space and `+` dropped, the exponent applied, trailing zeros
/// after the point dropped (`"    82,500"` → `82500`, `"0.0"` → `0`, `"1.50"` → `1.5`,
/// `"1.2e-3"` → `0.0012`). `None` when `text` is not a plain decimal number, or needs more
/// than 15 digits.
pub fn excel_number(text: &str) -> Option<String> {
    let n = treeflat::number_text(text)?;
    let (mant, exp) = match n.split_once('e') {
        Some((m, e)) => (m, e.parse::<i64>().ok()?),
        None => (n.as_str(), 0),
    };
    if !(-40..=40).contains(&exp) {
        return None;
    }
    let neg = mant.starts_with('-');
    let body = mant.trim_start_matches('-');
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let mut digits = String::with_capacity(int.len() + frac.len());
    digits.push_str(int);
    digits.push_str(frac);
    let mut point = int.len() as i64 + exp;
    let lead = digits.len() - digits.trim_start_matches('0').len();
    digits.drain(..lead);
    point -= lead as i64;
    let keep = digits.trim_end_matches('0').len();
    digits.truncate(keep);
    if digits.is_empty() {
        return Some(String::from("0"));
    }
    if !(-20..=20).contains(&point) {
        return None;
    }
    let len = digits.len() as i64;
    let mut s = String::with_capacity(digits.len() + 24);
    if neg {
        s.push('-');
    }
    if point <= 0 {
        s.push_str("0.");
        s.extend(std::iter::repeat_n('0', (-point) as usize));
        s.push_str(&digits);
    } else if point >= len {
        s.push_str(&digits);
        s.extend(std::iter::repeat_n('0', (point - len) as usize));
    } else {
        s.push_str(&digits[..point as usize]);
        s.push('.');
        s.push_str(&digits[point as usize..]);
    }
    ooxml::number_shape(&s).map(|_| s)
}

/// What one cell becomes in the output file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutCell<'a> {
    Empty,
    Text(&'a str),
    /// A canonical decimal ([`excel_number`]).
    Number(String),
    /// A value in a number column that Excel cannot hold exactly; written as text.
    NumberAsText(&'a str),
}

/// The cell at `row`, `col` as it is written: numbers of number columns canonical, the rest
/// as written.
pub fn out_cell(table: &Table, row: usize, col: usize) -> OutCell<'_> {
    let Some(cell) = table.get(row, col) else { return OutCell::Empty };
    if cell.text.is_empty() {
        return OutCell::Empty;
    }
    if table.columns[col].kind == ColumnKind::Number {
        if let Some(n) = excel_number(&cell.text) {
            return OutCell::Number(n);
        }
        if treeflat::number_text(&cell.text).is_some() {
            return OutCell::NumberAsText(&cell.text);
        }
    }
    OutCell::Text(&cell.text)
}

/// [`out_cell`] as a string (`None` for no value).
pub fn cell_out(table: &Table, row: usize, col: usize) -> Option<String> {
    match out_cell(table, row, col) {
        OutCell::Empty => None,
        OutCell::Text(t) | OutCell::NumberAsText(t) => Some(String::from(t)),
        OutCell::Number(n) => Some(n),
    }
}

/// What [`write`] produced.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub target: Target,
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Cells written as numbers.
    pub numbers: usize,
    /// Values of number columns written as text (Excel cannot hold them exactly).
    pub numbers_as_text: usize,
    /// `.xlsx`: what had to change to fit Excel's limits.
    pub xlsx_report: Option<ooxml::Report>,
    /// Findings about the file written (`excel-limit`, `csv-formula`, `csv-zeros`,
    /// `numbers-as-text`).
    pub findings: Vec<Finding>,
}

/// The output file name: the first file's name with the target's suffix (`trade.xlsx`),
/// `… 외 2개` for three files.
pub fn output_name(pages: &[Page], target: Target) -> String {
    let stem = pages.first().map(|p| stem(&p.name)).filter(|s| !s.is_empty()).unwrap_or("공공데이터");
    let stem = if stem == "-" { "공공데이터" } else { stem };
    if pages.len() > 1 {
        format!("{stem} 외 {}개{}", pages.len() - 1, target.suffix())
    } else {
        format!("{stem}{}", target.suffix())
    }
}

/// A file name without its folders and its last extension.
fn stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    }
}

/// Excel's words for a severity.
pub fn severity_ko(s: Severity) -> &'static str {
    match s {
        Severity::High => "문제",
        Severity::Medium => "주의",
        Severity::Low => "참고",
    }
}

/// What [`write`] will give, without the file: its name and type, and what Excel will not
/// take as it is (`excel-limit`; `csv-formula` and `csv-zeros` for CSV).
pub fn plan(c: &Converted, target: Target) -> Output {
    Output {
        target,
        filename: output_name(&c.pages, target),
        mime: target.mime(),
        findings: match target {
            Target::Xlsx => excel_limits(&c.table).into_iter().collect(),
            Target::Csv => csv_formulas(&c.table).into_iter().chain(csv_zeros(&c.table)).collect(),
        },
        ..Output::default()
    }
}

/// Writes the table as `target`. The `.xlsx` has the table on its first sheet `데이터` and
/// a second sheet `정보`: the files (format, where the records were, header fields, API
/// errors), the columns (number or text, and why) and every finding.
pub fn write(c: &Converted, target: Target) -> Output {
    let mut out = plan(c, target);
    if c.table.columns.is_empty() {
        return out;
    }
    match target {
        Target::Xlsx => write_xlsx(c, &mut out),
        Target::Csv => write_csv(c, &mut out),
    }
    out
}

fn say_numbers_as_text(out: &mut Output) {
    if out.numbers_as_text > 0 {
        out.findings.push(Finding::own(
            "numbers-as-text",
            Severity::Low,
            None,
            format!(
                "숫자 열의 값 {}개는 엑셀이 정확히 담을 수 없는 크기(15자리 넘음 등)라 글자로 적었어요",
                out.numbers_as_text
            ),
        ));
    }
}

/// What of the table does not fit an Excel workbook, or not on one sheet. The writer keeps
/// to the same limits; this tells before the file is there, and inside it.
fn excel_limits(t: &Table) -> Option<Finding> {
    if t.columns.is_empty() {
        return None;
    }
    let too_long = |s: &str| s.len() > ooxml::MAX_CELL_UNITS && s.encode_utf16().count() > ooxml::MAX_CELL_UNITS;
    let mut values = 0;
    let mut cut = t.columns.iter().take(ooxml::MAX_COLS).filter(|c| too_long(&c.name)).count();
    for (r, row) in t.rows.iter().enumerate() {
        for (col, cell) in row.iter().enumerate() {
            let Some(cell) = cell.as_ref().filter(|x| !x.text.is_empty()) else { continue };
            if col >= ooxml::MAX_COLS {
                values += 1;
            } else if too_long(&cell.text) && !matches!(out_cell(t, r, col), OutCell::Number(_)) {
                cut += 1;
            }
        }
    }
    let columns = t.columns.len().saturating_sub(ooxml::MAX_COLS);
    // The names take a row of every sheet.
    let sheets = t.rows.len().div_ceil(ooxml::MAX_ROWS - 1);
    let mut said = Vec::new();
    if columns > 0 {
        said.push(format!(
            "{}열까지라 뒤쪽 열 {}개(값 {}개)가 빠져요",
            commas(ooxml::MAX_COLS),
            commas(columns),
            commas(values)
        ));
    }
    if cut > 0 {
        said.push(format!("한 칸에 {}자까지라 칸 {}개는 뒤가 잘려요", commas(ooxml::MAX_CELL_UNITS), commas(cut)));
    }
    let lost = if said.is_empty() { "" } else { ". 엑셀용 CSV로 받으면 모두 남아요" };
    if sheets > 1 {
        said.push(format!("한 시트에 {}행까지라 시트 {sheets}개로 나눠요", commas(ooxml::MAX_ROWS)));
    }
    if said.is_empty() {
        return None;
    }
    let message = format!("엑셀 파일의 한도를 넘어요: {}{lost}", said.join(", "));
    Some(Finding::own("excel-limit", Severity::Medium, None, message))
}

fn write_xlsx(c: &Converted, out: &mut Output) {
    let t = &c.table;
    let text_cols: Vec<usize> = (0..t.columns.len()).filter(|&i| t.columns[i].kind == ColumnKind::Text).collect();
    let mut w = WorkbookWriter::new();
    w.start_sheet("데이터", SheetOptions { header_rows: 1, text_columns: text_cols, autofilter: true });
    let head: Vec<Value> = t.columns.iter().map(|col| Value::Text(&col.name)).collect();
    w.push_row(&head);
    for r in 0..t.rows.len() {
        let cells: Vec<OutCell> = (0..t.columns.len()).map(|col| out_cell(t, r, col)).collect();
        let values: Vec<Value> = cells
            .iter()
            .map(|x| match x {
                OutCell::Empty => Value::Empty,
                OutCell::Text(s) => Value::Text(s),
                OutCell::NumberAsText(s) => {
                    out.numbers_as_text += 1;
                    Value::Text(s)
                }
                OutCell::Number(n) => {
                    out.numbers += 1;
                    Value::Number(n)
                }
            })
            .collect();
        w.push_row(&values);
    }
    say_numbers_as_text(out);
    info_sheet(c, &out.findings, &mut w);
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    for p in &pkg.parts {
        let level = if p.data.len() > 4 << 20 { 1 } else { 6 };
        let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(level), ..Default::default() };
        z.add_file(p.name.as_bytes(), &p.data, &fo).expect("workbook parts have short names");
    }
    out.bytes = z.finish(b"");
    out.xlsx_report = Some(pkg.report);
}

/// The second sheet: files, columns, findings (`writing`: those about this file).
fn info_sheet(c: &Converted, writing: &[Finding], w: &mut WorkbookWriter) {
    let bold = Look { bold: true, text: true, ..Look::default() };
    let plain = Look { text: true, ..Look::default() };
    w.start_sheet("정보", SheetOptions { header_rows: 0, text_columns: (0..11).collect(), autofilter: false });
    let title = |w: &mut WorkbookWriter, s: &str| w.push_row_styled(&[(Value::Text(s), bold)]);
    let row = |w: &mut WorkbookWriter, cells: &[&str], look: Look| {
        let v: Vec<(Value, Look)> =
            cells.iter().map(|s| (if s.is_empty() { Value::Empty } else { Value::Text(s) }, look)).collect();
        w.push_row_styled(&v);
    };
    title(w, "파일");
    row(
        w,
        &[
            "파일",
            "형식",
            "인코딩",
            "목록 위치",
            "건수",
            "전체 건수(totalCount)",
            "페이지(pageNo)",
            "한 페이지 건수(numOfRows)",
            "결과 코드(resultCode)",
            "결과 메시지(resultMsg)",
            "오류 설명",
        ],
        bold,
    );
    for p in &c.pages {
        let h = &p.header;
        let records = p.records.to_string();
        let format = p.format.map_or("", |f| if f == treeflat::Format::Json { "JSON" } else { "XML" });
        let enc = p.encoding.map_or("", encoding_ko);
        let explain = p.api_error.as_ref().map_or("", |e| e.explain);
        row(
            w,
            &[
                &p.name,
                format,
                enc,
                p.record_path.as_deref().unwrap_or(""),
                &records,
                h.total_count.as_deref().unwrap_or(""),
                h.page_no.as_deref().unwrap_or(""),
                h.num_of_rows.as_deref().unwrap_or(""),
                h.result_code.as_deref().unwrap_or(""),
                h.result_msg.as_deref().unwrap_or(""),
                explain,
            ],
            plain,
        );
    }
    w.push_row(&[]);
    title(w, "열");
    row(w, &["열 이름", "엑셀에 적은 방식", "이유", "값 있는 칸"], bold);
    for col in &c.columns {
        let filled = col.filled.to_string();
        let kind = if col.kind == ColumnKind::Number { "숫자" } else { "글자" };
        let why = if col.forced { "글자로 두라고 고름" } else { col.why.map_or("", TextWhy::about) };
        row(w, &[&col.name, kind, why, &filled], plain);
    }
    if !c.dropped.is_empty() {
        let list = c.dropped.join(", ");
        row(w, &["뺀 열", &list], plain);
    }
    if !c.findings.is_empty() || !writing.is_empty() {
        w.push_row(&[]);
        title(w, "알림");
        row(w, &["파일", "정도", "내용"], bold);
        for f in c.findings.iter().chain(writing) {
            let file = f.file.and_then(|i| c.pages.get(i)).map_or("전체", |p| p.name.as_str());
            row(w, &[file, severity_ko(f.severity), &f.message], plain);
        }
    }
}

/// An encoding name for a person.
pub fn encoding_ko(e: &str) -> &'static str {
    match e {
        "utf-8" => "UTF-8",
        "utf-8-bom" => "UTF-8 (BOM)",
        "utf-16le" => "UTF-16 LE",
        "utf-16be" => "UTF-16 BE",
        "cp949" => "EUC-KR(CP949)",
        _ => "텍스트",
    }
}

/// The CSV has no text cells as a workbook has: Excel runs `=1+1` in it.
fn csv_text(s: &str) -> Cow<'_, str> {
    if treeflat::runs_as_formula(s) { Cow::Owned(format!("'{s}")) } else { Cow::Borrowed(s) }
}

/// Counts what [`csv_text`] marks, and names the columns.
fn csv_formulas(t: &Table) -> Option<Finding> {
    let mut marked = 0;
    let mut columns = Vec::new();
    for (col, column) in t.columns.iter().enumerate() {
        let cells = (0..t.rows.len()).filter(|&r| {
            t.get(r, col).is_some_and(|x| treeflat::runs_as_formula(&x.text))
                && !matches!(out_cell(t, r, col), OutCell::Number(_))
        });
        let n = usize::from(treeflat::runs_as_formula(&column.name)) + cells.count();
        if n > 0 {
            marked += n;
            columns.push(column.name.as_str());
        }
    }
    if columns.is_empty() {
        return None;
    }
    let message = format!(
        "엑셀이 CSV를 열 때 수식으로 실행할 글자 {}칸은 앞에 '를 붙여요: {} 열. 엑셀 파일(.xlsx)로 받으면 적힌 그대로예요",
        commas(marked),
        first_five(&columns)
    );
    Some(Finding::own("csv-formula", Severity::Low, None, message))
}

/// Names the columns whose text Excel turns into something else when it opens the CSV.
fn csv_zeros(t: &Table) -> Option<Finding> {
    let changed = t.columns.iter().filter(|col| col.why.is_some_and(|w| w != TextWhy::Mixed));
    let names: Vec<&str> = changed.map(|col| col.name.as_str()).collect();
    if names.is_empty() {
        return None;
    }
    let message = format!(
        "CSV를 엑셀에서 바로 열면 {} 열의 앞자리 0이나 긴 번호, 2024.10 같은 글자가 바뀔 수 있어요. 엑셀 파일(.xlsx)로 받으면 그대로 남아요",
        first_five(&names)
    );
    Some(Finding::own("csv-zeros", Severity::Low, None, message))
}

fn write_csv(c: &Converted, out: &mut Output) {
    let t = &c.table;
    let mut s = String::from("\u{FEFF}");
    let names: Vec<Cow<str>> = t.columns.iter().map(|col| csv_text(&col.name)).collect();
    csv_row(&mut s, &names);
    for r in 0..t.rows.len() {
        let cells: Vec<Cow<str>> = (0..t.columns.len())
            .map(|col| match out_cell(t, r, col) {
                OutCell::Empty => Cow::Borrowed(""),
                OutCell::Text(x) => csv_text(x),
                OutCell::NumberAsText(x) => {
                    out.numbers_as_text += 1;
                    csv_text(x)
                }
                OutCell::Number(n) => {
                    out.numbers += 1;
                    Cow::Owned(n)
                }
            })
            .collect();
        csv_row(&mut s, &cells);
    }
    out.bytes = s.into_bytes();
    say_numbers_as_text(out);
}

/// Appends one CSV record (RFC 4180, CRLF): a field with a comma, quote, CR or LF is quoted.
pub fn csv_row(out: &mut String, cells: &[Cow<'_, str>]) {
    for (i, c) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if c.contains([',', '"', '\r', '\n']) {
            out.push('"');
            out.push_str(&c.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(c);
        }
    }
    out.push_str("\r\n");
}

/// Thousands separators: 1234567 → `1,234,567`.
pub fn commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_numbers() {
        for (i, o) in [
            ("    82,500", Some("82500")),
            ("0.0", Some("0")),
            ("-0", Some("0")),
            ("1.50", Some("1.5")),
            ("0.05", Some("0.05")),
            ("+3", Some("3")),
            ("1e5", Some("100000")),
            ("1.2e-3", Some("0.0012")),
            ("-1.0", Some("-1")),
            ("84.97", Some("84.97")),
            ("123456789012345", Some("123456789012345")),
            ("1234567890123456", None),
            ("1e20", None),
            ("1e999999999999", None),
            ("-", None),
            ("12%", None),
            ("", None),
        ] {
            assert_eq!(excel_number(i).as_deref(), o, "{i:?}");
        }
    }

    #[test]
    fn names() {
        assert_eq!(stem("a/b/trade.xml"), "trade");
        assert_eq!(stem(".hidden"), ".hidden");
        assert_eq!(stem("C:\\x\\y.json"), "y");
        assert_eq!(stem("noext"), "noext");
        assert_eq!(commas(1234567), "1,234,567");
        assert!(korean_legacy("EUC-KR") && korean_legacy("ks_c_5601-1987") && !korean_legacy("UTF-8"));
    }
}
