//! Reading the list: an Excel workbook (`.xlsx`, `.xlsm`), an old one (`.xls`: Excel 97-2003,
//! Excel 2003 XML, or the HTML table school and bank systems save under that name), or a
//! text table (CSV, TSV, TXT, or text pasted from Excel) in any Korean encoding.
//!
//! Cells are taken as Excel shows them (`50,000`, `2026-12-20`, `010-1234-5678` from a
//! number formatted `000-0000-0000`): that is the text the message should carry.

use crate::recipient::{Phone, check_email, check_phone};
use crate::{csv, hidden, template};

/// Largest list file accepted.
pub const MAX_INPUT: usize = 100 << 20;
/// Most bytes unpacked from one workbook.
pub const MAX_UNPACKED: usize = 300 << 20;
/// Rows the header search looks at.
pub const HEADER_SEARCH_ROWS: usize = 30;

/// One sheet: cell texts, row 0 = the sheet's first row, trailing blanks cut.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    /// Hidden in Excel's tab bar.
    pub hidden: bool,
    pub grid: Vec<Vec<String>>,
    /// The rows of `grid` Excel does not show: left out by a filter, or hidden by hand.
    pub hidden_rows: Vec<usize>,
}

/// A list file as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    pub name: String,
    /// `xlsx`, `xls`, `text`.
    pub kind: &'static str,
    /// Text tables: the encoding read (`utf-8`, `cp949`, `utf-16le`, ...).
    pub encoding: Option<&'static str>,
    pub sheets: Vec<Sheet>,
}

/// Why a file could not be read, in words for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// `empty`, `too_big`, `encrypted`, `broken`, `not_table`, `no_sheet`.
    pub code: &'static str,
    pub message: String,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem { code, message: message.into() }
}

/// The lower-case extension of a file name, or `""`.
pub fn extension(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The file name without folders and extension (`명단` for `C:\자료\명단.xlsx`).
pub fn stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s,
        _ if base.is_empty() => "명단",
        _ => base,
    }
}

/// Reads a list file.
pub fn read(name: &str, bytes: &[u8]) -> Result<Book, Problem> {
    if bytes.is_empty() {
        return Err(problem("empty", "빈 파일이에요."));
    }
    if bytes.len() > MAX_INPUT {
        return Err(problem("too_big", "파일이 너무 커요 (100MB까지)."));
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return read_xlsx(name, bytes);
    }
    let kind = xlslegacy::detect(bytes);
    if matches!(kind, xlslegacy::Kind::Cfb | xlslegacy::Kind::Biff | xlslegacy::Kind::Xml2003 | xlslegacy::Kind::Html) {
        return read_xls(name, bytes);
    }
    let ext = extension(name);
    if matches!(ext.as_str(), "xlsx" | "xlsm" | "xls") && kind != xlslegacy::Kind::Text {
        return Err(problem("not_table", "엑셀 파일이라고 되어 있지만 내용이 엑셀 형식이 아니에요."));
    }
    let utf16 = bytes.starts_with(b"\xFF\xFE")
        || bytes.starts_with(b"\xFE\xFF")
        || matches!(
            hanenc::detect(&bytes[..bytes.len().min(4096)]).encoding,
            hanenc::Encoding::Utf16Le | hanenc::Encoding::Utf16Be
        );
    if !utf16 && bytes.iter().take(4096).any(|&b| b == 0) {
        return Err(problem("not_table", "표가 든 파일이 아니에요. 엑셀(.xlsx, .xls)이나 CSV 파일을 넣어 주세요."));
    }
    Ok(read_text(name, bytes))
}

/// Reads text pasted from a spreadsheet (tab-separated) or typed as CSV.
pub fn read_pasted(text: &str) -> Book {
    let prefer = text.contains('\t').then_some(b'\t');
    let delimiter = csv::sniff(text, prefer);
    let mut grid = csv::parse(text, delimiter).rows;
    trim_grid(&mut grid);
    Book {
        name: String::from("붙여 넣은 표"),
        kind: "text",
        encoding: Some("utf-8"),
        sheets: vec![Sheet { name: String::from("붙여 넣은 표"), grid, ..Sheet::default() }],
    }
}

fn read_text(name: &str, bytes: &[u8]) -> Book {
    let det = hanenc::detect(bytes);
    let dec = hanenc::decode_as(bytes, det.encoding);
    let lower = name.to_ascii_lowercase();
    let prefer = (lower.ends_with(".tsv") || lower.ends_with(".tab")).then_some(b'\t');
    let delimiter = csv::sniff(&dec.text, prefer);
    let mut grid = csv::parse(&dec.text, delimiter).rows;
    trim_grid(&mut grid);
    Book {
        name: String::from(name),
        kind: "text",
        encoding: Some(match det.encoding {
            hanenc::Encoding::Ascii => "utf-8",
            e => e.name(),
        }),
        sheets: vec![Sheet { name: String::from(stem(name)), grid, ..Sheet::default() }],
    }
}

