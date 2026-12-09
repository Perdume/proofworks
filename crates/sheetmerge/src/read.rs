//! Reading what the person dropped: Excel workbooks, CSV/TSV/TXT files in any Korean
//! encoding, and ZIP archives of those. Every file becomes a [`Book`] of [`Sheet`]s, each a
//! grid of cell strings with a guessed header row.

use crate::csv;
use xlsxread::{SheetState, Value, Workbook};

/// Largest input file (and largest archive) accepted.
pub const MAX_INPUT: usize = 200 << 20;
/// Most bytes unpacked from one workbook or archive.
pub const MAX_UNPACKED: usize = 400 << 20;
/// Most files taken from one archive.
pub const MAX_ARCHIVE_FILES: usize = 500;
/// Rows the header search looks at.
pub const HEADER_SEARCH_ROWS: usize = 30;

/// What kind of file a [`Book`] was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An Excel workbook (`.xlsx`, `.xlsm`).
    Xlsx,
    /// A text table (CSV, TSV, TXT).
    Text,
    /// A file that could not be read ([`Book::problem`] says why).
    Unreadable,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Xlsx => "xlsx",
            Kind::Text => "text",
            Kind::Unreadable => "unreadable",
        }
    }
}

/// Why a file could not be read, in words for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// A short code for programs: `empty`, `too_big`, `xls`, `encrypted`, `zip`, `not_xlsx`,
    /// `sheet`, `nested_zip`, `not_table`.
    pub code: &'static str,
    pub message: String,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem { code, message: message.into() }
}

/// One sheet (or the one table of a text file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    /// The tab name; for a text file, the file name without its extension.
    pub name: String,
    /// Hidden in Excel's tab bar.
    pub hidden: bool,
    /// Cell strings, row 0 = the sheet's first row. Trailing blank rows and columns are cut.
    pub grid: Vec<Vec<String>>,
    /// The guessed header row (0-based grid row), see [`guess_header_row`].
    pub header_row: usize,
    /// How sure the guess is: `false` when no row looked like a header and the first
    /// non-blank row was taken.
    pub header_sure: bool,
}

/// One input file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// The file name as dropped; files from an archive are `archive.zip/inner/name.csv`.
    pub name: String,
    pub kind: Kind,
    /// Text files: the encoding read (`utf-8`, `cp949`, `utf-16le`, …).
    pub encoding: Option<&'static str>,
    /// Text files: the delimiter.
    pub delimiter: Option<u8>,
    /// Text files: byte sequences that could not be decoded.
    pub decode_errors: usize,
    pub sheets: Vec<Sheet>,
    pub problem: Option<Problem>,
    /// Bytes of the file.
    pub size: usize,
}

impl Book {
    fn unreadable(name: &str, size: usize, p: Problem) -> Book {
        Book {
            name: String::from(name),
            kind: Kind::Unreadable,
            encoding: None,
            delimiter: None,
            decode_errors: 0,
            sheets: Vec::new(),
            problem: Some(p),
            size,
        }
    }
}

/// Reads every input. ZIP archives (that are not workbooks) are opened and each table file
/// in them becomes a book; anything else unreadable becomes a [`Kind::Unreadable`] book with
/// a [`Problem`], so the person sees what was left out and why.
pub fn read_all(inputs: &[(&str, &[u8])]) -> Vec<Book> {
    let mut out = Vec::new();
    for (name, bytes) in inputs {
        if is_zip(bytes) && !looks_like_workbook(bytes) {
            read_archive(name, bytes, &mut out);
        } else {
            out.push(read_file(name, bytes));
        }
    }
    out
}

fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
}

fn looks_like_workbook(b: &[u8]) -> bool {
    match zipkit::read::Archive::open(b) {
        Ok(ar) => ar.find(b"xl/workbook.xml").is_some() || ar.find(b"[Content_Types].xml").is_some(),
        Err(_) => true, // let read_file report the broken file
    }
}

/// The lower-case extension of a file name (`"csv"`), or `""`.
pub fn extension(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The file name without folders and without a table extension.
pub fn stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = base.to_ascii_lowercase();
    for ext in [".xlsx", ".xlsm", ".csv", ".tsv", ".txt", ".tab"] {
        if lower.ends_with(ext) && base.len() > ext.len() {
            return &base[..base.len() - ext.len()];
        }
    }
    if base.is_empty() { "표" } else { base }
}

