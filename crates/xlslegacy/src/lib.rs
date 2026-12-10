//! Reads the three kinds of file that banks, schools and government systems hand out as
//! `.xls`, into the same tables as the workspace's `.xlsx` reader (`xlsxread`):
//!
//! - **Excel 97-2003** (BIFF8) and Excel 5.0/95 (BIFF5) binary workbooks, the `Workbook`
//!   (or `Book`) stream of a compound file ([`biff8`]);
//! - **HTML tables** saved with an `.xls` name ([`html`]), often in `euc-kr`;
//! - **Excel 2003 XML** (SpreadsheetML 2003, [`xml2003`]).
//!
//! ```
//! let page = "<html><meta charset=utf-8><table>\
//!     <tr><td>계좌</td><td style=\"mso-number-format:'\\@'\">0012345</td></tr>\
//!     <tr><td rowspan=2>입금</td><td style=\"mso-number-format:'\\#\\,\\#\\#0'\">10000</td></tr>\
//!     <tr><td>2,500</td></tr></table>";
//! assert_eq!(xlslegacy::detect(page.as_bytes()), xlslegacy::Kind::Html);
//! let wb = xlslegacy::open(page.as_bytes()).unwrap();
//! let t = wb.read(0).unwrap();
//! assert_eq!(t.rows[0][1].display, "0012345");          // text stays text: zeros kept
//! assert_eq!(t.rows[1][1].display, "10,000");           // a number through its format
//! assert_eq!(t.rows[2][1].display, "2,500");            // next to the merged 입금 cell
//! assert_eq!(t.merged[0], xlslegacy::Range { first_row: 1, first_col: 0, last_row: 2, last_col: 0 });
//! ```
//!
//! [`Workbook`], [`Table`], [`Cell`], [`Value`], [`Range`], [`SheetInfo`] and
//! [`SheetState`] have the field names and meanings of `xlsxread`'s types, so a product
//! that reads `.xlsx` with `xlsxread` converts these with one function and handles both.
//! The number formats, dates and the text a cell shows come from the same code
//! (`numfmt`, `date`, `dec` are copies of `xlsxread`'s, checked by `make verify-full`).
//!
//! Damaged or hostile files give an [`Error`], never a panic; every step is linear in the
//! input, and [`Limits`] bound the cells and text a sheet may produce.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod biff8;
pub mod cfb;
pub mod date;
mod dec;
pub mod formula;
pub mod html;
pub mod numfmt;
pub mod text;
pub mod xml;
pub mod xml2003;

pub use dec::general;
pub use numfmt::NumFmt;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// What kind of file the bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A compound file (MS-CFB, `D0 CF 11 E0 A1 B1 1A E1`): a binary Excel 97-2003 or
    /// 5.0/95 workbook, or a password-protected `.xlsx` (which is also a compound file).
    Cfb,
    /// A bare BIFF record stream (starts with a `BOF` record), as some old tools write.
    Biff,
    /// Excel 2003 XML (SpreadsheetML 2003).
    Xml2003,
    /// An HTML page (a `<table>` saved with an `.xls` name).
    Html,
    /// A ZIP file: an `.xlsx` (read it with `xlsxread`) or another package.
    Zip,
    /// Plain text with tabs or commas (a CSV or TSV saved with an `.xls` name).
    Text,
    /// None of these.
    Unknown,
}

impl Kind {
    /// A short name: `cfb`, `biff`, `xml2003`, `html`, `zip`, `text`, `unknown`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Cfb => "cfb",
            Kind::Biff => "biff",
            Kind::Xml2003 => "xml2003",
            Kind::Html => "html",
            Kind::Zip => "zip",
            Kind::Text => "text",
            Kind::Unknown => "unknown",
        }
    }
}

const CFB_SIG: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