fn grid_of(rows: &[Vec<(String, bool)>]) -> Vec<Vec<String>> {
    let mut grid: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|(s, _)| s.clone()).collect()).collect();
    trim_grid(&mut grid);
    grid
}

fn read_xls(name: &str, bytes: &[u8]) -> Result<Book, Problem> {
    let wb = xlslegacy::open(bytes).map_err(|e| match e {
        xlslegacy::Error::Encrypted(_) => {
            problem("encrypted", "암호가 걸린 엑셀 파일이에요. 엑셀에서 암호를 푼 뒤 다시 저장해 넣어 주세요.")
        }
        _ => problem("broken", "옛 엑셀 파일(.xls)을 읽지 못했어요. 엑셀에서 '.xlsx'로 저장해 넣어 주세요."),
    })?;
    let mut sheets = Vec::new();
    for info in wb.sheets() {
        let Ok(t) = wb.read(info.index) else { continue };
        let rows: Vec<Vec<(String, bool)>> =
            t.rows.iter().map(|r| r.iter().map(|c| (c.display.clone(), false)).collect()).collect();
        sheets.push(Sheet {
            name: info.name.clone(),
            hidden: info.state != xlslegacy::SheetState::Visible,
            grid: grid_of(&rows),
            hidden_rows: hidden::xls(bytes, info.index),
        });
    }
    if sheets.is_empty() {
        return Err(problem("no_sheet", "엑셀 파일에서 시트를 찾지 못했어요."));
    }
    Ok(Book { name: String::from(name), kind: "xls", encoding: None, sheets })
}

fn read_xlsx(name: &str, bytes: &[u8]) -> Result<Book, Problem> {
    let broken =
        || problem("broken", "엑셀 파일이 깨져 있어 읽을 수 없어요. 엑셀에서 열리는지 확인하고 다시 저장해 주세요.");
    let ar = zipkit::read::Archive::open(bytes).map_err(|_| broken())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let n = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        if !(n.ends_with(".xml") || n.ends_with(".rels")) || n.starts_with("xl/media/") {
            continue;
        }
        match ar.extract(bytes, e, MAX_UNPACKED - total) {
            Ok(data) => {
                total += data.len();
                parts.push((n, data));
            }
            Err(zipkit::Error::Limit(_)) => return Err(problem("too_big", "엑셀 파일 안의 내용이 너무 커요.")),
            Err(zipkit::Error::Unsupported(_)) => {
                return Err(problem("encrypted", "이 엑셀 파일은 읽을 수 없는 방식으로 저장되어 있어요."));
            }
            Err(_) => return Err(broken()),
        }
    }
    let get = |n: &str| parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_slice());
    if get("xl/workbook.xml").is_none() && get("_rels/.rels").is_none() {
        return Err(problem("not_table", "엑셀 통합 문서(.xlsx)가 아닌 압축 파일이에요."));
    }
    let wb = xlsxread::Workbook::open(&get).map_err(|_| problem("broken", "엑셀 통합 문서의 내용을 읽지 못했어요."))?;
    let mut sheets = Vec::new();
    for info in wb.sheets() {
        let Ok(t) = wb.read(info.index) else { continue };
        let rows: Vec<Vec<(String, bool)>> =
            t.rows.iter().map(|r| r.iter().map(|c| (c.display.clone(), false)).collect()).collect();
        sheets.push(Sheet {
            name: info.name.clone(),
            hidden: info.state != xlsxread::SheetState::Visible,
            grid: grid_of(&rows),
            hidden_rows: wb.sheet_part(info.index).and_then(get).map(hidden::xlsx).unwrap_or_default(),
        });
    }
    if sheets.is_empty() {
        return Err(problem("no_sheet", "엑셀 파일에서 시트를 찾지 못했어요."));
    }
    Ok(Book { name: String::from(name), kind: "xlsx", encoding: None, sheets })
}

/// Removes trailing blank cells of each row, then trailing blank rows.
pub fn trim_grid(grid: &mut Vec<Vec<String>>) {
    for r in grid.iter_mut() {
        while r.last().is_some_and(|c| c.trim().is_empty()) {
            r.pop();
        }
    }
    while grid.last().is_some_and(|r| r.is_empty()) {
        grid.pop();
    }
}

