//! Stand-in for the `xlsxread` engine (brief R2-01), with the API of its contract, so the
//! product can be built and tested before the engine merges. It reads what this product
//! needs (shared and inline strings, numbers, booleans, errors, dates through the cell
//! style's number format, formulas' cached values, merged ranges, hidden sheets, rows and
//! cells without `r`) and nothing more. Replace with `xlsxread` when it lands.
//!
//! Input is a "part name → bytes" lookup; unzipping is the caller's job.

use std::fmt;

/// Why a workbook could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A part the workbook needs is missing.
    Missing(String),
    /// XML that cannot be read.
    Xml(String),
    /// Over a size limit.
    Limit(&'static str),
    /// No such sheet.
    NoSheet(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "missing part {p}"),
            Error::Xml(e) => write!(f, "bad XML: {e}"),
            Error::Limit(w) => write!(f, "over the limit: {w}"),
            Error::NoSheet(i) => write!(f, "no sheet {i}"),
        }
    }
}

/// Whether a sheet shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetState {
    /// Shown.
    Visible,
    /// Hidden (Unhide lists it).
    Hidden,
    /// Hidden so that only code can show it.
    VeryHidden,
}

/// A sheet of the workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetInfo {
    /// Its name.
    pub name: String,
    /// Shown or hidden.
    pub state: SheetState,
    /// Position in the workbook, from 0.
    pub index: usize,
}

/// A cell's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// No value.
    Empty,
    /// Text.
    Str(String),
    /// A number and its text in the file.
    Num(f64, String),
    /// TRUE / FALSE.
    Bool(bool),
    /// An error value such as `#N/A`.
    Err(String),
    /// A number shown as a date: its serial and ISO 8601 form.
    Date {
        /// Excel serial day number.
        serial: f64,
        /// `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS`.
        iso: String,
    },
}

/// One cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// Its value.
    pub value: Value,
    /// About what Excel shows.
    pub display: String,
    /// The formula, if the cell has one (its cached value is `value`).
    pub formula: Option<String>,
}

impl Cell {
    fn empty() -> Cell {
        Cell { value: Value::Empty, display: String::new(), formula: None }
    }
}

/// A rectangle of cells, 0-based and inclusive.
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
    /// Rows from the first; each as long as its last cell.
    pub rows: Vec<Vec<Cell>>,
    /// Merged ranges.
    pub merged: Vec<Range>,
    /// Columns in the widest row.
    pub max_col: usize,
}

/// Cells per workbook sheet the stand-in reads before refusing.
pub const MAX_CELLS: usize = 20_000_000;

/// An opened workbook.
pub struct Workbook {
    sheets: Vec<SheetInfo>,
    paths: Vec<String>,
    xml: Vec<Vec<u8>>,
    shared: Vec<String>,
    /// Style index → (is date, number format code).
    styles: Vec<(bool, String)>,
    /// Dates count from 1904-01-01.
    pub date1904: bool,
}