/// Tells the kind of file from its first bytes (at most 64 KiB are looked at).
///
/// A byte order mark, leading white space and, for UTF-16 text, the zero bytes are
/// skipped first. XML that names the `urn:schemas-microsoft-com:office:spreadsheet`
/// namespace (or has a `<Workbook>` root with a `mso-application progid="Excel.Sheet"`
/// instruction) is [`Kind::Xml2003`]; markup with `<html`, `<table`, `<!doctype` or a
/// `<meta>` near the start is [`Kind::Html`].
pub fn detect(bytes: &[u8]) -> Kind {
    if bytes.len() >= 8 && bytes[..8] == CFB_SIG {
        return Kind::Cfb;
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        return Kind::Zip;
    }
    if biff8::looks_like_bof(bytes) {
        return Kind::Biff;
    }
    let window = &bytes[..bytes.len().min(65536)];
    // UTF-16 text: keep every byte that is not zero (enough to find ASCII markup)
    let narrowed: Vec<u8>;
    let mut head: &[u8] = window;
    let utf16 = matches!(head, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] | [b'<', 0, ..] | [0, b'<', ..]);
    if utf16 {
        narrowed = head.iter().copied().filter(|&b| b != 0 && b != 0xFF && b != 0xFE).collect();
        head = &narrowed;
    }
    if let [0xEF, 0xBB, 0xBF, rest @ ..] = head {
        head = rest;
    }
    let start = head.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(head.len());
    let head = &head[start..];
    let lower_has = |n: &[u8]| contains_ci(head, n);
    if head.starts_with(b"<?xml") || head.starts_with(b"<Workbook") || head.starts_with(b"<ss:Workbook") {
        if lower_has(b"urn:schemas-microsoft-com:office:spreadsheet") || lower_has(b"progid=\"excel.sheet\"") {
            return Kind::Xml2003;
        }
        if !lower_has(b"<html") && !lower_has(b"<table") {
            return Kind::Unknown;
        }
        return Kind::Html;
    }
    if head.first() == Some(&b'<') {
        if lower_has(b"<html")
            || lower_has(b"<table")
            || lower_has(b"<!doctype html")
            || lower_has(b"<meta")
            || lower_has(b"<body")
        {
            return Kind::Html;
        }
        return Kind::Unknown;
    }
    if lower_has(b"<table") && lower_has(b"<tr") {
        return Kind::Html;
    }
    // text: printable, with a tab or a comma on the first line
    let first_line = head.split(|&b| b == b'\n').next().unwrap_or(&[]);
    let printable = head.iter().take(4096).all(|&b| b >= 0x20 || matches!(b, b'\t' | b'\r' | b'\n'));
    if !head.is_empty() && printable && (first_line.contains(&b'\t') || first_line.contains(&b',')) {
        return Kind::Text;
    }
    Kind::Unknown
}

/// Why a workbook or sheet could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is protected with a password: an Excel 97-2003 workbook with a
    /// `FILEPASS` record (the text names the method, such as `RC4 CryptoAPI`), or an
    /// encrypted `.xlsx` (`EncryptionInfo` and `EncryptedPackage` streams).
    Encrypted(&'static str),
    /// Not a kind this engine reads (the text says what it is, such as an `.xlsx`, a
    /// CSV, or an Excel 2.x-4.0 file).
    Unsupported(String),
    /// A compound file or BIFF record structure that is damaged: what is wrong.
    Damaged(String),
    /// A stream or part the workbook needs is missing (`Workbook` in a compound file).
    Missing(String),
    /// Malformed XML in an Excel 2003 XML file: what is wrong, where.
    Xml(String),
    /// Over a [`Limits`] bound.
    Limit(&'static str),
    /// No sheet with this index.
    NoSheet(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Encrypted(how) => write!(f, "the workbook is protected with a password ({how})"),
            Error::Unsupported(what) => write!(f, "not a workbook this reader reads: {what}"),
            Error::Damaged(what) => write!(f, "damaged workbook: {what}"),
            Error::Missing(p) => write!(f, "the file has no {p}"),
            Error::Xml(e) => write!(f, "damaged XML: {e}"),
            Error::Limit(w) => write!(f, "over the limit: {w}"),
            Error::NoSheet(i) => write!(f, "no sheet {i}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Whether a sheet shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetState {
    /// Shown as a tab.
    Visible,
    /// Hidden; Excel's Unhide lists it.
    Hidden,
    /// Hidden so that only a macro can show it.
    VeryHidden,
}

/// A sheet of the workbook, in tab order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo {
    /// The tab's name.
    pub name: String,
    /// Shown or hidden.
    pub state: SheetState,
    /// Position among the tabs, from 0; the argument of [`Workbook::read`].
    pub index: usize,
}

/// A cell's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// No value (also a formula with no cached result).
    Empty,
    /// Text.
    Str(String),
    /// A number and its text: the digits written in the file (HTML, Excel 2003 XML), or
    /// for a binary workbook the shortest text that reads back as the same number
    /// (`0.1`, `45306`, `1.2345678901234567E+20`), as an `.xlsx` would hold it.
    Num(f64, String),
    /// TRUE or FALSE.
    Bool(bool),
    /// An error value such as `#N/A` or `#DIV/0!`.
    Err(String),
    /// A number shown through a date or time format, within Excel's dates
    /// (1900-01-00 to 9999-12-31).
    Date {
        /// Excel serial day number (in the workbook's date system).
        serial: f64,
        /// `YYYY-MM-DD`, or `YYYY-MM-DDTHH:MM:SS` when the time (to the second) is not
        /// midnight. Day 0 of the 1900 system is `1900-01-00` and day 60 `1900-02-29`, as
        /// Excel shows them.
        iso: String,
    },
}

/// One cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Its value.
    pub value: Value,
    /// The text Excel shows for it: the value through the cell's number format.
    pub display: String,
    /// The formula without the leading `=`, if the cell has one and the file keeps its
    /// text (`value` is its cached result).
    pub formula: Option<String>,
}

