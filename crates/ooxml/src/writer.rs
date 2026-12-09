//! The workbook writer.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::xml::{escape_attr, escape_text};
use crate::{MAX_CELL_UNITS, MAX_COLS, MAX_ROWS, Package, Part, Value, col_name, number_shape};

/// How a sheet looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetOptions {
    /// Leading rows that are headers: bold, frozen, repeated when a sheet is split.
    pub header_rows: usize,
    /// Columns (0-based) formatted as Text (`@`), so values typed into them later stay text.
    pub text_columns: Vec<usize>,
    /// Add a filter button to each header cell (needs `header_rows >= 1`).
    pub autofilter: bool,
}

/// A cell position in the output: sheet index (after splitting), 0-based row and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellPos {
    /// Index of the sheet in the package.
    pub sheet: usize,
    /// 0-based row in that sheet.
    pub row: usize,
    /// 0-based column.
    pub col: usize,
}

/// What the writer had to change to fit Excel's limits. Empty when nothing changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Text cells longer than 32,767 UTF-16 code units, cut to that length, with the
    /// original length.
    pub truncated_cells: Vec<(CellPos, usize)>,
    /// Rows with more than 16,384 cells: input row (0-based, per input sheet), cells dropped.
    pub dropped_cells: Vec<(usize, usize)>,
    /// Sheets split because they had more than 1,048,576 rows: the names written.
    pub split_sheets: Vec<Vec<String>>,
    /// Sheet names Excel would refuse, and what was written instead.
    pub renamed_sheets: Vec<(String, String)>,
    /// Cells given as [`Value::Number`] that are not canonical decimals, written as text.
    pub numbers_as_text: Vec<CellPos>,
}

impl Report {
    /// Whether the package holds every cell exactly as given.
    pub fn is_clean(&self) -> bool {
        self.truncated_cells.is_empty()
            && self.dropped_cells.is_empty()
            && self.split_sheets.is_empty()
            && self.renamed_sheets.is_empty()
            && self.numbers_as_text.is_empty()
    }
}

/// A cell background, for reports that mark cells (comparison results).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fill {
    /// No fill.
    #[default]
    None,
    /// Light green (`C6EFCE`, Excel's "Good").
    Added,
    /// Light red (`FFC7CE`, Excel's "Bad").
    Removed,
    /// Light yellow (`FFEB9C`, Excel's "Neutral").
    Changed,
}

impl Fill {
    fn rgb(self) -> &'static str {
        match self {
            Fill::None => "",
            Fill::Added => "FFC6EFCE",
            Fill::Removed => "FFFFC7CE",
            Fill::Changed => "FFFFEB9C",
        }
    }

    /// Index in styles.xml `<fills>` (0 and 1 are the two fills Excel requires).
    fn id(self) -> usize {
        match self {
            Fill::None => 0,
            Fill::Added => 2,
            Fill::Removed => 3,
            Fill::Changed => 4,
        }
    }
}

/// How one cell looks beyond its value. The default changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    /// Background.
    pub fill: Fill,
    /// Bold text.
    pub bold: bool,
    /// Text format (`@`) on a text cell, so an edit stays text. Number cells keep their
    /// number format.
    pub text: bool,
}

impl Look {
    fn is_plain(&self) -> bool {
        *self == Look::default()
    }
}

// Cell style indices in styles.xml.
const S_HEADER: usize = 1;
const S_TEXT: usize = 2;
const S_INT: usize = 3;
const S_DEC: usize = 4; // + fraction digits - 1, for 1..=15 digits
/// Styles 0..S_FIXED are always present; looks add more after them.
const S_FIXED: usize = 19;

/// The style index for a fixed style with a look on top (added to `extra` on first use).
fn styled(extra: &mut Vec<(usize, bool, Fill)>, style: usize, look: Look, number: bool) -> usize {
    if look.is_plain() {
        return style;
    }
    let fmt = if look.text && !number { 49 } else { num_fmt(style) };
    let key = (fmt, look.bold || style == S_HEADER, look.fill);
    let at = match extra.iter().position(|&k| k == key) {
        Some(i) => i,
        None => {
            extra.push(key);
            extra.len() - 1
        }
    };
    S_FIXED + at
}

/// The number format of a fixed style.
fn num_fmt(style: usize) -> usize {
    match style {
        S_TEXT => 49,
        S_INT => 1,
        s if s >= S_DEC => 164 + s - S_DEC,
        _ => 0,
    }
}

