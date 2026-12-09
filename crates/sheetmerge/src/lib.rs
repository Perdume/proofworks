//! sheetmerge: many Excel and CSV files into one table.
//!
//! Branch, class and monthly files that should be one list arrive as dozens of `.xlsx` and
//! `.csv` files: columns in a different order, a title row above the header in some, `연락처`
//! in one and `전화번호` in another, total rows at the bottom, CP949 next to UTF-8. This crate
//! reads them all ([`read::read_all`]: workbooks, text tables in any Korean encoding, ZIP
//! archives of both), picks the sheets and finds each header row ([`plan`]), lines the
//! columns up by name ([`Plan::alignment`]: exact, then up to spacing, case, width and a
//! bracketed unit; synonyms such as `연락처`/`전화번호` are offered as [`Plan::suggestions`]
//! for the person to confirm), lets the person join, drop and rename columns ([`Edits`]),
//! stacks the rows ([`merge`]: source column, blank and total rows left out, exact duplicates
//! removed if asked) and writes an `.xlsx` that keeps every value as it was (leading zeros,
//! long numbers) or a CSV for Excel (UTF-8 with BOM) or for older Korean programs (CP949)
//! ([`write`]).
//!
//! Engines: `tablediff` (R2-02), `xlsxread` (R2-01) through [`standin`] until it merges,
//! `hanenc`, `ooxml`, `zipkit`. The [`wasm`] module exports the operations to the offline page.
#![deny(unsafe_code)]

pub mod csv;
pub mod json;
pub mod read;
pub mod report;
pub mod standin;
pub mod wasm;

use std::borrow::Cow;

use hanenc::cp949::{self, Fallback};
use ooxml::{SheetOptions, Value, WorkbookWriter};

pub use read::{Book, Kind, Problem, Sheet, read_all};
pub use tablediff::{self, Alignment, JoinSuggestion, Table, Why};

/// Which sheets of each workbook to take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetMode {
    /// The first visible sheet of each workbook.
    #[default]
    First,
    /// Every visible sheet.
    All,
    /// The sheets called [`PlanOptions::same_name`] (by default the name most workbooks have).
    Same,
}

impl SheetMode {
    pub fn code(self) -> &'static str {
        match self {
            SheetMode::First => "first",
            SheetMode::All => "all",
            SheetMode::Same => "same",
        }
    }

    pub fn from_code(s: &str) -> Option<SheetMode> {
        Some(match s {
            "first" => SheetMode::First,
            "all" => SheetMode::All,
            "same" => SheetMode::Same,
            _ => return None,
        })
    }
}

/// How to choose the tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanOptions {
    pub sheets: SheetMode,
    /// For [`SheetMode::Same`]: the sheet name; `None` picks the name most workbooks have.
    pub same_name: Option<String>,
    /// Take hidden sheets too.
    pub include_hidden: bool,
    /// Header rows chosen by the person: `((book, sheet), row)`, 0-based.
    pub header_rows: Vec<((usize, usize), usize)>,
    /// Sheets the person left out: `(book, sheet)`.
    pub exclude: Vec<(usize, usize)>,
}

/// One table taken into the merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub book: usize,
    pub sheet: usize,
    /// 0-based grid row of the column names.
    pub header_row: usize,
    /// Columns of the sheet that are blank from top to bottom (header included) and were
    /// left out, 0-based.
    pub blank_columns: Vec<usize>,
    /// The sheet column of each table column.
    pub columns: Vec<usize>,
    /// The source name written in the source column: the file name, with the sheet name
    /// when the file gives more than one sheet.
    pub label: String,
}

impl Pick {
    /// The 1-based row number in the sheet (or record number in a text file) of data row `r`.
    pub fn sheet_row(&self, r: usize) -> usize {
        self.header_row + 2 + r
    }
}