impl Workbook {
    /// Read the workbook, its relationships, shared strings and styles.
    pub fn open<'a>(parts: &dyn Fn(&str) -> Option<&'a [u8]>) -> Result<Workbook, Error> {
        let wb_path =
            rel_target(parts, "_rels/.rels", "", "officeDocument").unwrap_or_else(|| "xl/workbook.xml".into());
        let wb = parts(&wb_path).ok_or_else(|| Error::Missing(wb_path.clone()))?;
        let dir = match wb_path.rfind('/') {
            Some(i) => &wb_path[..=i],
            None => "",
        };
        let rels_path = format!("{dir}_rels/{}.rels", &wb_path[dir.len()..]);
        let rels = parts(&rels_path).map(read_rels).transpose()?.unwrap_or_default();
        let mut sheets = Vec::new();
        let mut paths = Vec::new();
        let mut date1904 = false;
        let mut x = Xml::new(wb)?;
        while let Some(ev) = x.next()? {
            if let Ev::Start { name, attrs, .. } = ev {
                if name == "workbookPr" {
                    date1904 = matches!(attr(&attrs, "date1904"), Some("1" | "true"));
                } else if name == "sheet" {
                    let rid = attr(&attrs, "id").unwrap_or("");
                    let target = rels.iter().find(|(id, _, _)| id == rid).map(|(_, t, _)| t.clone());
                    let path = match target {
                        Some(t) => resolve(dir, &t),
                        None => format!("{dir}worksheets/sheet{}.xml", sheets.len() + 1),
                    };
                    let state = match attr(&attrs, "state") {
                        Some("hidden") => SheetState::Hidden,
                        Some("veryHidden") => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    };
                    sheets.push(SheetInfo {
                        name: attr(&attrs, "name").unwrap_or("").into(),
                        state,
                        index: sheets.len(),
                    });
                    paths.push(path);
                }
            }
        }
        let find = |kind: &str| rels.iter().find(|(_, _, t)| t.ends_with(kind)).map(|(_, p, _)| resolve(dir, p));
        let ss_path = find("/sharedStrings").unwrap_or_else(|| format!("{dir}sharedStrings.xml"));
        let shared = match parts(&ss_path) {
            Some(b) => read_shared(b)?,
            None => Vec::new(),
        };
        let st_path = find("/styles").unwrap_or_else(|| format!("{dir}styles.xml"));
        let styles = match parts(&st_path) {
            Some(b) => read_styles(b)?,
            None => Vec::new(),
        };
        let mut xml = Vec::new();
        for p in &paths {
            xml.push(parts(p).map(<[u8]>::to_vec).unwrap_or_default());
        }
        Ok(Workbook { sheets, paths, xml, shared, styles, date1904 })
    }

    /// The sheets in workbook order.
    pub fn sheets(&self) -> &[SheetInfo] {
        &self.sheets
    }

    /// Read one sheet's cells.
    pub fn read(&self, sheet_index: usize) -> Result<Table, Error> {
        let data = self.xml.get(sheet_index).ok_or(Error::NoSheet(sheet_index))?;
        if data.is_empty() {
            return Err(Error::Missing(self.paths[sheet_index].clone()));
        }
        let mut t = Table { rows: Vec::new(), merged: Vec::new(), max_col: 0 };
        let mut x = Xml::new(data)?;
        let mut row: usize = 0;
        let mut next_row: usize = 0;
        let mut col: usize = 0;
        // current cell
        let mut c_type = String::new();
        let mut c_style = 0usize;
        let mut c_v: Option<String> = None;
        let mut c_f: Option<String> = None;
        let mut c_is = String::new();
        let mut in_cell = false;
        let mut text_target = 0u8; // 1 v, 2 f, 3 is/t
        let mut in_rph = 0usize;
        let mut cells = 0usize;
        while let Some(ev) = x.next()? {
            match ev {
                Ev::Start { name, attrs, empty } => match name {
                    "row" => {
                        row = match attr(&attrs, "r").and_then(|r| r.parse::<usize>().ok()) {
                            Some(r) if r >= 1 => r - 1,
                            _ => next_row,
                        };
                        if row >= 1_048_576 {
                            return Err(Error::Limit("rows"));
                        }
                        next_row = row + 1;
                        col = 0;
                    }
                    "c" => {
                        if let Some((r, c)) = attr(&attrs, "r").and_then(cell_ref) {
                            row = r;
                            col = c;
                        }
                        if col >= 16_384 {
                            return Err(Error::Limit("columns"));
                        }
                        c_type = attr(&attrs, "t").unwrap_or("n").into();
                        c_style = attr(&attrs, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
                        c_v = None;
                        c_f = None;
                        c_is.clear();
                        in_cell = !empty;
                        if empty {
                            col += 1;
                        }
                    }
                    "v" if in_cell => text_target = 1,
                    "f" if in_cell => {
                        text_target = 2;
                        if empty {
                            c_f.get_or_insert_with(String::new);
                        }
                    }
                    "t" if in_cell && in_rph == 0 => text_target = 3,
                    "rPh" => in_rph += 1,
                    "mergeCell" => {
                        if let Some(r) = attr(&attrs, "ref").and_then(range_ref) {
                            t.merged.push(r);
                        }
                    }
                    _ => {}
                },
                Ev::Text(s) => match text_target {
                    1 => c_v.get_or_insert_with(String::new).push_str(&s),
                    2 => c_f.get_or_insert_with(String::new).push_str(&s),
                    3 => c_is.push_str(&s),
                    _ => {}
                },
                Ev::End { name } => match name {
                    "v" | "f" | "t" => text_target = 0,
                    "rPh" => in_rph = in_rph.saturating_sub(1),
                    "c" if in_cell => {
                        in_cell = false;
                        let cell = self.cell(&c_type, c_style, c_v.take(), c_f.take(), &c_is);
                        cells += 1;
                        if cells > MAX_CELLS {
                            return Err(Error::Limit("cells"));
                        }
                        if cell.value != Value::Empty || cell.formula.is_some() {
                            while t.rows.len() <= row {
                                t.rows.push(Vec::new());
                            }
                            let r = &mut t.rows[row];
                            while r.len() <= col {
                                r.push(Cell::empty());
                            }
                            r[col] = cell;
                            t.max_col = t.max_col.max(col + 1);
                        }
                        col += 1;
                    }
                    _ => {}
                },
            }
        }
        Ok(t)
    }

    fn cell(&self, t: &str, style: usize, v: Option<String>, f: Option<String>, is: &str) -> Cell {
        let fmt = self.styles.get(style);
        let value = match t {
            "s" => match v.as_deref().and_then(|v| v.trim().parse::<usize>().ok()).and_then(|i| self.shared.get(i)) {
                Some(s) => Value::Str(s.clone()),
                None => Value::Empty,
            },
            "inlineStr" => Value::Str(unescape_x(is)),
            "str" => Value::Str(unescape_x(v.as_deref().unwrap_or(""))),
            "b" => Value::Bool(v.as_deref().map(str::trim) == Some("1")),
            "e" => Value::Err(v.unwrap_or_default()),
            _ => match v {
                None => Value::Empty,
                Some(raw) => match raw.trim().parse::<f64>() {
                    Ok(n) if fmt.is_some_and(|f| f.0) => match iso_date(n, self.date1904) {
                        Some(iso) => Value::Date { serial: n, iso },
                        None => Value::Num(n, raw),
                    },
                    Ok(n) => Value::Num(n, raw),
                    Err(_) => Value::Str(raw),
                },
            },
        };
        let display = match &value {
            Value::Empty => String::new(),
            Value::Str(s) => s.clone(),
            Value::Bool(b) => String::from(if *b { "TRUE" } else { "FALSE" }),
            Value::Err(e) => e.clone(),
            Value::Date { serial, iso } => {
                let code = fmt.map(|f| f.1.to_ascii_lowercase()).unwrap_or_default();
                let date_part = code.contains('y') || code.contains('d');
                let time_part = code.contains('h') || code.contains('s');
                match (date_part, time_part) {
                    (_, false) => iso[..10].into(),
                    (false, true) => iso.get(11..).unwrap_or("00:00:00").into(),
                    (true, true) if serial.fract() == 0.0 => iso[..10].into(),
                    (true, true) => iso.replacen('T', " ", 1),
                }
            }
            Value::Num(n, _) => display_number(*n, fmt.map(|f| f.1.as_str()).unwrap_or("General")),
        };
        Cell { value, display, formula: f }
    }
}