/// Width counted in Excel column units, East Asian wide characters as two.
fn display_width(s: &str) -> usize {
    s.split('\n')
        .map(|line| {
            line.chars()
                .map(|c| match c as u32 {
                    0x1100..=0x115F
                    | 0x2E80..=0x303E
                    | 0x3041..=0x33FF
                    | 0x3400..=0x4DBF
                    | 0x4E00..=0x9FFF
                    | 0xA000..=0xA4CF
                    | 0xAC00..=0xD7A3
                    | 0xF900..=0xFAFF
                    | 0xFE30..=0xFE4F
                    | 0xFF00..=0xFF60
                    | 0xFFE0..=0xFFE6
                    | 0x1F300..=0x1F64F
                    | 0x1F900..=0x1F9FF
                    | 0x20000..=0x3FFFD => 2,
                    _ => 1,
                })
                .sum()
        })
        .max()
        .unwrap_or(0)
}

/// Rows whose widths are measured (the rest rarely change the picture).
const WIDTH_ROWS: usize = 2000;

/// The longest prefix of `s` that fits in `units` UTF-16 code units.
fn cut_units(s: &str, units: usize) -> &str {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        used += c.len_utf16();
        if used > units {
            return &s[..i];
        }
    }
    s
}

/// A sheet name Excel accepts: no `: \ / ? * [ ]`, not starting or ending with `'`, 1 to 31
/// UTF-16 units, not `History`.
pub fn sheet_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']') || (c as u32) < 0x20 { '_' } else { c })
        .collect();
    let trimmed = s.trim_matches('\'').to_string();
    s = String::from(cut_units(trimmed.trim(), 31));
    if s.is_empty() {
        s = String::from("Sheet");
    }
    if s.eq_ignore_ascii_case("history") {
        s.push('_');
    }
    s
}

