//! Stand-in for the `xlsxread` engine (brief R2-01) until it is merged.
//! (A copy of `crates/sheetdiff/src/fake/xlsxread.rs`; both go when the
//! engine lands.)
//!
//! Same shape as the R2-01 API contract, so swapping it for the real crate is a
//! change of `use` paths:
//!
//! - [`Workbook::open`] takes the package parts (part name → bytes; the product
//!   unzips with `zipkit`) and copies what it needs;
//! - [`Workbook::sheets`], [`Workbook::date1904`], [`Workbook::read`];
//! - [`Table`] of [`Cell`]s with a `value`, the `display` string Excel would
//!   show (general, date, text `@`, zero-padded and `#,##0` formats; anything
//!   else shows the raw value) and the cached result's `formula`.
//!
//! Deliberately small: enough for the fixtures and ordinary files written by
//! Excel, LibreOffice and openpyxl. The real engine adds the full XML
//! grammar, `_xHHHH_` escapes, limits and fuzzing.
use std::collections::BTreeMap;

/// Why a workbook could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A required part is missing.
    Missing(String),
    /// A part is not the XML expected.
    Malformed(String),
    /// No sheet with that index.
    NoSheet(usize),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "missing part {p}"),
            Error::Malformed(p) => write!(f, "malformed part {p}"),
            Error::NoSheet(i) => write!(f, "no sheet {i}"),
        }
    }
}

/// Whether a sheet shows in Excel's tab bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetState {
    /// Shown.
    Visible,
    /// Hidden (unhide from the menu).
    Hidden,
    /// Hidden from the menu too.
    VeryHidden,
}

/// A sheet of the workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo {
    /// Tab name.
    pub name: String,
    /// Visibility.
    pub state: SheetState,
    /// Index to pass to [`Workbook::read`].
    pub index: usize,
}

/// A cell value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// No value.
    Empty,
    /// Text.
    Str(String),
    /// A number and the stored text it was read from.
    Num(f64, String),
    /// `TRUE` / `FALSE`.
    Bool(bool),
    /// An error value such as `#N/A`.
    Err(String),
    /// A number in a date or time format.
    Date {
        /// Excel serial day number.
        serial: f64,
        /// ISO 8601 date (and time when there is one).
        iso: String,
    },
}

/// A cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// The value (cached result for a formula).
    pub value: Value,
    /// What Excel shows, as close as practical.
    pub display: String,
    /// The formula, if the cell has one.
    pub formula: Option<String>,
}

impl Cell {
    /// An empty cell.
    pub fn empty() -> Cell {
        Cell { value: Value::Empty, display: String::new(), formula: None }
    }
}

/// A merged range, 0-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// First row.
    pub r0: usize,
    /// First column.
    pub c0: usize,
    /// Last row.
    pub r1: usize,
    /// Last column.
    pub c1: usize,
}

/// A sheet's cells as a dense grid (row 0 is sheet row 1).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Table {
    /// Rows of cells; short rows end at their last cell.
    pub rows: Vec<Vec<Cell>>,
    /// Merged ranges.
    pub merged: Vec<Range>,
    /// Width: the longest row.
    pub max_col: usize,
}

/// An opened workbook.
pub struct Workbook {
    sheets: Vec<SheetInfo>,
    parts: Vec<Vec<u8>>,
    /// Dates count from 1904-01-01 (old Mac Excel).
    pub date1904: bool,
    strings: Vec<String>,
    /// numFmt of each cell style (cellXfs index).
    xf_fmt: Vec<u32>,
    fmts: BTreeMap<u32, String>,
}

/// Limits that keep a hostile file from using unbounded memory.
const MAX_ROWS: usize = 1_048_576;
const MAX_COLS: usize = 16_384;