/// Number shown through a format: General, `@`, zero padding (`00000`), fixed decimals,
/// thousands separators, percent and quoted literals. Anything else: General.
pub fn display_number(n: f64, code: &str) -> String {
    let section = code.split(';').next().unwrap_or("");
    let lower = section.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "general" || lower == "@" {
        return general(n);
    }
    // literal text and placeholders
    let mut pre = String::new();
    let mut post = String::new();
    let mut pat = String::new();
    let mut chars = section.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut lit = String::new();
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                    lit.push(d);
                }
                if pat.is_empty() { pre.push_str(&lit) } else { post.push_str(&lit) }
            }
            '\\' => {
                if let Some(d) = chars.next() {
                    if pat.is_empty() { pre.push(d) } else { post.push(d) }
                }
            }
            '[' => {
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
            }
            '_' | '*' => {
                chars.next();
            }
            '0' | '#' | '?' | '.' | ',' | '%' if post.is_empty() => pat.push(c),
            _ => {
                if pat.is_empty() {
                    pre.push(c)
                } else {
                    post.push(c)
                }
            }
        }
    }
    if pat.is_empty() || lower.contains("general") {
        let strip = |s: &str| s.replace("General", "").replace("general", "").replace('@', "");
        return format!("{}{}{}", strip(&pre), general(n), strip(&post));
    }
    let percent = pat.contains('%');
    let v = if percent { n * 100.0 } else { n };
    let (int_pat, frac_pat) = match pat.find('.') {
        Some(i) => (&pat[..i], &pat[i + 1..]),
        None => (pat.as_str(), ""),
    };
    let decimals = frac_pat.chars().filter(|c| matches!(c, '0' | '#' | '?')).count();
    let min_int = int_pat.chars().filter(|&c| c == '0').count();
    let grouping = int_pat.contains(',') && int_pat.trim_end_matches(',').contains(',');
    let s = format!("{:.*}", decimals, v.abs());
    let (ip, fp) = match s.find('.') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s.as_str(), ""),
    };
    let mut ip = String::from(ip.trim_start_matches('0'));
    while ip.len() < min_int {
        ip.insert(0, '0');
    }
    if grouping {
        let b = ip.as_bytes();
        let mut g = String::new();
        for (i, ch) in b.iter().enumerate() {
            if i > 0 && (b.len() - i) % 3 == 0 {
                g.push(',');
            }
            g.push(*ch as char);
        }
        ip = g;
    }
    let mut fp = String::from(fp);
    // `#` decimals drop trailing zeros
    let required = frac_pat.chars().filter(|&c| c == '0').count();
    while fp.len() > required && fp.ends_with('0') {
        fp.pop();
    }
    let sign = if v < 0.0 && (ip.trim_matches(|c| c == '0' || c == ',').len() + fp.trim_matches('0').len()) > 0 {
        "-"
    } else {
        ""
    };
    let num = if fp.is_empty() { ip } else { format!("{ip}.{fp}") };
    format!("{sign}{pre}{num}{}{post}", if percent { "%" } else { "" })
}