fn entry_name(e: &zipkit::read::Entry) -> String {
    let raw: &[u8] = e.unicode_path().unwrap_or(&e.name);
    let s = match std::str::from_utf8(raw) {
        Ok(s) => String::from(s),
        Err(_) => hanenc::cp949::decode(raw).text,
    };
    // names zipped on a Mac are decomposed (NFD); Windows shows them broken apart
    if !s.is_ascii() && !hanenc::is_nfc(&s) { hanenc::nfc(&s) } else { s }
}

fn read_archive(name: &str, bytes: &[u8], out: &mut Vec<Book>) {
    let ar = match zipkit::read::Archive::open(bytes) {
        Ok(a) => a,
        Err(_) => {
            out.push(Book::unreadable(name, bytes.len(), problem("zip", "압축 파일이 깨져 있어 열 수 없어요.")));
            return;
        }
    };
    let mut entries: Vec<(String, &zipkit::read::Entry)> = Vec::new();
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let n = entry_name(e);
        let base = n.rsplit('/').next().unwrap_or(&n);
        // macOS resource forks, Finder files, Excel lock files
        if n.starts_with("__MACOSX/") || base.starts_with("._") || base == ".DS_Store" || base.starts_with("~$") {
            continue;
        }
        entries.push((n, e));
    }
    let mut taken = 0usize;
    let mut unpacked = 0usize;
    let before = out.len();
    for (n, e) in entries {
        let full = format!("{name}/{n}");
        let ext = extension(&n);
        if !matches!(ext.as_str(), "xlsx" | "xlsm" | "csv" | "tsv" | "txt" | "tab" | "xls" | "zip") {
            continue;
        }
        if ext == "zip" {
            out.push(Book::unreadable(
                &full,
                e.uncompressed_size as usize,
                problem("nested_zip", "압축 파일 안의 압축 파일은 열지 않아요. 따로 풀어서 넣어 주세요."),
            ));
            continue;
        }
        if taken == MAX_ARCHIVE_FILES {
            out.push(Book::unreadable(
                &full,
                0,
                problem("too_many", format!("압축 파일에서 {MAX_ARCHIVE_FILES}개까지만 읽어요.")),
            ));
            break;
        }
        taken += 1;
        match ar.extract(bytes, e, (MAX_UNPACKED - unpacked).min(MAX_INPUT)) {
            Ok(data) => {
                unpacked += data.len();
                out.push(read_file(&full, &data));
            }
            Err(zipkit::Error::Limit(_)) => out.push(Book::unreadable(
                &full,
                e.uncompressed_size as usize,
                problem("too_big", "압축을 풀면 너무 커서 읽지 않았어요."),
            )),
            Err(zipkit::Error::Unsupported(_)) => out.push(Book::unreadable(
                &full,
                e.uncompressed_size as usize,
                problem("encrypted", "암호가 걸렸거나 지원하지 않는 방식으로 압축된 파일이에요."),
            )),
            Err(_) => out.push(Book::unreadable(
                &full,
                e.uncompressed_size as usize,
                problem("zip", "압축 파일 안의 이 파일이 깨져 있어요."),
            )),
        }
    }
    if out.len() == before {
        out.push(Book::unreadable(
            name,
            bytes.len(),
            problem("not_table", "압축 파일 안에 엑셀이나 CSV 파일이 없어요."),
        ));
    }
}

/// Reads one file: a workbook if it is a ZIP package, an old `.xls` or a protected workbook
/// is reported, anything else is read as a text table.
pub fn read_file(name: &str, bytes: &[u8]) -> Book {
    if bytes.is_empty() {
        return Book::unreadable(name, 0, problem("empty", "빈 파일이에요."));
    }
    if bytes.len() > MAX_INPUT {
        return Book::unreadable(name, bytes.len(), problem("too_big", "파일이 너무 커요 (200MB까지)."));
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        // Compound File: an old .xls, or an .xlsx protected with a password
        let enc = contains_utf16(bytes, "EncryptionInfo");
        return Book::unreadable(
            name,
            bytes.len(),
            if enc {
                problem("encrypted", "암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 푼 뒤 다시 저장해 넣어 주세요.")
            } else {
                problem(
                    "xls",
                    "옛 엑셀 형식(.xls)이에요. 엑셀에서 [다른 이름으로 저장] → 'Excel 통합 문서(.xlsx)'로 저장해 넣어 주세요.",
                )
            },
        );
    }
    if is_zip(bytes) {
        return read_xlsx(name, bytes);
    }
    let ext = extension(name);
    if matches!(ext.as_str(), "xlsx" | "xlsm" | "xls") {
        return Book::unreadable(
            name,
            bytes.len(),
            problem("not_xlsx", "엑셀 파일이라고 되어 있지만 내용이 엑셀 형식이 아니에요."),
        );
    }
    if bytes.iter().take(4096).filter(|&&b| b == 0).count() > 0 && !looks_utf16(bytes) {
        return Book::unreadable(name, bytes.len(), problem("not_table", "표가 든 글자 파일이 아니에요."));
    }
    read_text(name, bytes)
}

