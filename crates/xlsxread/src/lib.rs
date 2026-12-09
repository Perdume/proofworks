//! Reads the cells of an Excel workbook (.xlsx, .xlsm) and the text Excel shows for each.
//!
//! The input is the package's parts by name (`xl/workbook.xml`, `xl/worksheets/sheet1.xml`,
//! …): unzipping is the caller's job, so the engine has no dependencies, needs no `std`, and
//! builds for WebAssembly.
//!
//! ```
//! use std::collections::HashMap;
//! use xlsxread::{Workbook, Value};
//!
//! let mut parts: HashMap<&str, &[u8]> = HashMap::new();
//! parts.insert("xl/workbook.xml", br#"<workbook><sheets><sheet name="Sheet1" r:id="rId1"/></sheets></workbook>"#);
//! parts.insert("xl/_rels/workbook.xml.rels", br#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#);
//! parts.insert("xl/worksheets/sheet1.xml", br#"<worksheet><sheetData><row r="1"><c r="A1" s="1"><v>45306</v></c><c r="B1"><v>0.1</v></c></row></sheetData></worksheet>"#);
//! parts.insert("xl/styles.xml", br#"<styleSheet><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>"#);
//!
//! let wb = Workbook::open(&|name| parts.get(name).copied()).unwrap();
//! let t = wb.read(0).unwrap();
//! assert_eq!(t.rows[0][0].display, "2024-01-15");
//! assert_eq!(t.rows[0][0].value, Value::Date { serial: 45306.0, iso: "2024-01-15".into() });
//! assert_eq!(t.rows[0][1].display, "0.1");
//! ```
//!
//! What it reads: the workbook and its relationships, every sheet's name and whether it is
//! hidden, shared strings (rich text runs joined, phonetic guides left out), inline strings,
//! `_xHHHH_` escapes, numbers, booleans, error values, ISO dates (`t="d"`), formulas with
//! their cached values (shared formulas moved to each cell; nothing is calculated), merged
//! ranges, styles' number formats (custom and built-in, Korean locale for the
//! locale-dependent ids), the 1900 and 1904 date systems with Excel's 1900-02-29, and
//! files written with a namespace prefix (`<x:c>`) or as Strict OOXML.
//!
//! Limits ([`Limits`]) bound cells, text length and nesting, and every step is linear in
//! the input: damaged or hostile files give an [`Error`], never a panic.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod date;
mod dec;
pub mod formula;
pub mod numfmt;
pub mod xml;

pub use dec::general;
pub use numfmt::NumFmt;

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use xml::{Ev, Parser, XmlError};