/// Excel's General format, close enough: whole numbers in full up to 15 digits, others in
/// the shortest form with at most 10 decimals.
pub fn general(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    let s = format!("{n}");
    if s.contains('e') || s.len() <= 12 {
        return s;
    }
    let r = format!("{:.10}", n);
    let r = r.trim_end_matches('0').trim_end_matches('.');
    String::from(r)
}

/// ISO date of an Excel serial (1900 system with its 1900-02-29, or 1904).
pub fn iso_date(serial: f64, date1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let days = serial.floor() as i64;
    let mut secs = ((serial - serial.floor()) * 86_400.0).round() as i64;
    let mut days = days;
    if secs >= 86_400 {
        secs -= 86_400;
        days += 1;
    }
    let (y, m, d) = if date1904 {
        civil(days + days_from_civil(1904, 1, 1))
    } else if days == 60 {
        (1900, 2, 29)
    } else if days == 0 {
        (1900, 1, 0)
    } else {
        civil(days + days_from_civil(1899, 12, 31) - if days > 60 { 1 } else { 0 })
    };
    let date = format!("{y:04}-{m:02}-{d:02}");
    if secs == 0 {
        Some(date)
    } else {
        Some(format!("{date}T{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60))
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Whether a number format code shows a date or time.
pub fn is_date_format(id: u32, code: &str) -> bool {
    if matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58) {
        return true;
    }
    let mut plain = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                let mut inner = String::new();
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                    inner.push(d);
                }
                let l = inner.to_ascii_lowercase();
                if matches!(l.as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
                    plain.push('h');
                }
            }
            c => plain.push(c.to_ascii_lowercase()),
        }
    }
    let plain = plain.replace("general", "");
    plain.contains(['y', 'd', 'h', 's']) || (plain.contains('m') && !plain.contains(['0', '#']))
}