fn fold(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// An owned copy of a header cell, to repeat it on continuation sheets.
#[derive(Clone, Debug)]
enum Owned {
    Empty,
    Text(String),
    Number(String),
}

struct Sheet {
    name: String,
    opts: SheetOptions,
    data: String,
    rows: usize,
    cols: usize,
    widths: Vec<usize>,
}

/// Writes a workbook sheet by sheet, row by row. Memory is the sheet XML plus the shared
/// string table, so large tables do not need to be held as values.
pub struct WorkbookWriter {
    sheets: Vec<Sheet>,
    sst: BTreeMap<String, u32>,
    sst_refs: usize,
    report: Report,
    headers: Vec<(Vec<Owned>, Vec<Look>)>,
    input_row: usize,
    base_name: String,
    split_parts: Vec<String>,
    /// Styles added for looks: (number format, bold, fill), index = S_FIXED + position.
    extra_xfs: Vec<(usize, bool, Fill)>,
}

impl Default for WorkbookWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkbookWriter {
    /// An empty workbook.
    pub fn new() -> Self {
        WorkbookWriter {
            sheets: Vec::new(),
            sst: BTreeMap::new(),
            sst_refs: 0,
            report: Report::default(),
            headers: Vec::new(),
            input_row: 0,
            base_name: String::new(),
            split_parts: Vec::new(),
            extra_xfs: Vec::new(),
        }
    }

    fn unique_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.sheets.iter().any(|s| fold(&s.name) == fold(n));
        if !taken(wanted) {
            return String::from(wanted);
        }
        for k in 2.. {
            let suffix = format!(" ({k})");
            let base = cut_units(wanted, 31 - suffix.len());
            let n = format!("{base}{suffix}");
            if !taken(&n) {
                return n;
            }
        }
        unreachable!()
    }

    fn close_split(&mut self) {
        if self.split_parts.len() > 1 {
            self.report.split_sheets.push(core::mem::take(&mut self.split_parts));
        }
        self.split_parts.clear();
    }

    fn open(&mut self, wanted: &str, opts: SheetOptions) {
        let name = self.unique_name(wanted);
        self.split_parts.push(name.clone());
        self.sheets.push(Sheet { name, opts, data: String::new(), rows: 0, cols: 0, widths: Vec::new() });
    }

    /// Starts a new sheet; the rows pushed next go into it. A name Excel would refuse (or a
    /// duplicate) is changed and reported.
    pub fn start_sheet(&mut self, name: &str, opts: SheetOptions) {
        self.close_split();
        let clean = sheet_name(name);
        let wanted = self.unique_name(&clean);
        if wanted != name {
            self.report.renamed_sheets.push((String::from(name), wanted.clone()));
        }
        self.base_name = wanted.clone();
        self.headers.clear();
        self.input_row = 0;
        self.open(&wanted, opts);
    }

    /// Appends a row to the current sheet (starting a sheet named `Sheet1` if none).
    pub fn push_row(&mut self, cells: &[Value<'_>]) {
        self.push(cells, &[]);
    }

    /// Appends a row whose cells have a [`Look`] each (background, bold, text format). A row
    /// of default looks is written exactly as [`push_row`](Self::push_row) writes it.
    pub fn push_row_styled(&mut self, cells: &[(Value<'_>, Look)]) {
        let values: Vec<Value<'_>> = cells.iter().map(|c| c.0).collect();
        let looks: Vec<Look> = cells.iter().map(|c| c.1).collect();
        self.push(&values, &looks);
    }

    fn push(&mut self, cells: &[Value<'_>], looks: &[Look]) {
        if self.sheets.is_empty() {
            self.start_sheet("Sheet1", SheetOptions::default());
        }
        let header_rows = self.sheets.last().map_or(0, |s| s.opts.header_rows);
        if self.input_row < header_rows {
            self.headers.push((
                cells
                    .iter()
                    .map(|c| match c {
                        Value::Empty => Owned::Empty,
                        Value::Text(t) => Owned::Text(String::from(*t)),
                        Value::Number(n) => Owned::Number(String::from(*n)),
                    })
                    .collect(),
                looks.to_vec(),
            ));
        }
        if self.sheets.last().is_some_and(|s| s.rows >= MAX_ROWS) {
            // Continue on a new sheet, repeating the header rows.
            let opts = self.sheets.last().map(|s| s.opts.clone()).unwrap_or_default();
            let n = self.split_parts.len() + 1;
            let suffix = format!(" ({n})");
            let base = String::from(cut_units(&self.base_name, 31 - suffix.len()));
            self.open(&format!("{base}{suffix}"), opts);
            let headers = core::mem::take(&mut self.headers);
            for (h, hl) in &headers {
                let vals: Vec<Value<'_>> = h
                    .iter()
                    .map(|o| match o {
                        Owned::Empty => Value::Empty,
                        Owned::Text(t) => Value::Text(t),
                        Owned::Number(n) => Value::Number(n),
                    })
                    .collect();
                self.write_row(&vals, hl, true);
            }
            self.headers = headers;
        }
        let is_header = self.input_row < header_rows;
        if cells.len() > MAX_COLS {
            self.report.dropped_cells.push((self.input_row, cells.len() - MAX_COLS));
        }
        self.write_row(&cells[..cells.len().min(MAX_COLS)], looks, is_header);
        self.input_row += 1;
    }

    fn write_row(&mut self, cells: &[Value<'_>], looks: &[Look], is_header: bool) {
        let sheet_index = self.sheets.len() - 1;
        let sheet = self.sheets.last_mut().expect("a sheet is open");
        let r = sheet.rows + 1;
        sheet.data.push_str("<row r=\"");
        sheet.data.push_str(&r.to_string());
        sheet.data.push_str("\">");
        let measure = sheet.rows < WIDTH_ROWS;
        for (col, cell) in cells.iter().enumerate() {
            let pos = CellPos { sheet: sheet_index, row: sheet.rows, col };
            let text_col = sheet.opts.text_columns.contains(&col);
            let (text, style, number): (&str, usize, bool) = match *cell {
                Value::Empty => continue,
                Value::Number(n) => match number_shape(n) {
                    Some(frac) => (n, if frac == 0 { S_INT } else { S_DEC + frac - 1 }, true),
                    None => {
                        self.report.numbers_as_text.push(pos);
                        (n, if text_col { S_TEXT } else { 0 }, false)
                    }
                },
                Value::Text(t) => (t, if text_col { S_TEXT } else { 0 }, false),
            };
            let style = if is_header { S_HEADER } else { style };
            let style = match looks.get(col) {
                Some(&look) => styled(&mut self.extra_xfs, style, look, number),
                None => style,
            };
            let mut text = text;
            if !number {
                let units: usize = text.chars().map(char::len_utf16).sum();
                if units > MAX_CELL_UNITS {
                    self.report.truncated_cells.push((pos, units));
                    text = cut_units(text, MAX_CELL_UNITS);
                }
            }
            if measure {
                if sheet.widths.len() <= col {
                    sheet.widths.resize(col + 1, 0);
                }
                let w = if number { text.len() } else { display_width(text) };
                sheet.widths[col] = sheet.widths[col].max(if is_header { w + w / 5 + 2 } else { w });
            }
            sheet.data.push_str("<c r=\"");
            sheet.data.push_str(&col_name(col));
            sheet.data.push_str(&r.to_string());
            sheet.data.push('"');
            if style != 0 {
                sheet.data.push_str(" s=\"");
                sheet.data.push_str(&style.to_string());
                sheet.data.push('"');
            }
            if number {
                sheet.data.push_str("><v>");
                sheet.data.push_str(text);
                sheet.data.push_str("</v></c>");
            } else {
                let next = self.sst.len() as u32;
                let idx = *self.sst.entry(String::from(text)).or_insert(next);
                self.sst_refs += 1;
                sheet.data.push_str(" t=\"s\"><v>");
                sheet.data.push_str(&idx.to_string());
                sheet.data.push_str("</v></c>");
            }
            sheet.cols = sheet.cols.max(col + 1);
        }
        sheet.data.push_str("</row>");
        sheet.rows += 1;
    }

    /// The finished package and what had to change.
    pub fn finish(mut self) -> Package {
        self.close_split();
        if self.sheets.is_empty() {
            self.start_sheet("Sheet1", SheetOptions::default());
        }
        let mut parts = Vec::new();
        let n = self.sheets.len();
        let mut ct = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>",
        );
        for i in 1..=n {
            ct.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"));
        }
        ct.push_str("<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/><Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/></Types>");
        parts.push(Part { name: String::from("[Content_Types].xml"), data: ct.into_bytes() });
        parts.push(Part {
            name: String::from("_rels/.rels"),
            data: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>").into_bytes(),
        });
        parts.push(Part {
            name: String::from("docProps/app.xml"),
            data: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>proofworks ooxml</Application></Properties>").into_bytes(),
        });
        let mut wb = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><bookViews><workbookView activeTab=\"0\"/></bookViews><sheets>",
        );
        let mut defined = String::new();
        for (i, s) in self.sheets.iter().enumerate() {
            wb.push_str("<sheet name=\"");
            escape_attr(&s.name, &mut wb);
            wb.push_str(&format!("\" sheetId=\"{}\" r:id=\"rId{}\"/>", i + 1, i + 1));
            if let Some(range) = filter_range(s) {
                defined.push_str(&format!(
                    "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"{i}\" hidden=\"1\">'"
                ));
                escape_text(&s.name.replace('\'', "''"), &mut defined);
                defined.push_str("'!");
                defined.push_str(&absolute(&range));
                defined.push_str("</definedName>");
            }
        }
        wb.push_str("</sheets>");
        if !defined.is_empty() {
            wb.push_str("<definedNames>");
            wb.push_str(&defined);
            wb.push_str("</definedNames>");
        }
        wb.push_str("</workbook>");
        parts.push(Part { name: String::from("xl/workbook.xml"), data: wb.into_bytes() });
        let mut rels = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        );
        for i in 1..=n {
            rels.push_str(&format!("<Relationship Id=\"rId{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>"));
        }
        rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>", n + 1, n + 2));
        parts.push(Part { name: String::from("xl/_rels/workbook.xml.rels"), data: rels.into_bytes() });
        parts.push(Part { name: String::from("xl/styles.xml"), data: styles(&self.extra_xfs).into_bytes() });
        // Shared strings in index order.
        let mut order: Vec<(&String, u32)> = self.sst.iter().map(|(k, &v)| (k, v)).collect();
        order.sort_by_key(|&(_, v)| v);
        let mut sst = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{}\" uniqueCount=\"{}\">",
            self.sst_refs,
            order.len()
        );
        for (text, _) in order {
            sst.push_str("<si><t xml:space=\"preserve\">");
            escape_text(text, &mut sst);
            sst.push_str("</t></si>");
        }
        sst.push_str("</sst>");
        for (i, s) in self.sheets.into_iter().enumerate() {
            parts.push(Part {
                name: format!("xl/worksheets/sheet{}.xml", i + 1),
                data: sheet_xml(s, i == 0).into_bytes(),
            });
        }
        parts.push(Part { name: String::from("xl/sharedStrings.xml"), data: sst.into_bytes() });
        Package { parts, report: self.report }
    }
}

/// `A1:K20` as `$A$1:$K$20`.
fn absolute(range: &str) -> String {
    let mut out = String::new();
    for (i, cell) in range.split(':').enumerate() {
        if i > 0 {
            out.push(':');
        }
        let digits = cell.find(|c: char| c.is_ascii_digit()).unwrap_or(cell.len());
        out.push('$');
        out.push_str(&cell[..digits]);
        out.push('$');
        out.push_str(&cell[digits..]);
    }
    out
}

fn filter_range(s: &Sheet) -> Option<String> {
    if !s.opts.autofilter || s.opts.header_rows == 0 || s.cols == 0 {
        return None;
    }
    let h = s.opts.header_rows;
    Some(format!("A{h}:{}{}", col_name(s.cols - 1), s.rows.max(h)))
}

fn sheet_xml(s: Sheet, selected: bool) -> String {
    let mut x = String::with_capacity(s.data.len() + 1024);
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">");
    let dim =
        if s.rows == 0 || s.cols == 0 { String::from("A1") } else { format!("A1:{}{}", col_name(s.cols - 1), s.rows) };
    x.push_str(&format!("<dimension ref=\"{dim}\"/>"));
    x.push_str("<sheetViews><sheetView workbookViewId=\"0\"");
    if selected {
        x.push_str(" tabSelected=\"1\"");
    }
    let h = s.opts.header_rows;
    if h > 0 && s.rows > 0 {
        let top = format!("A{}", h + 1);
        x.push_str(&format!("><pane ySplit=\"{h}\" topLeftCell=\"{top}\" activePane=\"bottomLeft\" state=\"frozen\"/><selection pane=\"bottomLeft\" activeCell=\"{top}\" sqref=\"{top}\"/></sheetView></sheetViews>"));
    } else {
        x.push_str("/></sheetViews>");
    }
    x.push_str("<sheetFormatPr defaultRowHeight=\"16.5\"/>");
    let ncols = s.cols.max(s.opts.text_columns.iter().map(|&c| c + 1).max().unwrap_or(0));
    if ncols > 0 {
        x.push_str("<cols>");
        for c in 0..ncols.min(MAX_COLS) {
            let w = s.widths.get(c).copied().unwrap_or(0);
            let width = (w + 2).clamp(8, 60);
            x.push_str(&format!("<col min=\"{0}\" max=\"{0}\" width=\"{width}.7109375\" customWidth=\"1\"", c + 1));
            if s.opts.text_columns.contains(&c) {
                x.push_str(&format!(" style=\"{S_TEXT}\""));
            }
            x.push_str("/>");
        }
        x.push_str("</cols>");
    }
    x.push_str("<sheetData>");
    let range = filter_range(&s);
    x.push_str(&s.data);
    x.push_str("</sheetData>");
    if let Some(r) = range {
        x.push_str(&format!("<autoFilter ref=\"{r}\"/>"));
    }
    x.push_str("<pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/></worksheet>");
    x
}