impl Cell {
    /// An empty cell.
    pub fn empty() -> Cell {
        Cell { value: Value::Empty, display: String::new(), formula: None }
    }
}

/// A rectangle of cells, 0-based and inclusive (A1:B2 is rows 0..=1, columns 0..=1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// Top row.
    pub first_row: usize,
    /// Left column.
    pub first_col: usize,
    /// Bottom row.
    pub last_row: usize,
    /// Right column.
    pub last_col: usize,
}

/// A sheet's cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Rows from the sheet's first (row 1 is `rows[0]`) to the last one with a value or a
    /// formula; each row as long as its last such cell, gaps filled with empty cells.
    pub rows: Vec<Vec<Cell>>,
    /// Merged ranges, in file order.
    pub merged: Vec<Range>,
    /// Length of the longest row.
    pub max_col: usize,
}

impl Table {
    /// The cell at a 0-based row and column, if inside the table.
    pub fn get(&self, row: usize, col: usize) -> Option<&Cell> {
        self.rows.get(row)?.get(col)
    }
}

/// Size bounds for [`Workbook::read_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Cells a table may hold, counting the empty cells and rows that fill gaps. A sheet
    /// may also not fill in more than 64 cells per byte of its input plus two million,
    /// nor show more than 64 bytes of text per byte plus 16 MiB, so that memory stays in
    /// proportion to the file.
    pub max_cells: usize,
    /// Bytes of one cell's text (Excel's own limit is 32,767 characters).
    pub max_text: usize,
}

/// Default bound on a table's cells: 10 million.
pub const MAX_CELLS: usize = 10_000_000;
/// Default bound on one text: 1 MiB.
pub const MAX_TEXT: usize = 1 << 20;
/// Excel's last row, 1,048,576.
pub const MAX_ROWS: usize = 1_048_576;
/// Excel's last column, XFD = 16,384.
pub const MAX_COLS: usize = 16_384;

impl Default for Limits {
    fn default() -> Limits {
        Limits { max_cells: MAX_CELLS, max_text: MAX_TEXT }
    }
}

/// Fills a [`Table`] the way `xlsxread` does: a later cell at the same place replaces an
/// earlier one, empty cells without a formula are left out, and memory stays in
/// proportion to the input.
pub(crate) struct Builder {
    t: Table,
    dense: usize,
    max_dense: usize,
    out_bytes: usize,
    max_out: usize,
    max_text: usize,
}

impl Builder {
    pub(crate) fn new(input_len: usize, limits: &Limits) -> Builder {
        Builder {
            t: Table { rows: Vec::new(), merged: Vec::new(), max_col: 0 },
            dense: 0,
            max_dense: limits.max_cells.min(input_len.saturating_mul(64).saturating_add(1 << 21)),
            out_bytes: 0,
            max_out: input_len.saturating_mul(64).saturating_add(16 << 20),
            max_text: limits.max_text,
        }
    }