fn builtin_format(id: u32) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        14 => "yyyy-mm-dd",
        15..=17 => "d-mmm-yy",
        18..=21 => "h:mm:ss",
        22 => "yyyy-mm-dd h:mm",
        27..=31 | 50..=58 => "yyyy-mm-dd",
        32..=36 => "h:mm:ss",
        37 | 38 => "#,##0",
        39 | 40 => "#,##0.00",
        45..=47 => "mm:ss",
        49 => "@",
        _ => "General",
    }
}

fn read_styles(b: &[u8]) -> Result<Vec<(bool, String)>, Error> {
    let mut custom: Vec<(u32, String)> = Vec::new();
    let mut out = Vec::new();
    let mut x = Xml::new(b)?;
    let mut in_xfs = false;
    while let Some(ev) = x.next()? {
        match ev {
            Ev::Start { name: "numFmt", attrs, .. } => {
                if let Some(id) = attr(&attrs, "numFmtId").and_then(|v| v.parse().ok()) {
                    custom.push((id, attr(&attrs, "formatCode").unwrap_or("").into()));
                }
            }
            Ev::Start { name: "cellXfs", empty, .. } => in_xfs = !empty,
            Ev::End { name: "cellXfs" } => in_xfs = false,
            Ev::Start { name: "xf", attrs, .. } if in_xfs => {
                let id: u32 = attr(&attrs, "numFmtId").and_then(|v| v.parse().ok()).unwrap_or(0);
                let code = custom
                    .iter()
                    .find(|(i, _)| *i == id)
                    .map(|(_, c)| c.clone())
                    .unwrap_or_else(|| builtin_format(id).into());
                out.push((is_date_format(id, &code), code));
            }
            _ => {}
        }
    }
    Ok(out)
}

fn read_shared(b: &[u8]) -> Result<Vec<String>, Error> {
    let mut out = Vec::new();
    let mut x = Xml::new(b)?;
    let mut cur = String::new();
    let mut in_si = false;
    let mut in_t = false;
    let mut in_rph = 0usize;
    while let Some(ev) = x.next()? {
        match ev {
            Ev::Start { name: "si", empty, .. } => {
                cur.clear();
                in_si = true;
                if empty {
                    out.push(String::new());
                    in_si = false;
                }
            }
            Ev::Start { name: "rPh", empty: false, .. } => in_rph += 1,
            Ev::End { name: "rPh" } => in_rph = in_rph.saturating_sub(1),
            Ev::Start { name: "t", empty: false, .. } if in_si && in_rph == 0 => in_t = true,
            Ev::End { name: "t" } => in_t = false,
            Ev::Text(s) if in_t => cur.push_str(&s),
            Ev::End { name: "si" } => {
                out.push(unescape_x(&cur));
                in_si = false;
            }
            _ => {}
        }
        if out.len() > 10_000_000 {
            return Err(Error::Limit("shared strings"));
        }
    }
    Ok(out)
}