/// Why a workbook or sheet could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A part the workbook needs is not in the package.
    Missing(String),
    /// A part is not well-formed XML: part name, what is wrong, where.
    Xml(String),
    /// Over a [`Limits`] bound (or past Excel's last row or column).
    Limit(&'static str),
    /// No sheet with this index.
    NoSheet(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "the workbook has no part {p}"),
            Error::Xml(e) => write!(f, "damaged XML: {e}"),
            Error::Limit(w) => write!(f, "over the limit: {w}"),
            Error::NoSheet(i) => write!(f, "no sheet {i}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

fn xml_err(part: &str, e: XmlError) -> Error {
    match e {
        XmlError::Syntax(what, at) => Error::Xml(format!("{part}: {what} at byte {at}")),
        XmlError::TooDeep => Error::Limit("XML nesting depth"),
    }
}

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
    /// A number and its text in the file (`<v>`), which keeps every digit written.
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
    /// The formula without the leading `=`, if the cell has one (`value` is its cached
    /// result).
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
    /// may also not fill in more than 64 cells per byte of its XML plus two million (a stray cell at XFD1048576 is fine), nor
    /// show more than 64 bytes of text (displays and formulas) per byte plus 16 MiB, so
    /// that memory stays in proportion to the file.
    pub max_cells: usize,
    /// Bytes of one cell's text (Excel's own limit is 32,767 characters).
    pub max_text: usize,
}

/// Default bound on a table's cells: 10 million, about 450 MB on wasm32.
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

/// An opened workbook: sheet list, shared strings and styles read, sheets ready to read.
pub struct Workbook {
    sheets: Vec<SheetInfo>,
    paths: Vec<String>,
    xml: Vec<Option<Vec<u8>>>,
    shared: Vec<String>,
    xf: Vec<usize>,
    fmts: Vec<NumFmt>,
    /// Dates count from 1904-01-01 (`<workbookPr date1904="1"/>`).
    pub date1904: bool,
}

/// Joins a relationship target to the folder of the part that points to it.
fn resolve(base_dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let joined;
    let path = if let Some(abs) = target.strip_prefix('/') {
        abs
    } else {
        joined = format!("{base_dir}{target}");
        &joined
    };
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn dir_of(part: &str) -> &str {
    match part.rfind('/') {
        Some(i) => &part[..=i],
        None => "",
    }
}

fn rels_of(part: &str) -> String {
    let d = dir_of(part);
    format!("{d}_rels/{}.rels", &part[d.len()..])
}

fn percent_decode(s: &str) -> Option<String> {
    if !s.contains('%') {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if let Some(h) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(h);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn lookup<'a>(parts: &dyn Fn(&str) -> Option<&'a [u8]>, name: &str) -> Option<&'a [u8]> {
    parts(name).or_else(|| percent_decode(name).and_then(|d| parts(&d)))
}

struct Rel {
    id: String,
    kind: String,
    target: String,
}

fn read_rels(name: &str, bytes: &[u8]) -> Result<Vec<Rel>, Error> {
    let text = xml::decode(bytes);
    let mut p = Parser::new(&text);
    let mut out = Vec::new();
    while let Some(ev) = p.next().map_err(|e| xml_err(name, e))? {
        if let Ev::Start { name: "Relationship", .. } = ev {
            if p.attr("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("external")) {
                continue;
            }
            out.push(Rel {
                id: String::from(p.attr("Id").unwrap_or("")),
                kind: String::from(p.attr("Type").unwrap_or("")),
                target: String::from(p.attr("Target").unwrap_or("")),
            });
        }
    }
    Ok(out)
}

fn check_text(s: &str, limits: &Limits) -> Result<(), Error> {
    if s.len() > limits.max_text { Err(Error::Limit("text length")) } else { Ok(()) }
}

fn read_shared(name: &str, bytes: &[u8], limits: &Limits) -> Result<Vec<String>, Error> {
    let text = xml::decode(bytes);
    let mut p = Parser::new(&text);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_si = false;
    let mut in_t = false;
    let mut rph = 0usize;
    while let Some(ev) = p.next().map_err(|e| xml_err(name, e))? {
        match ev {
            Ev::Start { name: "si", empty } => {
                cur.clear();
                in_si = true;
                if empty {
                    out.push(String::new());
                    in_si = false;
                }
            }
            Ev::Start { name: "rPh", empty: false } => rph += 1,
            Ev::Start { name: "t", empty: false } if in_si && rph == 0 => in_t = true,
            Ev::Text(t) if in_t => {
                cur.push_str(&t);
                check_text(&cur, limits)?;
            }
            Ev::End { name: "t" } => in_t = false,
            Ev::End { name: "rPh" } => rph = rph.saturating_sub(1),
            Ev::End { name: "si" } => {
                out.push(xml::unescape_x(&cur).into_owned());
                in_si = false;
            }
            _ => {}
        }
    }
    Ok(out)
}

fn read_styles(name: &str, bytes: &[u8]) -> Result<(Vec<usize>, Vec<NumFmt>), Error> {
    let text = xml::decode(bytes);
    let mut p = Parser::new(&text);
    let mut custom: BTreeMap<u32, String> = BTreeMap::new();
    let mut xf_ids: Vec<u32> = Vec::new();
    let mut in_fmts = false;
    let mut in_xfs = false;
    while let Some(ev) = p.next().map_err(|e| xml_err(name, e))? {
        match ev {
            Ev::Start { name: "numFmts", empty } => in_fmts = !empty,
            Ev::End { name: "numFmts" } => in_fmts = false,
            Ev::Start { name: "cellXfs", empty } => in_xfs = !empty,
            Ev::End { name: "cellXfs" } => in_xfs = false,
            Ev::Start { name: "numFmt", .. } if in_fmts => {
                if let (Some(id), Some(code)) =
                    (p.attr("numFmtId").and_then(|s| s.trim().parse().ok()), p.attr("formatCode"))
                {
                    custom.insert(id, String::from(code));
                }
            }
            Ev::Start { name: "xf", .. } if in_xfs => {
                xf_ids.push(p.attr("numFmtId").and_then(|s| s.trim().parse().ok()).unwrap_or(0));
            }
            _ => {}
        }
    }
    let mut by_id: BTreeMap<u32, usize> = BTreeMap::new();
    let mut fmts = Vec::new();
    let mut xf = Vec::with_capacity(xf_ids.len());
    for id in xf_ids {
        let k = *by_id.entry(id).or_insert_with(|| {
            fmts.push(NumFmt::for_id(id, custom.get(&id).map(String::as_str)));
            fmts.len() - 1
        });
        xf.push(k);
    }
    Ok((xf, fmts))
}

/// `A1` → (row 0, column 0). Letters in either case; `None` past XFD1048576.
pub fn cell_ref(r: &str) -> Option<(usize, usize)> {
    let b = r.trim().as_bytes();
    let letters = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    if letters == 0 || letters > 3 || letters == b.len() {
        return None;
    }
    let mut col = 0usize;
    for &c in &b[..letters] {
        col = col * 26 + (c.to_ascii_uppercase() - b'A' + 1) as usize;
    }
    let digits = &b[letters..];
    if !digits.iter().all(u8::is_ascii_digit) || digits.len() > 7 || digits[0] == b'0' {
        return None;
    }
    let row: usize = core::str::from_utf8(digits).ok()?.parse().ok()?;
    (col <= MAX_COLS && row <= MAX_ROWS).then(|| (row - 1, col - 1))
}

/// `A1:C3` (or a single cell) → a [`Range`], corners put in order.
pub fn range_ref(r: &str) -> Option<Range> {
    let (a, b) = r.split_once(':').unwrap_or((r, r));
    let (r0, c0) = cell_ref(a)?;
    let (r1, c1) = cell_ref(b)?;
    Some(Range { first_row: r0.min(r1), first_col: c0.min(c1), last_row: r0.max(r1), last_col: c0.max(c1) })
}

const GENERAL: &str = "General";

impl Workbook {
    /// Reads the workbook part, its relationships, the shared strings and the styles, and
    /// copies each sheet's XML so that [`read`](Workbook::read) needs no parts.
    ///
    /// `parts` returns a part's bytes by its name in the package (no leading `/`).
    pub fn open<'a>(parts: &dyn Fn(&str) -> Option<&'a [u8]>) -> Result<Workbook, Error> {
        Workbook::open_with(parts, &Limits::default())
    }

    /// [`open`](Workbook::open) with other limits for the shared strings.
    pub fn open_with<'a>(parts: &dyn Fn(&str) -> Option<&'a [u8]>, limits: &Limits) -> Result<Workbook, Error> {
        let mut wb_path = String::from("xl/workbook.xml");
        if let Some(root) = lookup(parts, "_rels/.rels") {
            let rels = read_rels("_rels/.rels", root)?;
            if let Some(r) = rels.iter().find(|r| r.kind.ends_with("/officeDocument")) {
                wb_path = resolve("", &r.target);
            }
        }
        let wb = lookup(parts, &wb_path).ok_or_else(|| Error::Missing(wb_path.clone()))?;
        let dir = String::from(dir_of(&wb_path));
        let rels_path = rels_of(&wb_path);
        let rels = match lookup(parts, &rels_path) {
            Some(b) => read_rels(&rels_path, b)?,
            None => Vec::new(),
        };
        let mut sheets = Vec::new();
        let mut paths = Vec::new();
        let mut date1904 = false;
        let text = xml::decode(wb);
        let mut p = Parser::new(&text);
        let mut n = 0usize;
        while let Some(ev) = p.next().map_err(|e| xml_err(&wb_path, e))? {
            match ev {
                Ev::Start { name: "workbookPr", .. } => {
                    date1904 = matches!(p.attr("date1904").map(str::trim), Some("1" | "true"));
                }
                Ev::Start { name: "sheet", .. } => {
                    let state = match p.attr("state") {
                        Some("hidden") => SheetState::Hidden,
                        Some("veryHidden") => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    };
                    let name = String::from(p.attr("name").unwrap_or(""));
                    let id = p.attr("id").unwrap_or("");
                    let path = match rels.iter().find(|r| r.id == id) {
                        Some(r) => resolve(&dir, &r.target),
                        None => format!("{dir}worksheets/sheet{}.xml", n + 1),
                    };
                    sheets.push(SheetInfo { name, state, index: n });
                    paths.push(path);
                    n += 1;
                }
                _ => {}
            }
        }
        let find_rel = |suffix: &str, fallback: &str| -> String {
            match rels.iter().find(|r| r.kind.ends_with(suffix)) {
                Some(r) => resolve(&dir, &r.target),
                None => format!("{dir}{fallback}"),
            }
        };
        let ss_path = find_rel("/sharedStrings", "sharedStrings.xml");
        let shared = match lookup(parts, &ss_path) {
            Some(b) => read_shared(&ss_path, b, limits)?,
            None => Vec::new(),
        };
        let st_path = find_rel("/styles", "styles.xml");
        let (xf, fmts) = match lookup(parts, &st_path) {
            Some(b) => read_styles(&st_path, b)?,
            None => (Vec::new(), Vec::new()),
        };
        let xml = paths.iter().map(|p| lookup(parts, p).map(<[u8]>::to_vec)).collect();
        Ok(Workbook { sheets, paths, xml, shared, xf, fmts, date1904 })
    }

    /// The sheets, in tab order.
    pub fn sheets(&self) -> &[SheetInfo] {
        &self.sheets
    }

    /// The part name of a sheet (for messages).
    pub fn sheet_part(&self, sheet_index: usize) -> Option<&str> {
        self.paths.get(sheet_index).map(String::as_str)
    }

    /// The shared strings table.
    pub fn shared_strings(&self) -> &[String] {
        &self.shared
    }

    /// Reads one sheet's cells with the default [`Limits`].
    pub fn read(&self, sheet_index: usize) -> Result<Table, Error> {
        self.read_with(sheet_index, &Limits::default())
    }

    fn format(&self, style: usize) -> Option<&NumFmt> {
        self.xf.get(style).and_then(|&k| self.fmts.get(k))
    }

    /// Reads one sheet's cells.
    pub fn read_with(&self, sheet_index: usize, limits: &Limits) -> Result<Table, Error> {
        let data = self.xml.get(sheet_index).ok_or(Error::NoSheet(sheet_index))?;
        let part = &self.paths[sheet_index];
        let data = data.as_deref().ok_or_else(|| Error::Missing(part.clone()))?;
        let text = xml::decode(data);
        let mut p = Parser::new(&text);
        let general = NumFmt::parse(GENERAL);
        let mut t = Table { rows: Vec::new(), merged: Vec::new(), max_col: 0 };
        let mut dense = 0usize;
        let mut in_data = false;
        let mut next_row = 0usize;
        let mut row = 0usize;
        let mut col = 0usize;
        let mut in_cell = false;
        let mut c = RawCell::default();
        let mut target = Target::None;
        let mut rph = 0usize;
        let mut shared_f: BTreeMap<u32, (usize, usize, String)> = BTreeMap::new();
        // memory stays proportional to the input: cells (with the empty ones that fill gaps)
        // and shown or expanded text are bounded by the sheet's size as well as by `limits`
        let max_dense = limits.max_cells.min(data.len().saturating_mul(64).saturating_add(1 << 21));
        let max_out = data.len().saturating_mul(64).saturating_add(16 << 20);
        let mut out_bytes = 0usize;
        let mut done =
            |t: &mut Table, c: &mut RawCell, row: usize, col: usize, dense: &mut usize| -> Result<(), Error> {
                let fmt = self.format(c.style).unwrap_or(&general);
                let formula = match (&c.f, c.f_shared) {
                    (Some(f), Some(si)) if !f.is_empty() => {
                        shared_f.insert(si, (row, col, f.clone()));
                        Some(f.clone())
                    }
                    (_, Some(si)) => shared_f
                        .get(&si)
                        .map(|(r0, c0, f)| formula::shift(f, row as i64 - *r0 as i64, col as i64 - *c0 as i64)),
                    (Some(f), None) if !f.is_empty() => Some(f.clone()),
                    _ => None,
                };
                let cell = self.cell(c, fmt, formula);
                if cell.value == Value::Empty && cell.formula.is_none() {
                    return Ok(());
                }
                out_bytes += cell.display.len() + cell.formula.as_ref().map_or(0, String::len);
                if out_bytes > max_out {
                    return Err(Error::Limit("text shown"));
                }
                while t.rows.len() <= row {
                    t.rows.push(Vec::new());
                    *dense += 1;
                }
                let r = &mut t.rows[row];
                if r.len() <= col {
                    *dense += col + 1 - r.len();
                    if *dense > max_dense {
                        return Err(Error::Limit("cells"));
                    }
                    r.resize(col + 1, Cell::empty());
                }
                if *dense > max_dense {
                    return Err(Error::Limit("cells"));
                }
                r[col] = cell;
                t.max_col = t.max_col.max(col + 1);
                Ok(())
            };
        while let Some(ev) = p.next().map_err(|e| xml_err(part, e))? {
            match ev {
                Ev::Start { name: "sheetData", empty } => in_data = !empty,
                Ev::End { name: "sheetData" } => in_data = false,
                Ev::Start { name: "row", .. } if in_data => {
                    row = match p.attr("r").and_then(|r| r.trim().parse::<usize>().ok()) {
                        Some(r) if r >= 1 => r - 1,
                        _ => next_row,
                    };
                    if row >= MAX_ROWS {
                        return Err(Error::Limit("rows"));
                    }
                    next_row = row + 1;
                    col = 0;
                }
                Ev::Start { name: "c", empty } if in_data => {
                    if let Some(r) = p.attr("r") {
                        match cell_ref(r) {
                            Some((rr, cc)) => {
                                row = rr;
                                col = cc;
                                next_row = next_row.max(row + 1);
                            }
                            None if r.trim().is_empty() => {}
                            None => return Err(Error::Limit("cell reference")),
                        }
                    }
                    if col >= MAX_COLS {
                        return Err(Error::Limit("columns"));
                    }
                    c = RawCell {
                        kind: String::from(p.attr("t").unwrap_or("n")),
                        style: p.attr("s").and_then(|s| s.trim().parse().ok()).unwrap_or(0),
                        ..RawCell::default()
                    };
                    if empty {
                        done(&mut t, &mut c, row, col, &mut dense)?;
                        col += 1;
                    } else {
                        in_cell = true;
                    }
                }
                Ev::Start { name: "v", empty } if in_cell => {
                    c.v.get_or_insert_with(String::new);
                    target = if empty { Target::None } else { Target::V };
                }
                Ev::Start { name: "f", empty } if in_cell => {
                    if p.attr("t") == Some("shared") {
                        c.f_shared = p.attr("si").and_then(|s| s.trim().parse().ok());
                    }
                    c.f.get_or_insert_with(String::new);
                    target = if empty { Target::None } else { Target::F };
                }
                Ev::Start { name: "is", .. } if in_cell => c.is.get_or_insert_with(String::new).clear(),
                Ev::Start { name: "rPh", empty: false } if in_cell => rph += 1,
                Ev::Start { name: "t", empty: false } if in_cell && rph == 0 && c.is.is_some() => target = Target::T,
                Ev::Text(s) => {
                    let dst = match target {
                        Target::V => c.v.as_mut(),
                        Target::F => c.f.as_mut(),
                        Target::T => c.is.as_mut(),
                        Target::None => None,
                    };
                    if let Some(d) = dst {
                        d.push_str(&s);
                        check_text(d, limits)?;
                    }
                }
                Ev::End { name: "v" | "f" | "t" } => target = Target::None,
                Ev::End { name: "rPh" } => rph = rph.saturating_sub(1),
                Ev::End { name: "c" } if in_cell => {
                    in_cell = false;
                    target = Target::None;
                    rph = 0;
                    done(&mut t, &mut c, row, col, &mut dense)?;
                    col += 1;
                }
                Ev::Start { name: "mergeCell", .. } => {
                    if let Some(r) = p.attr("ref").and_then(range_ref) {
                        t.merged.push(r);
                    }
                }
                _ => {}
            }
        }
        Ok(t)
    }

    fn cell(&self, c: &RawCell, fmt: &NumFmt, formula: Option<String>) -> Cell {
        let v = c.v.as_deref();
        let number = |raw: &str| -> Value {
            let s = raw.trim();
            match s.parse::<f64>() {
                Ok(n) if n.is_finite() && !s.contains(['i', 'I', 'n', 'N']) => {
                    if fmt.is_date_for(n) && date::in_range(n, self.date1904) {
                        match date::iso(n, self.date1904) {
                            Some(iso) => Value::Date { serial: n, iso },
                            None => Value::Num(n, String::from(s)),
                        }
                    } else {
                        Value::Num(n, String::from(s))
                    }
                }
                _ => Value::Str(String::from(raw)),
            }
        };
        let value = match c.kind.as_str() {
            "s" => match v.and_then(|v| v.trim().parse::<usize>().ok()).and_then(|i| self.shared.get(i)) {
                Some(s) => Value::Str(s.clone()),
                None => Value::Empty,
            },
            "inlineStr" => match &c.is {
                Some(s) => Value::Str(xml::unescape_x(s).into_owned()),
                None => v.map_or(Value::Empty, |s| Value::Str(xml::unescape_x(s).into_owned())),
            },
            "str" => match v {
                Some(s) => Value::Str(xml::unescape_x(s).into_owned()),
                None => Value::Empty,
            },
            "b" => match v.map(str::trim) {
                Some("1" | "true" | "TRUE") => Value::Bool(true),
                Some("0" | "false" | "FALSE") => Value::Bool(false),
                Some(s) => Value::Str(String::from(s)),
                None => Value::Empty,
            },
            "e" => match v {
                Some(s) => Value::Err(String::from(s.trim())),
                None => Value::Empty,
            },
            "d" => match v.and_then(|s| date::from_iso(s, self.date1904).map(|n| (s, n))) {
                Some((_, n)) => match date::iso(n, self.date1904) {
                    Some(iso) => Value::Date { serial: n, iso },
                    None => Value::Num(n, general(n)),
                },
                None => v.map_or(Value::Empty, |s| Value::Str(String::from(s))),
            },
            _ => match v {
                Some(s) if !s.trim().is_empty() => number(s),
                _ => Value::Empty,
            },
        };
        let display = match &value {
            Value::Empty => String::new(),
            Value::Str(s) => fmt.text(s),
            Value::Bool(b) => String::from(if *b { "TRUE" } else { "FALSE" }),
            Value::Err(e) => e.clone(),
            Value::Num(n, _) | Value::Date { serial: n, .. } => fmt.number(*n, self.date1904),
        };
        Cell { value, display, formula }
    }
}

#[derive(Default)]
struct RawCell {
    kind: String,
    style: usize,
    v: Option<String>,
    f: Option<String>,
    f_shared: Option<u32>,
    is: Option<String>,
}

#[derive(Clone, Copy)]
enum Target {
    None,
    V,
    F,
    T,
}
