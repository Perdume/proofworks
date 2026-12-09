//! csvfix: open CSV files in Excel without breaking them.
//!
//! [`load`] detects the encoding (`hanenc`), the delimiter and the header row and reads the
//! records ([`csv`]). [`analyze`] predicts what Excel does to each cell when the file is
//! opened by double-click ([`excel`]) and words it for people. [`convert`] writes one of four
//! outputs: an `.xlsx` that keeps every value exactly (`ooxml` + `zipkit`), a CSV Excel opens
//! correctly (UTF-8 with BOM), a CSV for legacy Korean systems (CP949, with every character
//! it cannot hold listed), or a plain UTF-8 CSV for the web.
//!
//! The [`wasm`] module exports the same operations to the offline web page.
#![deny(unsafe_code)]

pub mod csv;
pub mod excel;
pub mod json;
mod report;
pub mod wasm;

use std::borrow::Cow;

pub use hanenc::Encoding;
pub use hanenc::cp949::Fallback;
pub use report::{Analysis, ColReason, Column, ExcelOpen, Fact, Level, PreviewRow, Unmap, analyze};

use excel::Change;
use hanenc::cp949;
use ooxml::{SheetOptions, Value, WorkbookWriter};

/// What to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// An Excel workbook that keeps every value as written (recommended).
    Xlsx,
    /// CSV that Excel opens with Korean intact: UTF-8 with a byte order mark, CRLF.
    ExcelCsv,
    /// CSV for legacy Korean programs: CP949, CRLF; characters it cannot hold are replaced
    /// and listed.
    LegacyCsv,
    /// CSV for web services and programs: UTF-8 without a byte order mark, LF.
    WebCsv,
}

impl Target {
    pub const ALL: [Target; 4] = [Target::Xlsx, Target::ExcelCsv, Target::LegacyCsv, Target::WebCsv];

    pub fn code(self) -> &'static str {
        match self {
            Target::Xlsx => "xlsx",
            Target::ExcelCsv => "excel-csv",
            Target::LegacyCsv => "legacy-csv",
            Target::WebCsv => "web-csv",
        }
    }

    pub fn from_code(s: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.code() == s)
    }

    pub fn is_csv(self) -> bool {
        self != Target::Xlsx
    }

    /// What goes after the file name stem.
    fn suffix(self) -> &'static str {
        match self {
            Target::Xlsx => ".xlsx",
            Target::ExcelCsv => " (엑셀용).csv",
            Target::LegacyCsv => " (옛 프로그램용).csv",
            Target::WebCsv => " (UTF-8).csv",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Target::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            _ => "text/csv",
        }
    }
}

/// How to read one file. `None` means detect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileOptions {
    pub encoding: Option<Encoding>,
    pub delimiter: Option<u8>,
    pub header: Option<bool>,
    /// Columns (0-based) to keep as text in the `.xlsx`, replacing the automatic choice.
    pub text_columns: Option<Vec<usize>>,
}

/// How to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub target: Target,
    /// CSV outputs: put `'` before a value Excel would run as a formula (`=`, `+`, `-`, `@`
    /// that is not a number, or a leading tab or CR), so it shows as text.
    pub formula_guard: bool,
    /// Remove spaces (and tabs, no-break and ideographic spaces) around every value.
    pub trim: bool,
    /// Write Hangul made on a Mac (decomposed jamo) as whole syllables (Unicode NFC).
    pub nfc: bool,
    /// What the legacy CSV writes for a character CP949 cannot hold.
    pub fallback: Fallback,
    /// Rows in the preview of [`analyze`].
    pub preview_rows: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            target: Target::Xlsx,
            formula_guard: false,
            trim: false,
            nfc: true,
            fallback: Fallback::Similar,
            preview_rows: 50,
        }
    }
}

/// Line ends found in the input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineEnds {
    pub crlf: usize,
    pub lf: usize,
    pub cr: usize,
}

/// A file decoded and read into records.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub name: String,
    pub size: usize,
    pub detection: hanenc::Detection,
    /// The encoding used to decode (the detected one unless forced).
    pub encoding: Encoding,
    pub encoding_forced: bool,
    /// The file starts with the byte order mark of `encoding`.
    pub bom: bool,
    /// Byte sequences that could not be decoded (each became U+FFFD).
    pub errors: usize,
    /// 1-based line of the first of them.
    pub first_error_line: Option<usize>,
    pub delimiter: u8,
    pub delimiter_forced: bool,
    pub header: bool,
    pub header_forced: bool,
    pub table: csv::Table,
    pub line_ends: LineEnds,
    /// The text has characters outside ASCII.
    pub non_ascii: bool,
}