    pub(crate) fn check_text(&self, s: &str) -> Result<(), Error> {
        if s.len() > self.max_text { Err(Error::Limit("text length")) } else { Ok(()) }
    }

    pub(crate) fn put(&mut self, row: usize, col: usize, cell: Cell) -> Result<(), Error> {
        if cell.value == Value::Empty && cell.formula.is_none() {
            return Ok(());
        }
        if row >= MAX_ROWS {
            return Err(Error::Limit("rows"));
        }
        if col >= MAX_COLS {
            return Err(Error::Limit("columns"));
        }
        self.check_text(&cell.display)?;
        self.out_bytes += cell.display.len() + cell.formula.as_ref().map_or(0, String::len);
        if self.out_bytes > self.max_out {
            return Err(Error::Limit("text shown"));
        }
        while self.t.rows.len() <= row {
            self.t.rows.push(Vec::new());
            self.dense += 1;
            if self.dense > self.max_dense {
                return Err(Error::Limit("cells"));
            }
        }
        let r = &mut self.t.rows[row];
        if r.len() <= col {
            self.dense += col + 1 - r.len();
            if self.dense > self.max_dense {
                return Err(Error::Limit("cells"));
            }
            r.resize(col + 1, Cell::empty());
        }
        r[col] = cell;
        self.t.max_col = self.t.max_col.max(col + 1);
        Ok(())
    }

    /// Counts work that covers cells without filling them (columns a rowspan or colspan
    /// covers) against the same bound, so that it stays in proportion to the input.
    pub(crate) fn spend(&mut self, cells: usize) -> Result<(), Error> {
        self.dense = self.dense.saturating_add(cells);
        if self.dense > self.max_dense {
            return Err(Error::Limit("cells"));
        }
        Ok(())
    }

    pub(crate) fn merge(&mut self, r: Range) -> Result<(), Error> {
        self.dense += 1;
        if self.dense > self.max_dense {
            return Err(Error::Limit("cells"));
        }
        self.t.merged.push(r);
        Ok(())
    }

    pub(crate) fn finish(self) -> Table {
        self.t
    }
}

/// A number's text as an `.xlsx` `<v>` holds it: the shortest digits that read back as
/// the same number, `E` exponents for very large and very small numbers.
pub fn number_text(n: f64) -> String {
    if n == 0.0 {
        return String::from("0");
    }
    let s = alloc::format!("{n:?}");
    let (mant, exp) = match s.split_once('e') {
        Some((m, e)) => (m, Some(e)),
        None => (s.as_str(), None),
    };
    let mant = mant.strip_suffix(".0").unwrap_or(mant);
    match exp {
        None => String::from(mant),
        Some(e) => {
            let (sign, digits) = match e.strip_prefix('-') {
                Some(d) => ('-', d),
                None => ('+', e),
            };
            alloc::format!("{mant}E{sign}{digits}")
        }
    }
}

/// A number cell through a format: a date when the format shows dates and the number is
/// within Excel's dates, otherwise a number; `raw` is the number's text.
pub(crate) fn number_cell(n: f64, raw: String, fmt: &NumFmt, date1904: bool) -> Cell {
    let value = if fmt.is_date_for(n) && date::in_range(n, date1904) {
        match date::iso(n, date1904) {
            Some(iso) => Value::Date { serial: n, iso },
            None => Value::Num(n, raw),
        }
    } else {
        Value::Num(n, raw)
    };
    let display = fmt.number(n, date1904);
    Cell { value, display, formula: None }
}

/// A text cell through a format (`@` sections and literal text around it).
pub(crate) fn text_cell(s: String, fmt: &NumFmt) -> Cell {
    let display = fmt.text(&s);
    Cell { value: Value::Str(s), display, formula: None }
}

/// The Excel error text of a BIFF error code.
pub(crate) fn error_text(code: u8) -> &'static str {
    match code {
        0x00 => "#NULL!",
        0x07 => "#DIV/0!",
        0x0F => "#VALUE!",
        0x17 => "#REF!",
        0x1D => "#NAME?",
        0x24 => "#NUM!",
        0x2A => "#N/A",
        0x2B => "#GETTING_DATA",
        _ => "#N/A",
    }
}

pub(crate) enum Source {
    Biff(biff8::Book),
    Html(html::Page),
    Xml(xml2003::Doc),
}