fn read_rels(b: &[u8]) -> Result<Vec<(String, String, String)>, Error> {
    let mut out = Vec::new();
    let mut x = Xml::new(b)?;
    while let Some(ev) = x.next()? {
        if let Ev::Start { name: "Relationship", attrs, .. } = ev {
            out.push((
                attr(&attrs, "Id").unwrap_or("").into(),
                attr(&attrs, "Target").unwrap_or("").into(),
                attr(&attrs, "Type").unwrap_or("").into(),
            ));
        }
    }
    Ok(out)
}

fn rel_target<'a>(parts: &dyn Fn(&str) -> Option<&'a [u8]>, rels: &str, dir: &str, kind: &str) -> Option<String> {
    let r = read_rels(parts(rels)?).ok()?;
    r.into_iter().find(|(_, _, t)| t.ends_with(&format!("/{kind}"))).map(|(_, p, _)| resolve(dir, &p))
}

fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.into();
    }
    let mut segs: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for s in target.split('/') {
        match s {
            ".." => {
                segs.pop();
            }
            "." | "" => {}
            s => segs.push(s),
        }
    }
    segs.join("/")
}

/// `B3` → (row 2, col 1).
pub fn cell_ref(r: &str) -> Option<(usize, usize)> {
    let r = r.trim().replace('$', "");
    let split = r.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = r.split_at(split);
    if letters.is_empty() || letters.len() > 3 || !letters.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let mut c = 0usize;
    for b in letters.bytes() {
        c = c * 26 + (b - b'A' + 1) as usize;
    }
    let row: usize = digits.parse().ok()?;
    (row >= 1).then(|| (row - 1, c - 1))
}

fn range_ref(r: &str) -> Option<Range> {
    let (a, b) = r.split_once(':').unwrap_or((r, r));
    let (r1, c1) = cell_ref(a)?;
    let (r2, c2) = cell_ref(b)?;
    Some(Range { first_row: r1.min(r2), first_col: c1.min(c2), last_row: r1.max(r2), last_col: c1.max(c2) })
}