/// The tables chosen and how their columns line up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub picks: Vec<Pick>,
    pub tables: Vec<Table>,
    /// Columns lined up by exact name, then by normalized name.
    pub alignment: Alignment,
    /// Columns that probably mean the same (`연락처` and `전화번호`) and never meet in one
    /// table: for the person to join or leave apart.
    pub suggestions: Vec<JoinSuggestion>,
    /// [`SheetMode::Same`]: the sheet name used.
    pub same_name: Option<String>,
    /// Sheets that were candidates but are empty: `(book, sheet)`.
    pub empty_sheets: Vec<(usize, usize)>,
}

/// The sheet name most workbooks have (ties: the one met first).
pub fn common_sheet_name(books: &[Book]) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for b in books.iter().filter(|b| b.kind == Kind::Xlsx) {
        let mut seen: Vec<&str> = Vec::new();
        for s in b.sheets.iter().filter(|s| !s.hidden) {
            let n = s.name.trim();
            if seen.contains(&n) {
                continue;
            }
            seen.push(n);
            match counts.iter_mut().find(|(k, _)| *k == n) {
                Some(c) => c.1 += 1,
                None => counts.push((n, 1)),
            }
        }
    }
    let best = counts.iter().map(|c| c.1).max()?;
    counts.iter().find(|c| c.1 == best).map(|c| String::from(c.0))
}

/// Chooses the tables, finds their header rows and lines up their columns.
pub fn plan(books: &[Book], o: &PlanOptions) -> Plan {
    let same_name = match o.sheets {
        SheetMode::Same => o.same_name.clone().or_else(|| common_sheet_name(books)),
        _ => None,
    };
    let mut chosen: Vec<(usize, usize)> = Vec::new();
    for (bi, b) in books.iter().enumerate() {
        let cands: Vec<usize> = (0..b.sheets.len()).filter(|&si| o.include_hidden || !b.sheets[si].hidden).collect();
        let take: Vec<usize> = match (b.kind, o.sheets) {
            (Kind::Unreadable, _) => Vec::new(),
            (Kind::Text, _) => cands,
            (Kind::Xlsx, SheetMode::First) => cands.into_iter().take(1).collect(),
            (Kind::Xlsx, SheetMode::All) => cands,
            (Kind::Xlsx, SheetMode::Same) => {
                let want = same_name.as_deref().map(str::trim).unwrap_or("");
                cands.into_iter().filter(|&si| b.sheets[si].name.trim() == want).collect()
            }
        };
        chosen.extend(take.into_iter().map(|si| (bi, si)).filter(|k| !o.exclude.contains(k)));
    }
    let mut empty_sheets = Vec::new();
    chosen.retain(|&(bi, si)| {
        let empty = books[bi].sheets[si].grid.is_empty();
        if empty {
            empty_sheets.push((bi, si));
        }
        !empty
    });
    let per_book = |bi: usize| chosen.iter().filter(|c| c.0 == bi).count();
    let mut picks = Vec::with_capacity(chosen.len());
    let mut tables = Vec::with_capacity(chosen.len());
    for &(bi, si) in &chosen {
        let b = &books[bi];
        let s = &b.sheets[si];
        let header_row = o
            .header_rows
            .iter()
            .find(|(k, _)| *k == (bi, si))
            .map(|&(_, r)| r)
            .unwrap_or(s.header_row)
            .min(s.grid.len().saturating_sub(1));
        let file = b.name.rsplit(['/', '\\']).next().unwrap_or(&b.name);
        let label = if per_book(bi) > 1 { format!("{file} / {}", s.name) } else { String::from(file) };
        let (table, columns, blank_columns) = table_of(&s.grid, header_row);
        picks.push(Pick { book: bi, sheet: si, header_row, blank_columns, columns, label });
        tables.push(table);
    }
    let headers: Vec<Vec<String>> = tables.iter().map(|t| t.header.clone()).collect();
    let alignment = tablediff::align_headers(&headers, &tablediff::AlignOptions::default());
    let suggestions = alignment.suggest_joins(tablediff::KOREAN_SYNONYMS);
    Plan { picks, tables, alignment, suggestions, same_name, empty_sheets }
}