fn looks_utf16(b: &[u8]) -> bool {
    b.starts_with(b"\xFF\xFE")
        || b.starts_with(b"\xFE\xFF")
        || matches!(
            hanenc::detect(&b[..b.len().min(4096)]).encoding,
            hanenc::Encoding::Utf16Le | hanenc::Encoding::Utf16Be
        )
}

fn contains_utf16(hay: &[u8], needle: &str) -> bool {
    let n: Vec<u8> = needle.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    hay.windows(n.len()).any(|w| w == n.as_slice())
}

fn read_text(name: &str, bytes: &[u8]) -> Book {
    let det = hanenc::detect(bytes);
    let dec = hanenc::decode_as(bytes, det.encoding);
    let lower = name.to_ascii_lowercase();
    let prefer = (lower.ends_with(".tsv") || lower.ends_with(".tab")).then_some(b'\t');
    let delimiter = csv::sniff(&dec.text, prefer);
    let mut grid = csv::parse(&dec.text, delimiter).rows;
    // a blank line reads as one empty field
    trim_grid(&mut grid);
    let (header_row, header_sure) = guess_header_row(&grid);
    Book {
        name: String::from(name),
        kind: Kind::Text,
        encoding: Some(match det.encoding {
            hanenc::Encoding::Ascii => "utf-8",
            e => e.name(),
        }),
        delimiter: Some(delimiter),
        decode_errors: dec.errors,
        sheets: vec![Sheet { name: String::from(stem(name)), hidden: false, grid, header_row, header_sure }],
        problem: None,
        size: bytes.len(),
    }
}

fn read_xlsx(name: &str, bytes: &[u8]) -> Book {
    let broken =
        || problem("zip", "엑셀 파일이 깨져 있어 읽을 수 없어요. 엑셀에서 열리는지 확인하고 다시 저장해 주세요.");
    let ar = match zipkit::read::Archive::open(bytes) {
        Ok(a) => a,
        Err(_) => return Book::unreadable(name, bytes.len(), broken()),
    };
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let n = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        // only the parts a reader needs
        if !(n.ends_with(".xml") || n.ends_with(".rels")) || n.starts_with("xl/media/") {
            continue;
        }
        match ar.extract(bytes, e, MAX_UNPACKED - total) {
            Ok(data) => {
                total += data.len();
                parts.push((n, data));
            }
            Err(zipkit::Error::Limit(_)) => {
                return Book::unreadable(name, bytes.len(), problem("too_big", "엑셀 파일 안의 내용이 너무 커요."));
            }
            Err(zipkit::Error::Unsupported(_)) => {
                return Book::unreadable(
                    name,
                    bytes.len(),
                    problem("encrypted", "이 엑셀 파일은 읽을 수 없는 방식으로 저장되어 있어요."),
                );
            }
            Err(_) => return Book::unreadable(name, bytes.len(), broken()),
        }
    }
    let get = |n: &str| parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_slice());
    if get("xl/workbook.xml").is_none() && get("_rels/.rels").is_none() {
        return Book::unreadable(
            name,
            bytes.len(),
            problem("not_xlsx", "엑셀 통합 문서(.xlsx)가 아닌 압축 파일이에요."),
        );
    }
    let wb = match Workbook::open(&get) {
        Ok(w) => w,
        Err(_) => {
            return Book::unreadable(name, bytes.len(), problem("not_xlsx", "엑셀 통합 문서의 내용을 읽지 못했어요."));
        }
    };
    let mut sheets = Vec::new();
    for info in wb.sheets() {
        let t = match wb.read(info.index) {
            Ok(t) => t,
            Err(_) => {
                return Book::unreadable(
                    name,
                    bytes.len(),
                    problem("sheet", format!("'{}' 시트를 읽지 못했어요.", info.name)),
                );
            }
        };
        let mut grid: Vec<Vec<String>> =
            t.rows.iter().map(|r| r.iter().map(|c| cell_text(&c.value, &c.display)).collect()).collect();
        trim_grid(&mut grid);
        let (header_row, header_sure) = guess_header_row(&grid);
        sheets.push(Sheet {
            name: info.name.clone(),
            hidden: info.state != SheetState::Visible,
            grid,
            header_row,
            header_sure,
        });
    }
    if sheets.is_empty() {
        return Book::unreadable(name, bytes.len(), problem("not_xlsx", "엑셀 파일에 시트가 없어요."));
    }
    Book {
        name: String::from(name),
        kind: Kind::Xlsx,
        encoding: None,
        delimiter: None,
        decode_errors: 0,
        sheets,
        problem: None,
        size: bytes.len(),
    }
}