/// Whether a cell looks like a value rather than a column name: a number, a date, a phone
/// number, an address.
fn valuelike(c: &str) -> bool {
    let c = c.trim();
    let numeric = !c.is_empty() && c.chars().all(|ch| ch.is_ascii_digit() || " ,.-/:()+".contains(ch));
    numeric && c.chars().any(|ch| ch.is_ascii_digit()) || (c.contains('@') && c.contains('.'))
}

/// Column names of lists everywhere, as the end of a header (`보호자 휴대폰`, `이메일 주소`).
const COLUMN_WORDS: &[&str] = &[
    "이름",
    "성명",
    "성함",
    "고객명",
    "회원명",
    "학생명",
    "휴대폰",
    "핸드폰",
    "휴대전화",
    "전화",
    "연락처",
    "번호",
    "메일",
    "주소",
    "학번",
    "비고",
    "name",
    "phone",
    "mobile",
    "mail",
];

/// Whether a cell is such a name, a number or a remark after it aside (`연락처2`, `휴대폰(필수)`).
fn names_column(c: &str) -> bool {
    let k = template::key(c);
    let k = k.split(['(', '（']).next().unwrap_or("").trim_end_matches(|c: char| c.is_ascii_digit());
    COLUMN_WORDS.iter().any(|w| k.ends_with(w))
}

/// Whether a cell holds somebody's number or address.
fn reaches(c: &str) -> bool {
    !matches!(check_phone(c), Phone::Bad | Phone::Empty) || check_email(c).address().is_some()
}

/// The header row of a grid (0-based) and whether it looks like one. Among the first rows,
/// those whose filled cells are at least six in ten of the usual width (and two) can be it:
/// the one with the most everyday column names, unless it holds a phone number or address
/// or stands below two rows that do (the one above it is the office's in a title). Failing
/// that the first of them, for certain when it holds no value; else, not for certain, one
/// without values above the first person, or the first. Title rows above the header are
/// skipped this way.
pub fn guess_header_row(grid: &[Vec<String>]) -> (usize, bool) {
    let filled = |r: &Vec<String>| r.iter().filter(|c| !c.trim().is_empty()).count();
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
    let need = if usual <= 1 { 1 } else { 2.max((usual * 6).div_ceil(10)) };
    let top = || grid.iter().enumerate().take(HEADER_SEARCH_ROWS);
    let people: Vec<usize> = top().filter(|(_, r)| r.iter().any(|c| reaches(c))).map(|(i, _)| i).collect();
    let person = |k: usize| people.get(k).copied().unwrap_or(usize::MAX);
    let wide: Vec<usize> = top().filter(|(_, r)| filled(r) >= need).map(|(i, _)| i).collect();
    let names = |i: usize| grid[i].iter().filter(|c| names_column(c)).count();
    let named = wide.iter().copied().filter(|&i| i < person(1) && !people.contains(&i) && names(i) > 0);
    // of equals the first (`max_by_key` gives the last)
    if let Some(i) = named.rev().max_by_key(|&i| names(i)) {
        return (i, true);
    }
    let plain = |i: usize| i < person(0) && !grid[i].iter().any(|c| valuelike(c));
    match wide[..] {
        [] => (grid.iter().position(|r| filled(r) > 0).unwrap_or(0), false),
        [i, ..] if plain(i) => (i, true),
        [i, ..] if people.is_empty() => (i, false),
        [i, ..] => (wide.iter().copied().find(|&w| plain(w)).unwrap_or(i), false),
    }
}

/// Excel's column letters for a 0-based column (`0` → `A`, `27` → `AB`).
pub fn col_letters(mut c: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The list a merge works on: one sheet, its header row and the rows below it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// The sheet used (index into the book's sheets).
    pub sheet: usize,
    /// The header row, 0-based in the sheet.
    pub header_row: usize,
    /// Whether the header row was guessed with confidence (or given).
    pub header_sure: bool,
    /// Column names: the header cells (an empty one is named by its letter, `C열`; a repeat
    /// gets ` (2)`).
    pub columns: Vec<String>,
    /// Rows below the header that have any value: (1-based sheet row, cells padded to the
    /// columns).
    pub rows: Vec<(usize, Vec<String>)>,
    /// The sheet rows (1-based) of `rows` that Excel does not show, in order.
    pub hidden: Vec<usize>,
}

/// The first visible sheet, or the first.
pub fn default_sheet(book: &Book) -> usize {
    book.sheets
        .iter()
        .position(|s| !s.hidden && !s.grid.is_empty())
        .or_else(|| book.sheets.iter().position(|s| !s.hidden))
        .unwrap_or(0)
}

