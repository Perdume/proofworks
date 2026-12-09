//! Stand-in for the `ooxml` writer (PR #146, thread "엑셀 깨짐 해결") with the same API:
//! sheets and rows in, a list of parts out (the caller zips them). Text cells are shared
//! strings with the `ST_Xstring` escapes, numbers must be canonical decimals of at most 15
//! digits, the header row is bold and frozen, text columns get the `@` format. Replace with
//! `ooxml` when that PR merges.

use std::fmt::Write;

/// A cell to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// No cell.
    Empty,
    /// A string, kept exactly.
    Text(&'a str),
    /// A canonical decimal (see [`number_shape`]); anything else is written as text.
    Number(&'a str),
}

/// Per-sheet options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetOptions {
    /// Leading rows that are headers (bold, frozen).
    pub header_rows: usize,
    /// Columns formatted as Text (`@`).
    pub text_columns: Vec<usize>,
    /// Filter buttons on the header.
    pub autofilter: bool,
}

/// One part of the package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Entry name.
    pub name: String,
    /// Contents.
    pub data: Vec<u8>,
}

/// What had to change (the stand-in only reports numbers written as text).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// (sheet, row, col) of `Value::Number` cells that were not canonical.
    pub numbers_as_text: Vec<(usize, usize, usize)>,
}

impl Report {
    /// Nothing changed.
    pub fn is_clean(&self) -> bool {
        self.numbers_as_text.is_empty()
    }
}

/// A finished workbook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    /// Parts, `[Content_Types].xml` first.
    pub parts: Vec<Part>,
    /// What changed.
    pub report: Report,
}

/// If `s` is a canonical decimal of at most 15 digits, its number of decimals.
pub fn number_shape(s: &str) -> Option<usize> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) || (int.len() > 1 && int.starts_with('0')) {
        return None;
    }
    let frac_len = match frac {
        None => 0,
        Some(f) if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) || f.ends_with('0') => return None,
        Some(f) => f.len(),
    };
    if s.starts_with('-') && int == "0" && frac.is_none() {
        return None;
    }
    let digits = if int == "0" { 0 } else { int.len() } + frac_len;
    (digits <= 15).then_some(frac_len)
}

/// Column letters of a 0-based index.
pub fn col_name(mut col: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (col % 26) as u8);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// A sheet name Excel accepts: `[]:*?/\` replaced, at most 31 characters, not empty.
pub fn sheet_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if "[]:*?/\\".contains(c) || (c as u32) < 0x20 { '_' } else { c }).collect();
    let s = s.trim_matches('\'');
    let s: String = s.chars().take(31).collect();
    if s.trim().is_empty() { String::from("Sheet1") } else { s }
}

/// `ST_Xstring` text escaped for an XML text node.
fn xstring(s: &str, o: &mut String) {
    let b = s.as_bytes();
    for (i, c) in s.char_indices() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '\r' => o.push_str("&#13;"),
            '\t' | '\n' => o.push(c),
            '_' if b.len() >= i + 7
                && b[i + 1] == b'x'
                && b[i + 6] == b'_'
                && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit) =>
            {
                o.push_str("_x005F_")
            }
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {
                let _ = write!(o, "_x{:04X}_", c as u32);
            }
            c => o.push(c),
        }
    }
}

fn attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

struct Sheet {
    name: String,
    opts: SheetOptions,
    rows: String,
    nrows: usize,
    width: Vec<usize>,
}

/// Builds a workbook.
#[derive(Default)]
pub struct WorkbookWriter {
    sheets: Vec<Sheet>,
    strings: Vec<String>,
    index: std::collections::HashMap<String, usize>,
    decimals: Vec<usize>,
    report: Report,
}

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RNS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

impl WorkbookWriter {
    /// An empty workbook.
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a sheet; rows pushed next go to it.
    pub fn start_sheet(&mut self, name: &str, opts: SheetOptions) {
        let mut n = sheet_name(name);
        let base = n.clone();
        let mut k = 2;
        while self.sheets.iter().any(|s| s.name.to_lowercase() == n.to_lowercase()) {
            n = format!("{} ({k})", base.chars().take(26).collect::<String>());
            k += 1;
        }
        self.sheets.push(Sheet { name: n, opts, rows: String::new(), nrows: 0, width: Vec::new() });
    }