/// An opened workbook: its kind, sheet list and date system; sheets are read one at a
/// time with [`read`](Workbook::read).
pub struct Workbook {
    pub(crate) sheets: Vec<SheetInfo>,
    pub(crate) src: Source,
    /// Dates count from 1904-01-01 (Excel for Mac's old date system).
    pub date1904: bool,
    /// The character set the text was read in (`utf-16le` for Excel 97-2003, where text
    /// is Unicode).
    pub charset: text::Charset,
}

impl Workbook {
    /// The sheets, in tab order.
    pub fn sheets(&self) -> &[SheetInfo] {
        &self.sheets
    }

    /// Which reader opened the workbook: [`Kind::Cfb`] or [`Kind::Biff`] for a binary
    /// workbook, [`Kind::Html`], [`Kind::Xml2003`].
    pub fn kind(&self) -> Kind {
        match &self.src {
            Source::Biff(b) => {
                if b.from_cfb {
                    Kind::Cfb
                } else {
                    Kind::Biff
                }
            }
            Source::Html(_) => Kind::Html,
            Source::Xml(_) => Kind::Xml2003,
        }
    }

    /// The BIFF version of a binary workbook: 8 (Excel 97-2003) or 5 (Excel 5.0/95).
    pub fn biff_version(&self) -> Option<u8> {
        match &self.src {
            Source::Biff(b) => Some(if b.biff5 { 5 } else { 8 }),
            _ => None,
        }
    }

    /// Reads one sheet's cells with the default [`Limits`].
    pub fn read(&self, sheet_index: usize) -> Result<Table, Error> {
        self.read_with(sheet_index, &Limits::default())
    }

    /// Reads one sheet's cells.
    pub fn read_with(&self, sheet_index: usize, limits: &Limits) -> Result<Table, Error> {
        if sheet_index >= self.sheets.len() {
            return Err(Error::NoSheet(sheet_index));
        }
        match &self.src {
            Source::Biff(b) => b.read(sheet_index, self.date1904, limits),
            Source::Html(p) => p.read(sheet_index, limits),
            Source::Xml(d) => d.read(sheet_index, self.date1904, limits),
        }
    }
}

/// Opens a whole file of any kind this engine reads: detects it, takes the `Workbook`
/// (or `Book`) stream out of a compound file, and reads the workbook.
///
/// Products that already open compound files with the workspace's `cfbkit` can hand the
/// stream to [`biff8::open`] instead.
pub fn open(bytes: &[u8]) -> Result<Workbook, Error> {
    match detect(bytes) {
        Kind::Cfb => {
            let streams = cfb::read_streams(bytes).map_err(|e| Error::Damaged(alloc::format!("{e}")))?;
            let find = |name: &str| streams.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, b)| b);
            if find("EncryptionInfo").is_some() && find("EncryptedPackage").is_some() {
                return Err(Error::Encrypted("an .xlsx with ECMA-376 encryption"));
            }
            let stream = find("Workbook").or_else(|| find("Book")).ok_or_else(|| {
                if find("WordDocument").is_some() {
                    Error::Unsupported(String::from("a Word 97-2003 document (.doc)"))
                } else if find("PowerPoint Document").is_some() {
                    Error::Unsupported(String::from("a PowerPoint 97-2003 presentation (.ppt)"))
                } else if find("FileHeader").is_some() && find("DocInfo").is_some() {
                    Error::Unsupported(String::from("a Hangul (.hwp) document"))
                } else {
                    Error::Missing(String::from("Workbook stream"))
                }
            })?;
            let mut wb = biff8::open(stream)?;
            if let Source::Biff(b) = &mut wb.src {
                b.from_cfb = true;
            }
            Ok(wb)
        }
        Kind::Biff => biff8::open(bytes),
        Kind::Html => html::open(bytes),
        Kind::Xml2003 => xml2003::open(bytes),
        Kind::Zip => Err(Error::Unsupported(String::from("a ZIP package (an .xlsx: read it with xlsxread)"))),
        Kind::Text => Err(Error::Unsupported(String::from("plain text with tabs or commas (a CSV or TSV)"))),
        Kind::Unknown => Err(Error::Unsupported(String::from("not an Excel, HTML or Excel 2003 XML file"))),
    }
}