/// Undo the `ST_Xstring` escapes: `_xHHHH_` is the character U+HHHH.
pub fn unescape_x(s: &str) -> String {
    if !s.contains("_x") {
        return s.into();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'_'
            && i + 6 < b.len()
            && b[i + 1] == b'x'
            && b[i + 6] == b'_'
            && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit)
        {
            // all ASCII, so these are character boundaries
            if let Some(c) = u32::from_str_radix(&s[i + 2..i + 6], 16).ok().and_then(char::from_u32) {
                out.push(c);
                i += 7;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

// ---- a small XML pull reader (namespace prefixes dropped, entities decoded) ----

enum Ev<'a> {
    Start { name: &'a str, attrs: Vec<(&'a str, String)>, empty: bool },
    End { name: &'a str },
    Text(String),
}

struct Xml<'a> {
    s: &'a str,
    i: usize,
    depth: usize,
}

fn attr<'a>(attrs: &'a [(&str, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn decode_entities(s: &str) -> Result<String, Error> {
    if !s.contains('&') {
        return Ok(s.into());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').ok_or_else(|| Error::Xml("unterminated entity".into()))?;
        let ent = &after[..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => {
                u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32)
            }
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => return Err(Error::Xml(format!("unknown entity &{ent};"))),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

impl<'a> Xml<'a> {
    fn new(b: &'a [u8]) -> Result<Self, Error> {
        let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
        let s = std::str::from_utf8(b).map_err(|_| Error::Xml("not UTF-8".into()))?;
        Ok(Xml { s, i: 0, depth: 0 })
    }

    fn next(&mut self) -> Result<Option<Ev<'a>>, Error> {
        let s = self.s;
        loop {
            if self.i >= s.len() {
                return Ok(None);
            }
            let rest = &s[self.i..];
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.i += end;
                if self.depth == 0 {
                    continue;
                }
                return Ok(Some(Ev::Text(decode_entities(&rest[..end])?)));
            }
            if let Some(r) = rest.strip_prefix("<![CDATA[") {
                let end = r.find("]]>").ok_or_else(|| Error::Xml("unterminated CDATA".into()))?;
                self.i += 9 + end + 3;
                return Ok(Some(Ev::Text(r[..end].into())));
            }
            if rest.starts_with("<!--") {
                let end = rest.find("-->").ok_or_else(|| Error::Xml("unterminated comment".into()))?;
                self.i += end + 3;
                continue;
            }
            if rest.starts_with("<?") || rest.starts_with("<!") {
                let end = rest.find('>').ok_or_else(|| Error::Xml("unterminated declaration".into()))?;
                self.i += end + 1;
                continue;
            }
            if let Some(r) = rest.strip_prefix("</") {
                let end = r.find('>').ok_or_else(|| Error::Xml("unterminated end tag".into()))?;
                self.i += 2 + end + 1;
                self.depth = self.depth.saturating_sub(1);
                return Ok(Some(Ev::End { name: local(r[..end].trim()) }));
            }
            // start tag: find the closing '>' outside quotes
            let b = rest.as_bytes();
            let mut j = 1;
            let mut q = 0u8;
            while j < b.len() {
                match b[j] {
                    b'"' | b'\'' if q == 0 => q = b[j],
                    c if c == q => q = 0,
                    b'>' if q == 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if j >= b.len() {
                return Err(Error::Xml("unterminated start tag".into()));
            }
            let empty = b[j - 1] == b'/';
            let inner = &rest[1..if empty { j - 1 } else { j }];
            self.i += j + 1;
            let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
            let name = local(&inner[..name_end]);
            let mut attrs = Vec::new();
            let mut a = &inner[name_end..];
            loop {
                a = a.trim_start();
                if a.is_empty() {
                    break;
                }
                let eq = a.find('=').ok_or_else(|| Error::Xml("attribute without value".into()))?;
                let key = local(a[..eq].trim());
                let v = a[eq + 1..].trim_start();
                let qc = v
                    .chars()
                    .next()
                    .filter(|c| *c == '"' || *c == '\'')
                    .ok_or_else(|| Error::Xml("unquoted attribute".into()))?;
                let close = v[1..].find(qc).ok_or_else(|| Error::Xml("unterminated attribute".into()))?;
                attrs.push((key, decode_entities(&v[1..1 + close])?));
                a = &v[1 + close + 1..];
            }
            if !empty {
                self.depth += 1;
                if self.depth > 256 {
                    return Err(Error::Xml("nesting too deep".into()));
                }
            }
            return Ok(Some(Ev::Start { name, attrs, empty }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_formats() {
        assert_eq!(iso_date(1.0, false).unwrap(), "1900-01-01");
        assert_eq!(iso_date(60.0, false).unwrap(), "1900-02-29");
        assert_eq!(iso_date(61.0, false).unwrap(), "1900-03-01");
        assert_eq!(iso_date(46000.5, false).unwrap(), "2025-12-09T12:00:00");
        assert_eq!(iso_date(0.0, true).unwrap(), "1904-01-01");
        assert!(is_date_format(164, "yyyy\\-mm\\-dd"));
        assert!(is_date_format(165, "[$-412]yyyy\"년\" m\"월\" d\"일\""));
        assert!(!is_date_format(166, "#,##0\"원\""));
        assert!(!is_date_format(167, "0.00_);[Red]\\(0.00\\)"));
        assert_eq!(display_number(1234.0, "00000"), "01234");
        assert_eq!(display_number(12000.0, "#,##0\"원\""), "12,000원");
        assert_eq!(display_number(0.125, "0.0%"), "12.5%");
        assert_eq!(display_number(3.0, "General"), "3");
        assert_eq!(display_number(-1234.5, "#,##0.00"), "-1,234.50");
        assert_eq!(unescape_x("a_x000D_b_x005F_x0001_"), "a\rb_x0001_");
        assert_eq!(cell_ref("AB12"), Some((11, 27)));
    }
}