impl Loaded {
    /// Number of header rows (0 or 1).
    pub fn header_rows(&self) -> usize {
        usize::from(self.header && !self.table.rows.is_empty())
    }
}

/// Decodes and reads `bytes` (the contents of the file called `name`).
pub fn load(name: &str, bytes: &[u8], o: &FileOptions) -> Loaded {
    let detection = hanenc::detect(bytes);
    let encoding = o.encoding.unwrap_or(detection.encoding);
    let bom = match encoding {
        Encoding::Ascii | Encoding::Utf8 | Encoding::Mixed => bytes.starts_with(hanenc::utf8::BOM),
        Encoding::Utf16Le => bytes.starts_with(b"\xFF\xFE"),
        Encoding::Utf16Be => bytes.starts_with(b"\xFE\xFF"),
        Encoding::Cp949 => false,
    };
    let dec = hanenc::decode_as(bytes, encoding);
    let first_error_line = if dec.errors > 0 {
        dec.text.find('\u{FFFD}').map(|at| dec.text[..at].bytes().filter(|&b| b == b'\n').count() + 1)
    } else {
        None
    };
    let lower = name.to_ascii_lowercase();
    let prefer = (lower.ends_with(".tsv") || lower.ends_with(".tab")).then_some(b'\t');
    let delimiter = o.delimiter.unwrap_or_else(|| csv::sniff(&dec.text, prefer));
    let mut line_ends = LineEnds::default();
    let b = dec.text.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'\n' if i > 0 && b[i - 1] == b'\r' => line_ends.crlf += 1,
            b'\n' => line_ends.lf += 1,
            b'\r' if b.get(i + 1) != Some(&b'\n') => line_ends.cr += 1,
            _ => {}
        }
    }
    let non_ascii = !dec.text.is_ascii();
    let table = csv::parse(&dec.text, delimiter);
    let header = o.header.unwrap_or_else(|| detect_header(&table.rows));
    Loaded {
        name: String::from(name),
        size: bytes.len(),
        detection,
        encoding,
        encoding_forced: o.encoding.is_some(),
        bom,
        errors: dec.errors,
        first_error_line,
        delimiter,
        delimiter_forced: o.delimiter.is_some(),
        header,
        header_forced: o.header.is_some(),
        table,
        line_ends,
        non_ascii,
    }
}

/// Whether a value reads as a number, date, time or truth value rather than text.
fn valuelike(s: &str) -> bool {
    !s.is_empty() && !matches!(excel::reading(s).0, Change::None | Change::Formula | Change::TooLong)
}

/// Guesses whether the first record is a header: text over columns of numbers or dates votes
/// yes, a number at the top of such a column votes no; with no numeric columns, a first row
/// of distinct non-empty text is a header.
pub fn detect_header(rows: &[Vec<String>]) -> bool {
    let Some(head) = rows.first() else { return false };
    if rows.len() < 2 || head.iter().all(String::is_empty) {
        return false;
    }
    let body = &rows[1..rows.len().min(101)];
    let mut score = 0i32;
    for (j, h) in head.iter().enumerate() {
        let vals: Vec<&str> =
            body.iter().filter_map(|r| r.get(j)).map(String::as_str).filter(|s| !s.is_empty()).collect();
        if vals.is_empty() {
            continue;
        }
        let numeric = vals.iter().filter(|s| valuelike(s)).count() * 2 >= vals.len();
        if numeric {
            if h.is_empty() {
                continue;
            }
            score += if valuelike(h) { -2 } else { 2 };
        }
    }
    let filled: Vec<&String> = head.iter().filter(|h| !h.is_empty()).collect();
    let distinct = filled.iter().enumerate().all(|(i, h)| !filled[..i].contains(h));
    if !distinct {
        score -= 1;
    }
    match score.cmp(&0) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => distinct && head.iter().all(|h| !h.is_empty() && !valuelike(h)),
    }
}