fn styles(extra: &[(usize, bool, Fill)]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"15\">",
    );
    for d in 1..=15 {
        s.push_str(&format!("<numFmt numFmtId=\"{}\" formatCode=\"0.{}\"/>", 163 + d, "0".repeat(d)));
    }
    s.push_str("</numFmts><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"맑은 고딕\"/><family val=\"2\"/><charset val=\"129\"/></font><font><b/><sz val=\"11\"/><name val=\"맑은 고딕\"/><family val=\"2\"/><charset val=\"129\"/></font></fonts><fills count=\"{FILLS}\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>{COLOURS}</fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{XFS}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/><xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"1\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>");
    for d in 1..=15 {
        s.push_str(&format!(
            "<xf numFmtId=\"{}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>",
            163 + d
        ));
    }
    for &(fmt, bold, fill) in extra {
        s.push_str(&format!(
            "<xf numFmtId=\"{fmt}\" fontId=\"{}\" fillId=\"{}\" borderId=\"0\" xfId=\"0\"{}{}{}/>",
            usize::from(bold),
            fill.id(),
            if fmt != 0 { " applyNumberFormat=\"1\"" } else { "" },
            if bold { " applyFont=\"1\"" } else { "" },
            if fill != Fill::None { " applyFill=\"1\"" } else { "" },
        ));
    }
    // fills only when a look uses them, so plain workbooks stay byte-identical
    let colours: String = if extra.is_empty() {
        String::new()
    } else {
        [Fill::Added, Fill::Removed, Fill::Changed]
            .iter()
            .map(|f| format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/><bgColor indexed=\"64\"/></patternFill></fill>", f.rgb()))
            .collect()
    };
    let s = s
        .replace("{FILLS}", if extra.is_empty() { "2" } else { "5" })
        .replace("{COLOURS}", &colours)
        .replace("{XFS}", &(S_FIXED + extra.len()).to_string());
    let mut s = s;
    s.push_str("</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>");
    s
}