/// Removes trailing blank cells of each row, then trailing blank rows.
pub fn trim_grid(grid: &mut Vec<Vec<String>>) {
    for r in grid.iter_mut() {
        while r.last().is_some_and(|c| c.is_empty()) {
            r.pop();
        }
    }
    while grid.last().is_some_and(|r| r.is_empty()) {
        grid.pop();
    }
}

/// The string a merged table carries for an Excel cell.
///
/// A date is taken as an ISO date (`2019-04-01`, or `2019-04-01 09:30:00` with a time of
/// day) whatever its format shows (`2019년 4월 1일`, `4/1/19`), so that one column of dates
/// from files formatted differently reads the same and sorts; a time of day alone (`09:30`),
/// text, truth values and error values are taken as Excel shows them. A number is taken as
/// Excel shows it too, except when what Excel shows is only the number
/// with thousands separators or a currency sign around it (`1,000`, `₩12,500`, `3.50`): then
/// the number itself (`1000`, `12500`, `3.5`, at most 15 significant digits) so that it stays
/// a number in the merged workbook. Zero-padded codes (`00123`), percentages and anything
/// else stay as shown.
pub fn cell_text(value: &Value, display: &str) -> String {
    match value {
        Value::Num(n, _) => {
            if !n.is_finite() || n.abs() >= 1e15 {
                return String::from(display);
            }
            let d = display.trim();
            let padded = d.len() > 1 && d.starts_with('0') && d.as_bytes()[1].is_ascii_digit();
            let padded = padded || (d.starts_with("-0") && d.len() > 2 && d.as_bytes()[2].is_ascii_digit());
            if padded {
                return String::from(display);
            }
            let bare: String = d
                .chars()
                .filter(|c| !matches!(c, ',' | '₩' | '\\' | '$' | '€' | '£' | '¥' | '원' | ' ' | '\u{a0}'))
                .collect();
            match bare.parse::<f64>() {
                Ok(v) if (v - n).abs() <= n.abs() * 1e-9 || v == *n => canonical_number(*n),
                _ => String::from(display),
            }
        }
        Value::Date { serial, iso } if *serial >= 1.0 => iso.replacen('T', " ", 1),
        Value::Empty => String::new(),
        _ => String::from(display),
    }
}