impl Workbook {
    /// Open a workbook from its package parts. `parts` returns the bytes of a
    /// part name such as `xl/workbook.xml` (no leading slash).
    pub fn open<'p>(parts: &dyn Fn(&str) -> Option<&'p [u8]>) -> Result<Workbook, Error> {
        let text = |name: &str| -> Result<String, Error> {
            let b = parts(name).ok_or_else(|| Error::Missing(name.into()))?;
            String::from_utf8(strip_bom(b).to_vec()).map_err(|_| Error::Malformed(name.into()))
        };
        // the main part from the package relationships, xl/workbook.xml by default
        let mut wb_name = String::from("xl/workbook.xml");
        if let Ok(rels) = text("_rels/.rels") {
            for e in events(&rels) {
                if let Ev::Start { name: "Relationship", attrs, .. } = e {
                    if attr(&attrs, "Type").is_some_and(|t| t.ends_with("/officeDocument")) {
                        if let Some(t) = attr(&attrs, "Target") {
                            wb_name = t.trim_start_matches('/').to_string();
                        }
                    }
                }
            }
        }
        let dir = match wb_name.rfind('/') {
            Some(i) => wb_name[..i + 1].to_string(),
            None => String::new(),
        };
        let rels_name = format!("{dir}_rels/{}.rels", &wb_name[dir.len()..]);
        let mut targets: BTreeMap<String, (String, String)> = BTreeMap::new();
        if let Ok(rels) = text(&rels_name) {
            for e in events(&rels) {
                if let Ev::Start { name: "Relationship", attrs, .. } = e {
                    let id = attr(&attrs, "Id").unwrap_or_default();
                    let ty = attr(&attrs, "Type").unwrap_or_default();
                    let t = attr(&attrs, "Target").unwrap_or_default();
                    let path = if let Some(abs) = t.strip_prefix('/') { abs.to_string() } else { resolve(&dir, &t) };
                    targets.insert(id, (ty, path));
                }
            }
        }
        let wb = text(&wb_name)?;
        let mut date1904 = false;
        let mut sheets = Vec::new();
        let mut parts_out = Vec::new();
        for e in events(&wb) {
            match e {
                Ev::Start { name: "workbookPr", attrs, .. } => {
                    date1904 = matches!(attr(&attrs, "date1904").as_deref(), Some("1" | "true"));
                }
                Ev::Start { name: "sheet", attrs, .. } => {
                    let name = attr(&attrs, "name").unwrap_or_default();
                    let state = match attr(&attrs, "state").as_deref() {
                        Some("hidden") => SheetState::Hidden,
                        Some("veryHidden") => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    };
                    // r:id; the prefix is dropped, so look for "id" among the attributes
                    let rid = attrs.iter().find(|(k, _)| *k == "id").map(|(_, v)| v.clone()).unwrap_or_default();
                    let path = targets
                        .get(&rid)
                        .map(|(_, p)| p.clone())
                        .unwrap_or_else(|| format!("{dir}worksheets/sheet{}.xml", sheets.len() + 1));
                    let bytes = parts(&path).map(|b| b.to_vec()).unwrap_or_default();
                    sheets.push(SheetInfo { name, state, index: sheets.len() });
                    parts_out.push(bytes);
                }
                _ => {}
            }
        }
        let find = |suffix: &str, default: &str| {
            targets.values().find(|(t, _)| t.ends_with(suffix)).map(|(_, p)| p.clone()).unwrap_or_else(|| format!("{dir}{default}"))
        };
        let mut strings = Vec::new();
        if let Ok(sst) = text(&find("/sharedStrings", "sharedStrings.xml")) {
            let mut cur: Option<String> = None;
            let mut in_t = false;
            let mut skip = 0usize; // inside <rPh> (phonetic guide) or <phoneticPr>
            for e in events(&sst) {
                match e {
                    Ev::Start { name: "si", empty, .. } => {
                        if empty {
                            strings.push(String::new());
                        } else {
                            cur = Some(String::new());
                        }
                    }
                    Ev::End { name: "si" } => strings.push(cur.take().unwrap_or_default()),
                    Ev::Start { name: "rPh", empty: false, .. } => skip += 1,
                    Ev::End { name: "rPh" } => skip = skip.saturating_sub(1),
                    Ev::Start { name: "t", empty: false, .. } => in_t = true,
                    Ev::End { name: "t" } => in_t = false,
                    Ev::Text(t) if in_t && skip == 0 => {
                        if let Some(c) = cur.as_mut() {
                            c.push_str(&unescape_x(&t));
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut xf_fmt = Vec::new();
        let mut fmts = BTreeMap::new();
        if let Ok(st) = text(&find("/styles", "styles.xml")) {
            let mut in_xfs = false;
            for e in events(&st) {
                match e {
                    Ev::Start { name: "numFmt", attrs, .. } => {
                        if let (Some(id), Some(code)) = (attr(&attrs, "numFmtId"), attr(&attrs, "formatCode")) {
                            if let Ok(id) = id.parse() {
                                fmts.insert(id, code);
                            }
                        }
                    }
                    Ev::Start { name: "cellXfs", empty, .. } => in_xfs = !empty,
                    Ev::End { name: "cellXfs" } => in_xfs = false,
                    Ev::Start { name: "xf", attrs, .. } if in_xfs => {
                        xf_fmt.push(attr(&attrs, "numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0));
                    }
                    _ => {}
                }
            }
        }
        Ok(Workbook { sheets, parts: parts_out, date1904, strings, xf_fmt, fmts })
    }

    /// The sheets in tab order.
    pub fn sheets(&self) -> &[SheetInfo] {
        &self.sheets
    }

    /// Read a sheet into a grid.
    pub fn read(&self, sheet_index: usize) -> Result<Table, Error> {
        let raw = self.parts.get(sheet_index).ok_or(Error::NoSheet(sheet_index))?;
        let name = &self.sheets[sheet_index].name;
        let xml = std::str::from_utf8(strip_bom(raw)).map_err(|_| Error::Malformed(name.clone()))?;
        let mut t = Table::default();
        let mut row: usize = 0;
        let mut next_row: usize = 0;
        let mut col: usize = 0;
        // current cell
        let mut c_type = String::new();
        let mut c_style = 0usize;
        let mut c_col = 0usize;
        let mut v = String::new();
        let mut f: Option<String> = None;
        let mut is_text = String::new();
        let mut in_v = false;
        let mut in_f = false;
        let mut in_is_t = false;
        let mut in_is = false;
        let mut in_cell = false;
        let mut in_data = false;
        for e in events(xml) {
            match e {
                Ev::Start { name: "sheetData", empty, .. } => in_data = !empty,
                Ev::End { name: "sheetData" } => in_data = false,
                Ev::Start { name: "row", attrs, empty } if in_data => {
                    row = attr(&attrs, "r").and_then(|r| r.parse::<usize>().ok()).map_or(next_row, |r| r.max(1) - 1);
                    next_row = row + 1;
                    col = 0;
                    if empty || row >= MAX_ROWS {
                        continue;
                    }
                }
                Ev::Start { name: "c", attrs, empty } if in_data => {
                    c_col = attr(&attrs, "r").and_then(|r| cell_col(&r)).unwrap_or(col);
                    col = c_col + 1;
                    c_type = attr(&attrs, "t").unwrap_or_default();
                    c_style = attr(&attrs, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
                    v.clear();
                    is_text.clear();
                    f = None;
                    in_cell = !empty;
                }
                Ev::End { name: "c" } if in_cell => {
                    in_cell = false;
                    let cell = self.cell(&c_type, c_style, &v, &is_text, f.take());
                    if row < MAX_ROWS && c_col < MAX_COLS && cell.value != Value::Empty {
                        while t.rows.len() <= row {
                            t.rows.push(Vec::new());
                        }
                        let r = &mut t.rows[row];
                        while r.len() <= c_col {
                            r.push(Cell::empty());
                        }
                        r[c_col] = cell;
                        t.max_col = t.max_col.max(c_col + 1);
                    }
                }
                Ev::Start { name: "v", empty: false, .. } if in_cell => in_v = true,
                Ev::End { name: "v" } => in_v = false,
                Ev::Start { name: "f", empty: false, .. } if in_cell => {
                    in_f = true;
                    f = Some(String::new());
                }
                Ev::End { name: "f" } => in_f = false,
                Ev::Start { name: "is", empty: false, .. } if in_cell => in_is = true,
                Ev::End { name: "is" } => in_is = false,
                Ev::Start { name: "t", empty: false, .. } if in_is => in_is_t = true,
                Ev::End { name: "t" } => in_is_t = false,
                Ev::Text(s) => {
                    if in_v {
                        v.push_str(&s);
                    } else if in_f {
                        if let Some(x) = f.as_mut() {
                            x.push_str(&s);
                        }
                    } else if in_is_t {
                        is_text.push_str(&unescape_x(&s));
                    }
                }
                Ev::Start { name: "mergeCell", attrs, .. } => {
                    if let Some(r) = attr(&attrs, "ref") {
                        if let Some((a, b)) = r.split_once(':') {
                            if let (Some((r0, c0)), Some((r1, c1))) = (cell_ref(a), cell_ref(b)) {
                                t.merged.push(Range { r0, c0, r1, c1 });
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(t)
    }

    fn cell(&self, ty: &str, style: usize, v: &str, is_text: &str, formula: Option<String>) -> Cell {
        let fmt_id = self.xf_fmt.get(style).copied().unwrap_or(0);
        let (value, display) = match ty {
            "s" => {
                let s = v.trim().parse::<usize>().ok().and_then(|i| self.strings.get(i)).cloned().unwrap_or_default();
                (Value::Str(s.clone()), s)
            }
            "inlineStr" => (Value::Str(is_text.to_string()), is_text.to_string()),
            "str" => {
                let s = unescape_x(v);
                (Value::Str(s.clone()), s)
            }
            "b" => {
                let b = v.trim() == "1";
                (Value::Bool(b), if b { "TRUE".into() } else { "FALSE".into() })
            }
            "e" => (Value::Err(v.to_string()), v.to_string()),
            "d" => (Value::Str(v.to_string()), v.to_string()),
            _ => {
                let raw = v.trim();
                if raw.is_empty() {
                    (Value::Empty, String::new())
                } else {
                    match raw.parse::<f64>() {
                        Ok(x) if x.is_finite() => {
                            let code = self.format_code(fmt_id);
                            if is_date_format(fmt_id, code) {
                                let iso = serial_to_iso(x, self.date1904, has_date(fmt_id, code), has_time(fmt_id, code));
                                (Value::Date { serial: x, iso: iso.clone() }, iso)
                            } else {
                                (Value::Num(x, raw.to_string()), format_number(x, raw, fmt_id, code))
                            }
                        }
                        _ => (Value::Str(raw.to_string()), raw.to_string()),
                    }
                }
            }
        };
        Cell { value, display, formula }
    }

    fn format_code(&self, id: u32) -> &str {
        if let Some(c) = self.fmts.get(&id) {
            return c;
        }
        match id {
            1 => "0",
            2 => "0.00",
            3 => "#,##0",
            4 => "#,##0.00",
            9 => "0%",
            10 => "0.00%",
            49 => "@",
            _ => "General",
        }
    }
}

fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
}

fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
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

/// `B12` → (row 11, col 1).
fn cell_ref(r: &str) -> Option<(usize, usize)> {
    let r = r.trim().trim_start_matches('$');
    let split = r.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = r.split_at(split);
    let col = col_index(letters.trim_end_matches('$'))?;
    let row: usize = digits.parse().ok()?;
    Some((row.checked_sub(1)?, col))
}

fn cell_col(r: &str) -> Option<usize> {
    cell_ref(r).map(|(_, c)| c)
}

fn col_index(letters: &str) -> Option<usize> {
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let mut n = 0usize;
    for b in letters.bytes() {
        let b = b.to_ascii_uppercase();
        if !b.is_ascii_uppercase() {
            return None;
        }
        n = n * 26 + (b - b'A' + 1) as usize;
    }
    (n <= MAX_COLS).then(|| n - 1)
}

/// `_x000D_` → CR (ST_Xstring escapes in shared and inline strings).
fn unescape_x(s: &str) -> String {
    if !s.contains("_x") {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if b[i] == b'_' && i + 7 <= s.len() && b[i + 1] == b'x' && b[i + 6] == b'_' {
            if let Ok(n) = u32::from_str_radix(&s[i + 2..i + 6], 16) {
                if s[i + 2..i + 6].bytes().all(|c| c.is_ascii_hexdigit()) {
                    if let Some(c) = char::from_u32(n) {
                        out.push(c);
                        i += 7;
                        continue;
                    }
                }
            }
        }
        let c = s[i..].chars().next().unwrap_or('\u{0}');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

// ------------------------------------------------------------------ formats

fn strip_format_literals(code: &str) -> String {
    // drop "quoted", [bracketed], \x escapes and _x / *x padding
    let mut out = String::new();
    let mut it = code.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                for d in it.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '[' => {
                for d in it.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                it.next();
            }
            c => out.push(c),
        }
    }
    out
}

fn is_date_format(id: u32, code: &str) -> bool {
    if (14..=22).contains(&id) || (45..=47).contains(&id) || (27..=36).contains(&id) || (50..=58).contains(&id) {
        return true;
    }
    if id < 164 && !code.chars().any(|c| matches!(c, 'y' | 'd' | 'h' | 's')) {
        return false;
    }
    let first = code.split(';').next().unwrap_or("");
    let s = strip_format_literals(first).to_ascii_lowercase();
    if s == "general" || s.contains('0') || s.contains('#') {
        return false;
    }
    s.chars().any(|c| matches!(c, 'y' | 'd' | 'h' | 's' | 'm'))
}

fn has_date(id: u32, code: &str) -> bool {
    if (18..=21).contains(&id) || (45..=47).contains(&id) {
        return false;
    }
    let s = strip_format_literals(code.split(';').next().unwrap_or("")).to_ascii_lowercase();
    if id >= 164 || !code.is_empty() && code != "General" {
        return s.contains('y') || s.contains('d') || (s.contains('m') && !s.contains('h'));
    }
    true
}

fn has_time(id: u32, code: &str) -> bool {
    if (18..=22).contains(&id) || (45..=47).contains(&id) {
        return true;
    }
    let s = strip_format_literals(code.split(';').next().unwrap_or("")).to_ascii_lowercase();
    s.contains('h') || s.contains('s')
}

/// Excel serial → `YYYY-MM-DD`, `HH:MM:SS` or both.
pub fn serial_to_iso(x: f64, date1904: bool, date: bool, time: bool) -> String {
    let days = x.floor() as i64;
    let mut secs = ((x - x.floor()) * 86400.0).round() as i64;
    let mut days = days;
    if secs >= 86400 {
        secs -= 86400;
        days += 1;
    }
    let (y, m, d) = if date1904 {
        civil(days + days_from_civil(1904, 1, 1))
    } else if days == 60 {
        (1900, 2, 29) // Lotus 1-2-3's leap-year bug, kept by Excel
    } else if days == 0 {
        (1900, 1, 0)
    } else if days < 60 {
        civil(days_from_civil(1899, 12, 31) + days)
    } else {
        civil(days_from_civil(1899, 12, 30) + days)
    };
    let date_s = format!("{y:04}-{m:02}-{d:02}");
    let time_s = format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
    match (date || !time, time) {
        (true, true) => format!("{date_s} {time_s}"),
        (true, false) => date_s,
        (false, _) => time_s,
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Excel's "General" display: up to 11 characters, else fewer decimals or
/// scientific notation.
pub fn general(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if (1e-9..1e11).contains(&a) {
        // round to 10 significant digits, then trim
        for decimals in (0..=10).rev() {
            let s = format!("{:.*}", decimals, x);
            let s = trim_zeros(&s);
            let digits = s.trim_start_matches('-').len();
            if digits <= 11 {
                return s;
            }
        }
    }
    let e = a.log10().floor() as i32;
    let m = x / 10f64.powi(e);
    let ms = trim_zeros(&format!("{:.5}", m));
    format!("{ms}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() }
}

fn format_number(x: f64, raw: &str, _id: u32, code: &str) -> String {
    let section = code.split(';').next().unwrap_or("");
    let s = strip_format_literals(section);
    if code == "General" || code.is_empty() {
        return general(x);
    }
    if code == "@" {
        return raw.to_string();
    }
    // [0#,.]+ with an optional %: zero padding, thousands separators, decimals
    let body: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let percent = body.ends_with('%');
    let body = body.trim_end_matches('%');
    if body.is_empty() || !body.chars().all(|c| matches!(c, '0' | '#' | ',' | '.')) {
        return general(x);
    }
    let (int_pat, frac_pat) = body.split_once('.').unwrap_or((body, ""));
    let decimals = frac_pat.chars().filter(|c| matches!(c, '0' | '#')).count();
    let min_decimals = frac_pat.chars().filter(|c| *c == '0').count();
    let pad = int_pat.chars().filter(|c| *c == '0').count();
    let commas = int_pat.contains(',') && int_pat.trim_end_matches(',').contains(',');
    let v = if percent { x * 100.0 } else { x };
    let mut s = format!("{:.*}", decimals, v.abs());
    if decimals > min_decimals && s.contains('.') {
        let (i, f) = s.split_once('.').unwrap_or((&s, ""));
        let mut f = f.to_string();
        while f.len() > min_decimals && f.ends_with('0') {
            f.pop();
        }
        s = if f.is_empty() { i.to_string() } else { format!("{i}.{f}") };
    }
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s.clone(), None),
    };
    let mut int = int;
    if int == "0" && pad == 0 {
        int.clear();
    }
    while int.len() < pad {
        int.insert(0, '0');
    }
    if commas {
        let b = int.as_bytes();
        let mut g = String::new();
        for (i, c) in b.iter().enumerate() {
            if i > 0 && (b.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(*c as char);
        }
        int = g;
    }
    let mut out = String::new();
    if v < 0.0 && (int.bytes().any(|c| c.is_ascii_digit() && c != b'0') || frac.as_ref().is_some_and(|f| f.bytes().any(|c| c != b'0'))) {
        out.push('-');
    }
    out.push_str(&int);
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    if out.is_empty() || out == "-" {
        out = "0".into();
    }
    if percent {
        out.push('%');
    }
    out
}

// ------------------------------------------------------------------ XML

enum Ev<'a> {
    Start { name: &'a str, attrs: Vec<(&'a str, String)>, empty: bool },
    End { name: &'a str },
    Text(String),
}

fn attr(attrs: &[(&str, String)], k: &str) -> Option<String> {
    attrs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.clone())
}

fn local(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// XML events with namespace prefixes dropped from element and attribute
/// names (so `r:id` is `id`) and character references decoded.
fn events(s: &str) -> Vec<Ev<'_>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            let j = s[i..].find('<').map_or(s.len(), |k| i + k);
            out.push(Ev::Text(decode_entities(&s[i..j])));
            i = j;
            continue;
        }
        let rest = &s[i..];
        if rest.starts_with("<!--") {
            i = rest.find("-->").map_or(s.len(), |k| i + k + 3);
        } else if rest.starts_with("<![CDATA[") {
            let end = rest.find("]]>").unwrap_or(rest.len());
            out.push(Ev::Text(rest[9..end.max(9)].to_string()));
            i += (end + 3).min(rest.len());
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            i = rest.find('>').map_or(s.len(), |k| i + k + 1);
        } else if let Some(r) = rest.strip_prefix("</") {
            let end = r.find('>').unwrap_or(r.len());
            out.push(Ev::End { name: local(r[..end].trim()) });
            i += 2 + end + 1;
        } else {
            // start tag: find the closing '>' outside quoted attribute values
            let mut j = i + 1;
            let mut q = 0u8;
            while j < b.len() {
                let c = b[j];
                if q != 0 {
                    if c == q {
                        q = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    q = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            let inner = &s[i + 1..j.min(s.len())];
            let empty = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let name_end = inner.find(|c: char| c.is_whitespace()).unwrap_or(inner.len());
            let name = local(&inner[..name_end]);
            let mut attrs = Vec::new();
            let mut a = &inner[name_end..];
            loop {
                a = a.trim_start();
                let Some(eq) = a.find('=') else { break };
                let key = local(a[..eq].trim());
                let after = a[eq + 1..].trim_start();
                let Some(qc) = after.chars().next() else { break };
                if qc != '"' && qc != '\'' {
                    break;
                }
                let Some(close) = after[1..].find(qc) else { break };
                attrs.push((key, decode_entities(&after[1..1 + close])));
                a = &after[close + 2..];
            }
            out.push(Ev::Start { name, attrs, empty });
            i = j + 1;
        }
    }
    out
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        let Some(semi) = rest.find(';').filter(|&n| n <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let c = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_numbers() {
        assert_eq!(serial_to_iso(1.0, false, true, false), "1900-01-01");
        assert_eq!(serial_to_iso(60.0, false, true, false), "1900-02-29");
        assert_eq!(serial_to_iso(61.0, false, true, false), "1900-03-01");
        assert_eq!(serial_to_iso(45658.0, false, true, false), "2025-01-01");
        assert_eq!(serial_to_iso(0.0, true, true, false), "1904-01-01");
        assert_eq!(serial_to_iso(45658.5, false, true, true), "2025-01-01 12:00:00");
        assert_eq!(general(1000.0), "1000");
        assert_eq!(general(0.1 + 0.2), "0.3");
        assert_eq!(general(123456789012.0), "1.23457E+11");
        assert_eq!(format_number(1234567.891, "", 0, "#,##0"), "1,234,568");
        assert_eq!(format_number(42.0, "", 0, "00000"), "00042");
        assert_eq!(format_number(0.125, "", 0, "0.0%"), "12.5%");
        assert_eq!(format_number(-3.5, "", 0, "#,##0.00"), "-3.50");
        assert!(is_date_format(14, "m/d/yy"));
        assert!(is_date_format(176, "yyyy\"년\" m\"월\" d\"일\""));
        assert!(!is_date_format(176, "#,##0\"원\""));
        assert!(!is_date_format(0, "General"));
    }

    #[test]
    fn xml_events() {
        let ev = events("<a x=\"1&amp;2\" r:id='q'><b/>t&lt;<![CDATA[<z>]]></a>");
        assert_eq!(ev.len(), 5);
        match &ev[0] {
            Ev::Start { name, attrs, empty } => {
                assert_eq!(*name, "a");
                assert!(!empty);
                assert_eq!(attrs[0], ("x", "1&2".to_string()));
                assert_eq!(attrs[1], ("id", "q".to_string()));
            }
            _ => panic!(),
        }
        assert!(matches!(&ev[3], Ev::Text(t) if t == "<z>"));
        assert_eq!(unescape_x("a_x000D_b_x005F_x"), "a\rb_x");
    }
}