/// Header words that mean "an identifier made of digits": keep the column as text.
/// (`번호` and `ID` alone are left out: they usually head a running number.)
const ID_WORDS_KO: [&str; 13] =
    ["코드", "전화", "휴대", "핸드폰", "연락처", "우편", "계좌", "카드", "사번", "학번", "주민", "사업자", "송장"];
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
                words.push(core::mem::take(&mut cur));
            }
            cur.push(c.to_ascii_lowercase());
            prev_lower = c.is_ascii_lowercase();
        } else {
            if !cur.is_empty() {
                words.push(core::mem::take(&mut cur));
            }
            prev_lower = false;
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words.iter().any(|w| ID_WORDS_EN.contains(&w.as_str()))
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{A0}' | '\u{3000}')
}

/// Whether a value has spaces around it that [`Settings::trim`] removes.
pub fn has_outer_space(s: &str) -> bool {
    s.starts_with(is_space) || s.ends_with(is_space)
}

/// Whether [`Settings::formula_guard`] puts `'` before `s`.
pub fn needs_guard(s: &str) -> bool {
    s.starts_with(['\t', '\r']) || (!s.is_empty() && excel::reading(s).0 == Change::Formula)
}

/// The value written for `s` (trim, NFC, then the formula guard on CSV targets).
pub fn output_value<'a>(s: &'a str, st: &Settings) -> Cow<'a, str> {
    let mut v = Cow::Borrowed(s);
    if st.trim {
        let t = v.trim_matches(is_space);
        if t.len() != v.len() {
            v = Cow::Owned(String::from(t));
        }
    }
    if st.nfc && !v.is_ascii() && !hanenc::is_nfc(&v) {
        v = Cow::Owned(hanenc::nfc(&v));
    }
    if st.target.is_csv() && st.formula_guard && needs_guard(&v) {
        v = Cow::Owned(format!("'{v}"));
    }
    v
}

/// The file name without a `.csv` / `.tsv` / `.txt` / `.tab` extension or folders.
pub fn stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = base.to_ascii_lowercase();
    for ext in [".csv", ".tsv", ".txt", ".tab"] {
        if lower.ends_with(ext) && base.len() > ext.len() {
            return &base[..base.len() - ext.len()];
        }
    }
    if base.is_empty() { "표" } else { base }
}

/// The columns kept as text in the `.xlsx`, and why each column is or is not.
pub fn column_plan(l: &Loaded, o: &FileOptions) -> Vec<(bool, ColReason)> {
    let a = analyze(l, &Settings { preview_rows: 0, ..Settings::default() });
    let mut plan: Vec<(bool, ColReason)> = a.columns.iter().map(|c| (c.text, c.reason)).collect();
    if let Some(forced) = &o.text_columns {
        for (i, p) in plan.iter_mut().enumerate() {
            *p = (forced.contains(&i), ColReason::Chosen);
        }
    }
    plan
}

/// One character run the legacy CSV could not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    /// Input file index.
    pub file: usize,
    /// 1-based Excel row and 0-based column.
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub replacement: String,
}

/// What [`convert`] wrote.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Per file: the `.xlsx` text columns (empty for CSV).
    pub text_columns: Vec<Vec<usize>>,
    /// Cells written as numbers in the `.xlsx`.
    pub numbers: usize,
    /// Values changed by the formula guard / trim / NFC.
    pub guarded: usize,
    pub trimmed: usize,
    pub composed: usize,
    /// Legacy CSV: runs replaced (all of them, in order).
    pub replaced: Vec<Replaced>,
    /// `.xlsx`: what had to change to fit Excel's limits.
    pub xlsx_report: Option<ooxml::Report>,
}