    fn style(&mut self, header: bool, text_col: bool, decimals: Option<usize>) -> usize {
        // 0 default, 1 bold, 2 text, 3 bold text, 4.. numbers with N decimals
        match decimals {
            Some(d) => {
                let i = match self.decimals.iter().position(|&x| x == d) {
                    Some(i) => i,
                    None => {
                        self.decimals.push(d);
                        self.decimals.len() - 1
                    }
                };
                4 + i
            }
            None => (header as usize) | ((text_col as usize) << 1),
        }
    }

    /// Append a row to the current sheet.
    pub fn push_row(&mut self, cells: &[Value<'_>]) {
        if self.sheets.is_empty() {
            self.start_sheet("Sheet1", SheetOptions::default());
        }
        let si = self.sheets.len() - 1;
        let r = self.sheets[si].nrows;
        let header = r < self.sheets[si].opts.header_rows;
        let mut xml = String::new();
        let _ = write!(xml, "<row r=\"{}\">", r + 1);
        for (c, v) in cells.iter().enumerate() {
            let text_col = self.sheets[si].opts.text_columns.contains(&c);
            let (txt, dec) = match *v {
                Value::Empty => continue,
                Value::Text(t) => (t, None),
                Value::Number(n) => match number_shape(n) {
                    Some(d) if !header => (n, Some(d)),
                    _ => {
                        if !header {
                            self.report.numbers_as_text.push((si, r, c));
                        }
                        (n, None)
                    }
                },
            };
            let w = txt.chars().map(|ch| if (ch as u32) >= 0x1100 { 2 } else { 1 }).sum::<usize>();
            let sw = &mut self.sheets[si].width;
            if sw.len() <= c {
                sw.resize(c + 1, 0);
            }
            sw[c] = sw[c].max(w);
            let s = self.style(header, text_col, dec);
            let sattr = if s == 0 { String::new() } else { format!(" s=\"{s}\"") };
            let refn = format!("{}{}", col_name(c), r + 1);
            match dec {
                Some(_) => {
                    let _ = write!(xml, "<c r=\"{refn}\"{sattr}><v>{txt}</v></c>");
                }
                None => {
                    let idx = match self.index.get(txt) {
                        Some(&i) => i,
                        None => {
                            self.strings.push(String::from(txt));
                            self.index.insert(String::from(txt), self.strings.len() - 1);
                            self.strings.len() - 1
                        }
                    };
                    let _ = write!(xml, "<c r=\"{refn}\"{sattr} t=\"s\"><v>{idx}</v></c>");
                }
            }
        }
        xml.push_str("</row>");
        self.sheets[si].rows.push_str(&xml);
        self.sheets[si].nrows += 1;
    }

    /// The parts of the finished workbook.
    pub fn finish(mut self) -> Package {
        if self.sheets.is_empty() {
            self.start_sheet("Sheet1", SheetOptions::default());
        }
        let mut parts = Vec::new();
        let mut ct = String::from(XML_HEAD);
        ct.push_str("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>");
        for i in 0..self.sheets.len() {
            let _ = write!(
                ct,
                "<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>",
                i + 1
            );
        }
        ct.push_str("<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/><Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/></Types>");
        parts.push(Part { name: "[Content_Types].xml".into(), data: ct.into_bytes() });
        let rels = format!(
            "{XML_HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{RNS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
        );
        parts.push(Part { name: "_rels/.rels".into(), data: rels.into_bytes() });
        let mut wb = format!(
            "{XML_HEAD}<workbook xmlns=\"{NS}\" xmlns:r=\"{RNS}\"><bookViews><workbookView/></bookViews><sheets>"
        );
        let mut wbrels =
            format!("{XML_HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (i, s) in self.sheets.iter().enumerate() {
            let _ = write!(wb, "<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", attr(&s.name), i + 1, i + 1);
            let _ = write!(
                wbrels,
                "<Relationship Id=\"rId{}\" Type=\"{RNS}/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
                i + 1,
                i + 1
            );
        }
        let n = self.sheets.len();
        wb.push_str("</sheets></workbook>");
        let _ = write!(
            wbrels,
            "<Relationship Id=\"rId{}\" Type=\"{RNS}/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId{}\" Type=\"{RNS}/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>",
            n + 1,
            n + 2
        );
        parts.push(Part { name: "xl/workbook.xml".into(), data: wb.into_bytes() });
        parts.push(Part { name: "xl/_rels/workbook.xml.rels".into(), data: wbrels.into_bytes() });
        // styles
        let mut st = format!("{XML_HEAD}<styleSheet xmlns=\"{NS}\">");
        let custom: Vec<(usize, usize)> =
            self.decimals.iter().enumerate().filter(|(_, d)| **d > 0).map(|(i, d)| (164 + i, *d)).collect();
        if !custom.is_empty() {
            let _ = write!(st, "<numFmts count=\"{}\">", custom.len());
            for (id, d) in &custom {
                let _ = write!(st, "<numFmt numFmtId=\"{id}\" formatCode=\"0.{}\"/>", "0".repeat(*d));
            }
            st.push_str("</numFmts>");
        }
        st.push_str("<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"맑은 고딕\"/><family val=\"2\"/></font><font><b/><sz val=\"11\"/><name val=\"맑은 고딕\"/><family val=\"2\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
        let _ = write!(st, "<cellXfs count=\"{}\">", 4 + self.decimals.len());
        st.push_str("<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/><xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"49\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\"/>");
        for (i, d) in self.decimals.iter().enumerate() {
            let id = if *d == 0 { 1 } else { 164 + i };
            let _ = write!(
                st,
                "<xf numFmtId=\"{id}\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>"
            );
        }
        st.push_str("</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>");
        // sheets
        for (i, s) in self.sheets.iter().enumerate() {
            let mut x = format!("{XML_HEAD}<worksheet xmlns=\"{NS}\" xmlns:r=\"{RNS}\">");
            let last_col = s.width.len().max(1) - 1;
            let _ = write!(x, "<dimension ref=\"A1:{}{}\"/>", col_name(last_col), s.nrows.max(1));
            if s.opts.header_rows > 0 {
                let _ = write!(
                    x,
                    "<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"{}\" topLeftCell=\"A{}\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
                    s.opts.header_rows,
                    s.opts.header_rows + 1
                );
            }
            if !s.width.is_empty() {
                x.push_str("<cols>");
                for (c, w) in s.width.iter().enumerate() {
                    let wd = ((*w).clamp(6, 60) + 2) as f64;
                    let style = if s.opts.text_columns.contains(&c) { " style=\"2\"" } else { "" };
                    let _ =
                        write!(x, "<col min=\"{}\" max=\"{}\" width=\"{wd}\" customWidth=\"1\"{style}/>", c + 1, c + 1);
                }
                x.push_str("</cols>");
            }
            x.push_str("<sheetData>");
            x.push_str(&s.rows);
            x.push_str("</sheetData>");
            if s.opts.autofilter && s.opts.header_rows > 0 && !s.width.is_empty() {
                let _ = write!(
                    x,
                    "<autoFilter ref=\"A{}:{}{}\"/>",
                    s.opts.header_rows,
                    col_name(last_col),
                    s.nrows.max(s.opts.header_rows)
                );
            }
            x.push_str("</worksheet>");
            parts.push(Part { name: format!("xl/worksheets/sheet{}.xml", i + 1), data: x.into_bytes() });
        }
        parts.push(Part { name: "xl/styles.xml".into(), data: st.into_bytes() });
        let mut ss = format!(
            "{XML_HEAD}<sst xmlns=\"{NS}\" count=\"{}\" uniqueCount=\"{}\">",
            self.strings.len(),
            self.strings.len()
        );
        for t in &self.strings {
            let sp = t.starts_with([' ', '\t', '\n']) || t.ends_with([' ', '\t', '\n']);
            ss.push_str(if sp { "<si><t xml:space=\"preserve\">" } else { "<si><t>" });
            xstring(t, &mut ss);
            ss.push_str("</t></si>");
        }
        ss.push_str("</sst>");
        parts.push(Part { name: "xl/sharedStrings.xml".into(), data: ss.into_bytes() });
        Package { parts, report: self.report }
    }
}