/// The table under `header_row`, without columns that are blank all the way down; the sheet
/// column of each kept column; the blank columns.
fn table_of(grid: &[Vec<String>], header_row: usize) -> (Table, Vec<usize>, Vec<usize>) {
    let rows = &grid[header_row.min(grid.len())..];
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    fn cell(r: &[String], c: usize) -> &str {
        r.get(c).map_or("", |s| s.as_str())
    }
    let (mut keep, mut blank) = (Vec::new(), Vec::new());
    for c in 0..width {
        if rows.iter().all(|r| tablediff::is_blank(cell(r, c))) {
            blank.push(c);
        } else {
            keep.push(c);
        }
    }
    let pick = |r: &Vec<String>| keep.iter().map(|&c| String::from(cell(r, c))).collect::<Vec<String>>();
    let header = rows.first().map(|r| pick(r).into_iter().map(|h| clean_header(&h)).collect()).unwrap_or_default();
    let body = rows.iter().skip(1).map(pick).collect();
    (Table::new(header, body), keep, blank)
}

/// A header name with line breaks (`주문\n번호` from a wrapped header cell) and outer
/// spaces removed.
pub fn clean_header(h: &str) -> String {
    let joined: String = h.split(['\r', '\n']).map(str::trim).collect::<Vec<_>>().join("");
    String::from(joined.trim())
}

/// The person's changes to the column line-up, by the column numbers of
/// [`Plan::alignment`] as [`plan`] made it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edits {
    /// `(keep, other)`: column `other` goes into column `keep` (dragged onto it).
    pub joins: Vec<(usize, usize)>,
    /// Columns left out of the result.
    pub drops: Vec<usize>,
    /// New names.
    pub renames: Vec<(usize, String)>,
}

/// Applies `e` to `al` (from [`plan`]). Joins first, in order, then drops, then renames;
/// a column already joined into another is followed to it.
pub fn apply_edits(al: &mut Alignment, e: &Edits) -> Result<(), String> {
    let n = al.union.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let find = |p: &Vec<usize>, mut x: usize| {
        while p[x] != x {
            x = p[x];
        }
        x
    };
    let mut ids: Vec<usize> = (0..n).collect();
    for &(k, o) in &e.joins {
        if k >= n || o >= n {
            return Err(format!("없는 열 번호예요: {}", k.max(o)));
        }
        let (rk, ro) = (find(&parent, k), find(&parent, o));
        if rk == ro {
            continue;
        }
        let (Some(ck), Some(co)) = (ids.iter().position(|&x| x == rk), ids.iter().position(|&x| x == ro)) else {
            continue; // one of them was dropped
        };
        if let Err(tablediff::Error::JoinConflict { table, .. }) = al.join(ck, co) {
            return Err(format!(
                "'{}'와 '{}'는 같은 표({}번째)에 함께 있어서 한 열로 합칠 수 없어요.",
                al.union[ck],
                al.union[co],
                table + 1
            ));
        }
        ids.remove(co);
        parent[ro] = rk;
    }
    for &u in &e.drops {
        if u >= n {
            return Err(format!("없는 열 번호예요: {u}"));
        }
        let r = find(&parent, u);
        if let Some(c) = ids.iter().position(|&x| x == r) {
            al.drop_column(c).map_err(|err| err.to_string())?;
            ids.remove(c);
        }
    }
    for (u, name) in &e.renames {
        if *u >= n {
            return Err(format!("없는 열 번호예요: {u}"));
        }
        let r = find(&parent, *u);
        if let Some(c) = ids.iter().position(|&x| x == r) {
            al.union[c] = name.clone();
        }
    }
    Ok(())
}