/// Writes `files` (name, contents, how to read) as `st.target`. Several files become one
/// workbook with a sheet each, or a ZIP of CSV files.
pub fn convert(files: &[(&str, &[u8], FileOptions)], st: &Settings) -> Output {
    let loaded: Vec<Loaded> = files.iter().map(|(n, b, o)| load(n, b, o)).collect();
    let mut out = Output { mime: st.target.mime(), ..Output::default() };
    let first = files.first().map_or("표", |f| stem(f.0));
    let base = if files.len() > 1 { format!("{first} 외 {}개", files.len() - 1) } else { String::from(first) };
    if st.target == Target::Xlsx {
        let mut w = WorkbookWriter::new();
        for (l, (_, _, o)) in loaded.iter().zip(files) {
            let plan = column_plan(l, o);
            let text_cols: Vec<usize> = plan.iter().enumerate().filter(|(_, p)| p.0).map(|(i, _)| i).collect();
            let hr = l.header_rows();
            w.start_sheet(
                stem(&l.name),
                SheetOptions { header_rows: hr, text_columns: text_cols.clone(), autofilter: hr > 0 },
            );
            let mut vals: Vec<Cow<str>> = Vec::new();
            for (r, row) in l.table.rows.iter().enumerate() {
                vals.clear();
                for s in row {
                    let v = output_value(s, st);
                    count_changes(&mut out, s, &v, st);
                    vals.push(v);
                }
                let cells: Vec<Value> = vals
                    .iter()
                    .enumerate()
                    .map(|(c, v)| {
                        if v.is_empty() {
                            Value::Empty
                        } else if r >= hr && !plan.get(c).is_some_and(|p| p.0) && ooxml::number_shape(v).is_some() {
                            out.numbers += 1;
                            Value::Number(v)
                        } else {
                            Value::Text(v)
                        }
                    })
                    .collect();
                w.push_row(&cells);
            }
            out.text_columns.push(text_cols);
        }
        let pkg = w.finish();
        let mut z = zipkit::write::Writer::new();
        for p in &pkg.parts {
            // big sheets compress at level 1: 2.6 times faster for a fifth more bytes
            let level = if p.data.len() > 4 << 20 { 1 } else { 6 };
            let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(level), ..Default::default() };
            z.add_file(p.name.as_bytes(), &p.data, &fo).expect("workbook parts have short names");
        }
        out.bytes = z.finish(b"");
        out.xlsx_report = Some(pkg.report);
        out.filename = format!("{base}.xlsx");
        return out;
    }
    let mut csvs: Vec<(String, Vec<u8>)> = Vec::new();
    for (fi, l) in loaded.iter().enumerate() {
        let eol = if st.target == Target::WebCsv { "\n" } else { "\r\n" };
        let mut text = String::new();
        let mut fields: Vec<String> = Vec::new();
        for (r, row) in l.table.rows.iter().enumerate() {
            fields.clear();
            for (c, s) in row.iter().enumerate() {
                let v = output_value(s, st);
                count_changes(&mut out, s, &v, st);
                let v = if st.target == Target::LegacyCsv && !v.is_ascii() {
                    legacy_value(&v, st.fallback, |text, replacement| {
                        out.replaced.push(Replaced { file: fi, row: r + 1, col: c, text, replacement });
                    })
                } else {
                    v.into_owned()
                };
                fields.push(v);
            }
            let refs: Vec<&str> = fields.iter().map(String::as_str).collect();
            csv::write_row(&mut text, &refs, b',', eol);
        }
        let bytes = match st.target {
            Target::ExcelCsv => hanenc::utf8::encode_with_bom(&text),
            Target::LegacyCsv => {
                let e = cp949::encode(&text, Fallback::Question);
                debug_assert!(e.unmappable.is_empty());
                e.bytes
            }
            _ => text.into_bytes(),
        };
        csvs.push((format!("{}{}", stem(&l.name), st.target.suffix()), bytes));
    }
    if csvs.len() == 1 {
        let (name, bytes) = csvs.pop().expect("one file");
        out.filename = name;
        out.bytes = bytes;
        return out;
    }
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions::default();
    let mut used: Vec<String> = Vec::new();
    for (name, bytes) in &csvs {
        let mut n = name.clone();
        let mut k = 2;
        while used.iter().any(|u| u.to_lowercase() == n.to_lowercase()) {
            n = name.replacen(".csv", &format!(" ({k}).csv"), 1);
            k += 1;
        }
        used.push(n.clone());
        z.add_file(n.as_bytes(), bytes, &fo).expect("csv names are short");
    }
    out.bytes = z.finish(b"");
    out.mime = "application/zip";
    out.filename = format!("{base}{}", st.target.suffix().replace(".csv", ".zip"));
    out
}

fn count_changes(out: &mut Output, before: &str, after: &str, st: &Settings) {
    if before == after {
        return;
    }
    let mut s = before;
    let trimmed;
    if st.trim {
        trimmed = before.trim_matches(is_space);
        if trimmed.len() != before.len() {
            out.trimmed += 1;
            s = trimmed;
        }
    }
    if st.nfc && !s.is_ascii() && !hanenc::is_nfc(s) {
        out.composed += 1;
    }
    if after.starts_with('\'') && !s.starts_with('\'') {
        out.guarded += 1;
    }
}

/// `s` with every run CP949 cannot hold replaced as `fallback` says; `seen` gets each run.
pub fn legacy_value(s: &str, fallback: Fallback, mut seen: impl FnMut(String, String)) -> String {
    let e = cp949::encode(s, fallback);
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