/// The list of `book`: `sheet` (default: first visible), header at `header_row` (0-based;
/// default: guessed).
pub fn list(book: &Book, sheet: Option<usize>, header_row: Option<usize>) -> List {
    let si = sheet.filter(|&s| s < book.sheets.len()).unwrap_or_else(|| default_sheet(book));
    let Some(sh) = book.sheets.get(si) else { return List::default() };
    let (hr, sure) = match header_row {
        Some(h) => (h, true),
        None => guess_header_row(&sh.grid),
    };
    let head: &[String] = sh.grid.get(hr).map(Vec::as_slice).unwrap_or(&[]);
    let width = sh.grid.iter().skip(hr).map(Vec::len).max().unwrap_or(0).max(head.len());
    let mut columns: Vec<String> = Vec::with_capacity(width);
    for c in 0..width {
        let h = head.get(c).map(|s| s.trim()).unwrap_or("");
        let base = if h.is_empty() { format!("{}열", col_letters(c)) } else { h.replace(['\r', '\n'], " ") };
        let mut name = base.clone();
        let mut k = 2;
        while columns.contains(&name) {
            name = format!("{base} ({k})");
            k += 1;
        }
        columns.push(name);
    }
    let rows: Vec<(usize, Vec<String>)> = sh
        .grid
        .iter()
        .enumerate()
        .skip(hr + 1)
        .filter(|(_, r)| r.iter().any(|c| !c.trim().is_empty()))
        .map(|(i, r)| {
            let mut cells = r.clone();
            cells.resize(width, String::new());
            (i + 1, cells)
        })
        .collect();
    let listed = |line: &usize| rows.binary_search_by_key(line, |r| r.0).is_ok();
    let hidden = sh.hidden_rows.iter().map(|r| r + 1).filter(listed).collect();
    List { sheet: si, header_row: hr, header_sure: sure, columns, rows, hidden }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn header_under_a_title() {
        let grid = g(&[
            &["2026학년도 3반 학부모 명단"],
            &[],
            &["번호", "이름", "휴대폰"],
            &["1", "김민수", "010-1111-2222"],
            &["2", "이서연", "010-3333-4444"],
        ]);
        assert_eq!(guess_header_row(&grid), (2, true));
        let grid = g(&[&["1", "김민수", "010-1111-2222"], &["2", "이서연", "010-3333-4444"]]);
        assert_eq!(guess_header_row(&grid), (0, false));
    }

    #[test]
    fn header_above_the_people() {
        // dates among the column names, and a person without a phone number further down
        let grid = g(&[
            &["이름", "휴대폰", "3/5", "3/12", "3/19"],
            &["김민수", "010-1111-2222", "O", "O", "X"],
            &["이서연", "010-3333-4444", "O", "X", "O"],
            &["정다솔", "", "O", "O", "O"],
        ]);
        assert_eq!(guess_header_row(&grid), (0, true));
        let grid = g(&[&["이름", "3/5", "3/12"], &["김민수", "O", "X"], &["정다솔", "O", "O"]]);
        assert_eq!(guess_header_row(&grid), (0, true));
        // the office's number in a title row is nobody's in the list
        let grid = g(&[
            &["담당", "김선생", "전화", "02-123-4567"],
            &["번호", "이름", "반", "휴대폰"],
            &["1", "김민수", "3반", "010-1111-2222"],
            &["2", "이서연", "3반", "010-3333-4444"],
        ]);
        assert_eq!(guess_header_row(&grid), (1, true));
        // column names nobody foresaw: still the row above the people, and the page asks
        let grid = g(&[
            &["봄 학기 출석"],
            &["닉네임", "카톡", "3/5", "3/12"],
            &["별님", "010-1111-2222", "O", "X"],
            &["달님", "", "O", "O"],
            &["해님", "010-5555-6666", "O", "O"],
        ]);
        assert_eq!(guess_header_row(&grid), (1, false));
    }

    #[test]
    fn list_names_columns() {
        let book = Book {
            name: String::from("a.csv"),
            kind: "text",
            encoding: Some("utf-8"),
            sheets: vec![Sheet {
                name: String::from("a"),
                grid: g(&[&["이름", "", "이름", "x"], &["가", "1"], &[], &["나", "", "", "", "끝"]]),
                hidden_rows: vec![2, 3, 7],
                ..Sheet::default()
            }],
        };
        let l = list(&book, None, None);
        assert_eq!(l.columns, ["이름", "B열", "이름 (2)", "x", "E열"]);
        assert_eq!(l.rows.iter().map(|r| r.0).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(l.hidden, [4]);
        assert_eq!(l.rows[0].1.len(), 5);
        assert_eq!(col_letters(27), "AB");
        assert_eq!(stem("C:\\자료\\명단.xlsx"), "명단");
    }
}