/// How rows are stacked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeSettings {
    /// Put a first column with this name saying where each row came from.
    pub source_col: Option<String>,
    /// Leave out rows equal to an earlier row in every column (the source column aside).
    pub dedupe: bool,
    /// Leave out rows with every cell blank.
    pub skip_blank_rows: bool,
    /// Leave out total rows (`합계`, `소계`, … as the first filled cell).
    pub skip_total_rows: bool,
}

impl Default for MergeSettings {
    fn default() -> Self {
        MergeSettings {
            source_col: Some(String::from("출처")),
            dedupe: false,
            skip_blank_rows: true,
            skip_total_rows: true,
        }
    }
}

/// The merged table and what was left out.
#[derive(Clone, Debug)]
pub struct Merged {
    pub plan: Plan,
    /// The line-up after the person's edits.
    pub alignment: Alignment,
    pub settings: MergeSettings,
    pub result: tablediff::Merged,
    /// Data rows of each table, before anything was left out.
    pub input_rows: usize,
}

impl Merged {
    /// The columns kept as text in the `.xlsx` (0-based, in the merged table).
    pub fn text_columns(&self) -> Vec<usize> {
        let t = &self.result.table;
        let src = usize::from(self.settings.source_col.is_some());
        (0..t.width())
            .filter(|&c| {
                c < src || id_header(&t.header[c]) || t.rows.iter().any(|r| identifier_like(r.get(c).map_or("", |s| s)))
            })
            .collect()
    }
}

/// Stacks the rows of the planned tables under the edited line-up.
pub fn merge(plan: Plan, edits: &Edits, settings: &MergeSettings) -> Result<Merged, String> {
    let mut alignment = plan.alignment.clone();
    apply_edits(&mut alignment, edits)?;
    let opts = tablediff::MergeOptions {
        source_col: settings.source_col.clone(),
        source_labels: plan.picks.iter().map(|p| p.label.clone()).collect(),
        dedupe: if settings.dedupe { tablediff::Dedupe::Exact } else { tablediff::Dedupe::None },
        normalize: tablediff::Normalize::EXACT,
        skip_blank_rows: settings.skip_blank_rows,
        skip_total_rows: settings.skip_total_rows,
    };
    let result = tablediff::merge(&plan.tables, &alignment, &opts).map_err(|e| e.to_string())?;
    let input_rows = plan.tables.iter().map(|t| t.rows.len()).sum();
    Ok(Merged { plan, alignment, settings: settings.clone(), result, input_rows })
}

/// Header words that mean "an identifier made of digits": keep the column as text.
/// (`번호` and `ID` alone are left out: they usually head a running number.) Same list as
/// csvfix.
const ID_WORDS_KO: [&str; 15] = [
    "코드",
    "전화",
    "휴대",
    "핸드폰",
    "연락처",
    "우편",
    "계좌",
    "카드",
    "사번",
    "학번",
    "주민",
    "사업자",
    "송장",
    "주문번호",
    "운송장",
];
const ID_WORDS_EN: [&str; 17] = [
    "code", "zip", "zipcode", "postcode", "postal", "phone", "tel", "mobile", "fax", "account", "acct", "sku", "ean",
    "upc", "isbn", "barcode", "tracking",
];