/// `n` as a plain decimal of at most 15 significant digits (Excel's precision): `1000`,
/// `3.5`, `0.1`, `-12.25`; `-0` is `0`.
pub fn canonical_number(n: f64) -> String {
    if n == 0.0 {
        return String::from("0");
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    // round to 15 significant digits, then print the shortest form of that
    let r: f64 = format!("{n:.14e}").parse().unwrap_or(n);
    let s = format!("{r}");
    if s.contains('e') { format!("{n}") } else { s }
}

/// Whether a cell reads as a value (number, amount, percentage, date or time) rather than a
/// word: header names are words.
pub fn valuelike(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    let bare: String = t
        .chars()
        .filter(|c| !matches!(c, ',' | '₩' | '\\' | '$' | '€' | '£' | '¥' | '%' | ' ' | '+' | '(' | ')'))
        .collect();
    let bare = bare.strip_suffix('원').unwrap_or(&bare);
    if !bare.is_empty() && bare.parse::<f64>().is_ok() && bare.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    // dates and times: digits with - . / : separators, at least one separator
    let digits = t.chars().filter(char::is_ascii_digit).count();
    let seps = t.chars().filter(|c| matches!(c, '-' | '.' | '/' | ':' | ' ' | 'T')).count();
    digits >= 3 && seps >= 1 && digits + seps == t.chars().count()
}

/// Guesses which row holds the column names: the first of the top [`HEADER_SEARCH_ROWS`]
/// rows that fills at least two cells and at least 60% of the table's usual width, whose
/// filled cells are all words (no numbers, amounts or dates) and all different. Title rows
/// above a table (`2024년 3월 매출 현황`), blank rows and notes are passed over that way.
/// Returns the row and whether it was found that way (`true`) or is the first non-blank row
/// for want of one (`false`).
pub fn guess_header_row(grid: &[Vec<String>]) -> (usize, bool) {
    let filled = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
    // the usual width: the widest filled count shared by at least two rows among the first 200
    let mut counts: Vec<(usize, usize)> = Vec::new();
    for r in grid.iter().take(200) {
        let f = filled(r);
        if f == 0 {
            continue;
        }
        match counts.iter_mut().find(|(n, _)| *n == f) {
            Some(c) => c.1 += 1,
            None => counts.push((f, 1)),
        }
    }
    let usual = counts
        .iter()
        .filter(|(_, k)| *k >= 2)
        .map(|(n, _)| *n)
        .max()
        .or_else(|| counts.iter().map(|(n, _)| *n).max())
        .unwrap_or(0);
    let need = 2.max((usual * 6).div_ceil(10));
    for (i, r) in grid.iter().enumerate().take(HEADER_SEARCH_ROWS) {
        let cells: Vec<&str> = r.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
        if cells.len() < need || cells.iter().any(|c| valuelike(c)) {
            continue;
        }
        let distinct = cells.iter().enumerate().all(|(k, c)| !cells[..k].contains(c));
        if distinct {
            return (i, true);
        }
    }
    let first = grid.iter().position(|r| filled(r) > 0).unwrap_or(0);
    (first, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| String::from(*s)).collect()).collect()
    }

    #[test]
    fn header_after_title_rows() {
        let grid = g(&[
            &["2024년 3월 매출 현황"],
            &[],
            &["", "작성: 영업팀"],
            &["주문번호", "상품명", "수량", "금액"],
            &["A-1", "볼펜", "3", "1,500"],
            &["A-2", "공책", "1", "2,000"],
        ]);
        assert_eq!(guess_header_row(&grid), (3, true));
    }

    #[test]
    fn header_in_first_row() {
        let grid = g(&[&["이름", "전화번호"], &["홍길동", "010-1234-5678"], &["김철수", "010-2222-3333"]]);
        assert_eq!(guess_header_row(&grid), (0, true));
    }

    #[test]
    fn no_header_takes_first_filled_row() {
        let grid = g(&[&[], &["1", "2"], &["3", "4"]]);
        assert_eq!(guess_header_row(&grid), (1, false));
    }

    #[test]
    fn numbers_from_excel() {
        let num = |n: f64| Value::Num(n, format!("{n}"));
        assert_eq!(cell_text(&num(1000.0), "1,000"), "1000");
        assert_eq!(cell_text(&num(12500.0), "₩12,500"), "12500");
        assert_eq!(cell_text(&num(3.5), "3.50"), "3.5");
        assert_eq!(cell_text(&num(123.0), "00123"), "00123");
        assert_eq!(cell_text(&num(0.5), "50%"), "50%");
        assert_eq!(cell_text(&num(0.1 + 0.2), "0.3"), "0.3");
        assert_eq!(cell_text(&num(1234567890123456.0), "1.23457E+15"), "1.23457E+15");
        assert_eq!(cell_text(&num(-0.0), "0"), "0");
        assert_eq!(canonical_number(0.30000000000000004), "0.3");
        assert_eq!(canonical_number(-12.25), "-12.25");
    }

    #[test]
    fn dates_from_excel() {
        let date = |serial: f64, iso: &str| Value::Date { serial, iso: String::from(iso) };
        assert_eq!(cell_text(&date(43556.0, "2019-04-01"), "2019년 4월 1일"), "2019-04-01");
        assert_eq!(cell_text(&date(43556.0, "2019-04-01"), "4/1/19"), "2019-04-01");
        assert_eq!(cell_text(&date(43556.5, "2019-04-01T12:00:00"), "2019-04-01 12:00"), "2019-04-01 12:00:00");
        assert_eq!(cell_text(&date(0.375, "1900-01-00T09:00:00"), "09:00"), "09:00");
    }

    #[test]
    fn valuelike_cells() {
        for v in ["1,000", "3.5", "50%", "₩1,000", "2024-03-01", "2024.03.01", "10:30", "(1,000)", "1000원"] {
            assert!(valuelike(v), "{v}");
        }
        for v in ["이름", "금액(원)", "1월", "A-1", "No.", "합계", "-", "Q1"] {
            assert!(!valuelike(v), "{v}");
        }
    }
}