/// Whether a header names an identifier column (`전화번호`, `우편번호`, `Customer ID`).
pub fn id_header(h: &str) -> bool {
    if ID_WORDS_KO.iter().any(|w| h.contains(w)) {
        return true;
    }
    // ASCII words, split on non-letters and on lower→upper case changes (`customerId`)
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in h.chars() {
        if c.is_ascii_alphabetic() {
            if c.is_ascii_uppercase() && prev_lower && !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            cur.push(c.to_ascii_lowercase());
            prev_lower = c.is_ascii_lowercase();
        } else {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words.iter().any(|w| ID_WORDS_EN.contains(&w.as_str()))
}

/// A value that is a code, not a quantity: digits with a leading zero (`00123`, `010…`) or
/// more digits than Excel keeps (16 and up).
pub fn identifier_like(s: &str) -> bool {
    let t = s.trim();
    let digits = !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    digits && ((t.len() > 1 && t.starts_with('0')) || t.len() > ooxml::MAX_DIGITS)
}

/// What to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// An Excel workbook that keeps every value as it was (recommended).
    #[default]
    Xlsx,
    /// CSV Excel opens with Korean intact: UTF-8 with a byte order mark, CRLF.
    ExcelCsv,
    /// CSV for older Korean programs: CP949, CRLF; characters it cannot hold are replaced and
    /// listed.
    LegacyCsv,
}

impl Target {
    pub const ALL: [Target; 3] = [Target::Xlsx, Target::ExcelCsv, Target::LegacyCsv];

    pub fn code(self) -> &'static str {
        match self {
            Target::Xlsx => "xlsx",
            Target::ExcelCsv => "excel-csv",
            Target::LegacyCsv => "legacy-csv",
        }
    }

    pub fn from_code(s: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.code() == s)
    }

    pub fn mime(self) -> &'static str {
        match self {
            Target::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            _ => "text/csv",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Target::Xlsx => ".xlsx",
            Target::ExcelCsv => " (엑셀용).csv",
            Target::LegacyCsv => " (옛 프로그램용).csv",
        }
    }
}

/// One character run the CP949 CSV could not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    /// 1-based row of the merged table (the header is row 1) and 0-based column.
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub replacement: String,
}

/// What [`write`] produced.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// `.xlsx`: cells written as numbers.
    pub numbers: usize,
    /// `.xlsx`: columns kept as text.
    pub text_columns: Vec<usize>,
    /// CP949 CSV: every run replaced.
    pub replaced: Vec<Replaced>,
    /// `.xlsx`: what had to change to fit Excel's limits.
    pub xlsx_report: Option<ooxml::Report>,
}

/// The output file name: `합친 표 (3개 파일).xlsx`.
pub fn output_name(m: &Merged, target: Target) -> String {
    let mut books: Vec<usize> = m.plan.picks.iter().map(|p| p.book).collect();
    books.dedup();
    format!("합친 표 ({}개 파일){}", books.len(), target.suffix())
}

/// The reason a row was left out, in words.
pub fn left_out_reason(m: &Merged, table: usize, row: usize) -> Option<String> {
    let r = &m.result;
    if let Some(s) = r.skipped.iter().find(|s| s.table == table && s.row == row) {
        return Some(String::from(match s.reason {
            tablediff::SkipReason::Blank => "빈 줄",
            tablediff::SkipReason::Total => "합계 줄",
        }));
    }
    r.duplicates.iter().find(|d| d.table == table && d.row == row).map(|d| {
        let p = &m.plan.picks[d.first_table];
        format!("중복 ({} {}행과 같음)", p.label, p.sheet_row(d.first_row))
    })
}

/// Writes the merged table as `target`. The `.xlsx` has the merged table on its first sheet
/// and, when rows were left out, a second sheet `빠진 줄` listing each with its source, row and
/// reason.
pub fn write(m: &Merged, target: Target) -> Output {
    let t = &m.result.table;
    let mut out = Output { mime: target.mime(), filename: output_name(m, target), ..Output::default() };
    if target == Target::Xlsx {
        let text_cols = m.text_columns();
        let mut w = WorkbookWriter::new();
        w.start_sheet(
            "합친 표",
            SheetOptions { header_rows: 1, text_columns: text_cols.clone(), autofilter: !t.header.is_empty() },
        );
        let head: Vec<Value> = t.header.iter().map(|h| text_or_empty(h)).collect();
        w.push_row(&head);
        for row in &t.rows {
            let cells: Vec<Value> = row
                .iter()
                .enumerate()
                .map(|(c, v)| {
                    if v.is_empty() {
                        Value::Empty
                    } else if !text_cols.contains(&c) && ooxml::number_shape(v).is_some() {
                        out.numbers += 1;
                        Value::Number(v)
                    } else {
                        Value::Text(v)
                    }
                })
                .collect();
            w.push_row(&cells);
        }
        let left = left_out_rows(m);
        if !left.is_empty() {
            let src = usize::from(m.settings.source_col.is_some());
            let mut header: Vec<String> = vec![String::from("출처"), String::from("원래 행"), String::from("이유")];
            header.extend(t.header[src..].iter().cloned());
            w.start_sheet(
                "빠진 줄",
                SheetOptions { header_rows: 1, text_columns: (0..header.len()).collect(), autofilter: true },
            );
            w.push_row(&header.iter().map(|h| text_or_empty(h)).collect::<Vec<_>>());
            for row in &left {
                w.push_row(&row.iter().map(|v| text_or_empty(v)).collect::<Vec<_>>());
            }
        }
        let pkg = w.finish();
        let mut z = zipkit::write::Writer::new();
        for p in &pkg.parts {
            let level = if p.data.len() > 4 << 20 { 1 } else { 6 };
            let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(level), ..Default::default() };
            z.add_file(p.name.as_bytes(), &p.data, &fo).expect("workbook parts have short names");
        }
        out.bytes = z.finish(b"");
        out.text_columns = text_cols;
        out.xlsx_report = Some(pkg.report);
        return out;
    }
    let mut text = String::new();
    let mut fields: Vec<Cow<str>> = Vec::new();
    for (r, row) in std::iter::once(&t.header).chain(t.rows.iter()).enumerate() {
        fields.clear();
        for (c, v) in row.iter().enumerate() {
            if target == Target::LegacyCsv && !v.is_ascii() {
                fields.push(Cow::Owned(legacy_value(v, |text, replacement| {
                    out.replaced.push(Replaced { row: r + 1, col: c, text, replacement });
                })));
            } else {
                fields.push(Cow::Borrowed(v));
            }
        }
        let refs: Vec<&str> = fields.iter().map(|f| f.as_ref()).collect();
        csv::write_row(&mut text, &refs, b',', "\r\n");
    }
    out.bytes = match target {
        Target::ExcelCsv => hanenc::utf8::encode_with_bom(&text),
        _ => cp949::encode(&text, Fallback::Question).bytes,
    };
    out
}

fn text_or_empty(s: &str) -> Value<'_> {
    if s.is_empty() { Value::Empty } else { Value::Text(s) }
}

/// Rows left out (blank, total, duplicate), each as source, sheet row, reason and its cells
/// under the merged columns.
pub fn left_out_rows(m: &Merged) -> Vec<Vec<String>> {
    let mut keys: Vec<(usize, usize)> = m.result.skipped.iter().map(|s| (s.table, s.row)).collect();
    keys.extend(m.result.duplicates.iter().map(|d| (d.table, d.row)));
    keys.sort_unstable();
    keys.into_iter()
        .map(|(t, r)| {
            let p = &m.plan.picks[t];
            let mut v = vec![p.label.clone(), p.sheet_row(r).to_string(), left_out_reason(m, t, r).unwrap_or_default()];
            let tab = &m.plan.tables[t];
            v.extend(m.alignment.map[t].iter().map(|c| c.map_or_else(String::new, |c| String::from(tab.cell(r, c)))));
            v
        })
        .collect()
}

/// `s` with every run CP949 cannot hold replaced by a similar character (or `?`); `seen`
/// gets each run.
pub fn legacy_value(s: &str, mut seen: impl FnMut(String, String)) -> String {
    let e = cp949::encode(s, Fallback::Similar);
    if e.unmappable.is_empty() {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    for u in e.unmappable {
        out.push_str(&s[at..u.offset]);
        out.push_str(&u.replacement);
        at = u.offset + u.text.len();
        seen(u.text, u.replacement);
    }
    out.push_str(&s[at..]);
    out
}

/// Thousands separators: 1234567 → `1,234,567`.
pub fn commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
