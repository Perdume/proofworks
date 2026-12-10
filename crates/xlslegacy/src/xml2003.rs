//! Excel 2003 XML (SpreadsheetML 2003, `urn:schemas-microsoft-com:office:spreadsheet`):
//! one XML document with every sheet.
//!
//! Read: `Worksheet` (`ss:Name`, and `WorksheetOptions/Visible` for `SheetHidden` and
//! `SheetVeryHidden`), `Table`, `Column` (`ss:Index`, `ss:Span`, `ss:StyleID`), `Row`
//! (`ss:Index`, `ss:Span`, `ss:StyleID`), `Cell` (`ss:Index`, `ss:MergeAcross`,
//! `ss:MergeDown`, `ss:StyleID`, `ss:Formula` in `R1C1` turned into `A1`), `Data`
//! (`ss:Type` `String`, `Number`, `DateTime`, `Boolean`, `Error`; rich text runs joined),
//! `Styles/Style` (`ss:ID`, `ss:Parent`, `NumberFormat ss:Format`, Excel's named formats
//! such as `Short Date`, `Fixed`, `Percent` included) and `ExcelWorkbook/Date1904`.
//! A cell's comment (`Comment`) and phonetic text are not part of its value.

use crate::formula::r1c1_to_a1;
use crate::text;
use crate::xml::{Ev, Parser, XmlError};
use crate::{
    Builder, Cell, Error, Limits, NumFmt, Range, SheetInfo, SheetState, Source, Table, Value, Workbook, date, general,
    number_cell, text_cell,
};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

fn xml_err(e: XmlError) -> Error {
    match e {
        XmlError::Syntax(what, at) => Error::Xml(format!("{what} at byte {at}")),
        XmlError::TooDeep => Error::Limit("XML nesting depth"),
    }
}

/// An Excel 2003 XML workbook ready to read.
pub(crate) struct Doc {
    text: String,
    /// Number format code of each style, parents and `Default` followed.
    formats: BTreeMap<String, String>,
}

/// The format code of one of Excel's named number formats, or the code itself.
pub fn named_format(f: &str) -> &str {
    match f {
        "General" | "General Number" => "General",
        "General Date" => "yyyy-mm-dd h:mm",
        "Long Date" => "yyyy\"년\" m\"월\" d\"일\" dddd",
        "Medium Date" => "dd-mmm-yy",
        "Short Date" => "yyyy-mm-dd",
        "Long Time" => "h:mm:ss AM/PM",
        "Medium Time" => "h:mm AM/PM",
        "Short Time" => "h:mm",
        "Currency" => "\"₩\"#,##0.00;\\-\"₩\"#,##0.00",
        "Euro Currency" => "[$€-2] #,##0.00",
        "Fixed" => "0.00",
        "Standard" => "#,##0.00",
        "Percent" => "0.00%",
        "Scientific" => "0.00E+00",
        "Yes/No" => "\"Yes\";\"Yes\";\"No\"",
        "True/False" => "\"True\";\"True\";\"False\"",
        "On/Off" => "\"On\";\"On\";\"Off\"",
        other => other,
    }
}

/// Opens an Excel 2003 XML workbook (UTF-8, UTF-16 with a byte order mark, or the
/// character set its declaration names).
pub fn open(bytes: &[u8]) -> Result<Workbook, Error> {
    let (text, sniffed) = text::decode_sniffed(bytes);
    let mut p = Parser::new(&text);
    let mut sheets = Vec::new();
    let mut date1904 = false;
    struct Def {
        parent: Option<String>,
        format: Option<String>,
    }
    let mut defs: BTreeMap<String, Def> = BTreeMap::new();
    let mut style: Option<String> = None;
    let mut in_styles = false;
    let mut in_options = false;
    let mut in_visible = false;
    let mut visible = String::new();
    let mut in_book = false;
    let mut in_sheet = false;
    while let Some(ev) = p.next().map_err(xml_err)? {
        match ev {
            Ev::Start { name: "Styles", empty } => in_styles = !empty,
            Ev::End { name: "Styles" } => in_styles = false,
            Ev::Start { name: "Style", empty } if in_styles => {
                let id = String::from(p.attr("ID").unwrap_or(""));
                let parent = p.attr("Parent").map(String::from);
                defs.insert(id.clone(), Def { parent, format: None });
                style = if empty { None } else { Some(id) };
            }
            Ev::End { name: "Style" } => style = None,
            Ev::Start { name: "NumberFormat", .. } if style.is_some() => {
                if let (Some(id), Some(f)) = (&style, p.attr("Format")) {
                    if let Some(d) = defs.get_mut(id) {
                        d.format = Some(String::from(named_format(f)));
                    }
                }
            }
            Ev::Start { name: "ExcelWorkbook", empty } => in_book = !empty,
            Ev::End { name: "ExcelWorkbook" } => in_book = false,
            Ev::Start { name: "Date1904", .. } if in_book => date1904 = true,
            Ev::Start { name: "Worksheet", empty } => {
                let name = String::from(p.attr("Name").unwrap_or(""));
                let index = sheets.len();
                let name = if name.is_empty() { format!("Sheet{}", index + 1) } else { name };
                sheets.push(SheetInfo { name, state: SheetState::Visible, index });
                in_sheet = !empty;
            }
            Ev::End { name: "Worksheet" } => in_sheet = false,
            Ev::Start { name: "Table", empty: false } if in_sheet => p.skip_element().map_err(xml_err)?,
            Ev::Start { name: "WorksheetOptions", empty } if in_sheet => in_options = !empty,
            Ev::End { name: "WorksheetOptions" } => in_options = false,
            Ev::Start { name: "Visible", empty: false } if in_options => {
                in_visible = true;
                visible.clear();
            }
            Ev::Text(t) if in_visible => visible.push_str(&t),
            Ev::End { name: "Visible" } if in_visible => {
                in_visible = false;
                if let Some(s) = sheets.last_mut() {
                    s.state = match visible.trim() {
                        "SheetHidden" => SheetState::Hidden,
                        "SheetVeryHidden" => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    };
                }
            }
            _ => {}
        }
    }
    // each style's format: its own, else its parents', else Default's, else General
    let mut formats = BTreeMap::new();
    for id in defs.keys() {
        let mut cur = Some(id.as_str());
        let mut found = None;
        let mut steps = 0;
        while let Some(c) = cur {
            steps += 1;
            if steps > 64 {
                break;
            }
            match defs.get(c) {
                Some(d) => {
                    if let Some(f) = &d.format {
                        found = Some(f.clone());
                        break;
                    }
                    cur = d.parent.as_deref();
                }
                None => break,
            }
        }
        if found.is_none() && id != "Default" {
            found = defs.get("Default").and_then(|d| d.format.clone());
        }
        formats.insert(id.clone(), found.unwrap_or_else(|| String::from("General")));
    }
    Ok(Workbook { sheets, src: Source::Xml(Doc { text, formats }), date1904, charset: sniffed.charset })
}

#[derive(Default)]
struct RawCell {
    row: usize,
    col: usize,
    style: Option<String>,
    formula: Option<String>,
    kind: Option<String>,
    data: Option<String>,
}

impl Doc {
    pub(crate) fn read(&self, index: usize, date1904: bool, limits: &Limits) -> Result<Table, Error> {
        let mut p = Parser::new(&self.text);
        let mut b = Builder::new(self.text.len(), limits);
        let mut fmts: BTreeMap<&str, NumFmt> = BTreeMap::new();
        let general_fmt = NumFmt::parse("General");
        let mut seen = 0usize;
        let mut in_sheet = false;
        let mut in_table = false;
        let mut col_styles: BTreeMap<usize, String> = BTreeMap::new();
        let mut next_col_def = 0usize;
        let mut row = 0usize;
        let mut next_row = 0usize;
        let mut row_style: Option<String> = None;
        let mut col = 0usize;
        let mut cell: Option<RawCell> = None;
        let mut data_depth = 0usize;
        let mut skip_depth = 0usize; // inside Comment or PhoneticText
        while let Some(ev) = p.next().map_err(xml_err)? {
            match ev {
                Ev::Start { name: "Worksheet", empty } => {
                    if seen == index && !empty {
                        in_sheet = true;
                    } else if !empty {
                        p.skip_element().map_err(xml_err)?;
                    }
                    seen += 1;
                }
                Ev::End { name: "Worksheet" } if in_sheet => break,
                _ if !in_sheet => {}
                Ev::Start { name: "Table", empty } => {
                    in_table = !empty;
                    next_row = 0;
                }
                Ev::End { name: "Table" } => in_table = false,
                _ if !in_table => {
                    // WorksheetOptions, conditional formats, …
                }
                Ev::Start { name: "Column", .. } if cell.is_none() => {
                    let at = p.attr("Index").and_then(|s| s.trim().parse::<usize>().ok()).filter(|&n| n >= 1);
                    let first = at.map_or(next_col_def, |n| n - 1);
                    let span =
                        p.attr("Span").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0).min(crate::MAX_COLS);
                    if let Some(st) = p.attr("StyleID") {
                        for c in first..=(first + span).min(crate::MAX_COLS - 1) {
                            col_styles.insert(c, String::from(st));
                        }
                    }
                    next_col_def = first + span + 1;
                }
                Ev::Start { name: "Row", empty } if cell.is_none() => {
                    row = match p.attr("Index").and_then(|s| s.trim().parse::<usize>().ok()) {
                        Some(n) if n >= 1 => n - 1,
                        _ => next_row,
                    };
                    if row >= crate::MAX_ROWS {
                        return Err(Error::Limit("rows"));
                    }
                    let span = p.attr("Span").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                    next_row = row.saturating_add(span).saturating_add(1);
                    row_style = p.attr("StyleID").map(String::from);
                    col = 0;
                    if empty {
                        row_style = None;
                    }
                }
                Ev::End { name: "Row" } => row_style = None,
                Ev::Start { name: "Cell", empty } if cell.is_none() && skip_depth == 0 => {
                    if let Some(n) = p.attr("Index").and_then(|s| s.trim().parse::<usize>().ok()) {
                        if n >= 1 {
                            col = n - 1;
                        }
                    }
                    if col >= crate::MAX_COLS {
                        return Err(Error::Limit("columns"));
                    }
                    let across = p.attr("MergeAcross").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                    let down = p.attr("MergeDown").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
                    if across > 0 || down > 0 {
                        b.merge(Range {
                            first_row: row,
                            first_col: col,
                            last_row: row.saturating_add(down).min(crate::MAX_ROWS - 1),
                            last_col: col.saturating_add(across).min(crate::MAX_COLS - 1),
                        })?;
                    }
                    let style = p
                        .attr("StyleID")
                        .map(String::from)
                        .or_else(|| row_style.clone())
                        .or_else(|| col_styles.get(&col).cloned());
                    let raw = RawCell {
                        row,
                        col,
                        style,
                        formula: p.attr("Formula").map(|f| r1c1_to_a1(f, row, col)),
                        kind: None,
                        data: None,
                    };
                    col = col.saturating_add(across).saturating_add(1);
                    if empty {
                        self.put(&mut b, raw, &mut fmts, &general_fmt, date1904)?;
                    } else {
                        cell = Some(raw);
                    }
                }
                Ev::Start { name: "Comment" | "PhoneticText", empty: false } if cell.is_some() => skip_depth += 1,
                Ev::End { name: "Comment" | "PhoneticText" } if skip_depth > 0 => skip_depth -= 1,
                Ev::Start { name: "Data", empty } if skip_depth == 0 => {
                    if let Some(c) = &mut cell {
                        if data_depth == 0 {
                            c.kind = p.attr("Type").map(String::from);
                            c.data = Some(String::new());
                        }
                        if !empty {
                            data_depth += 1;
                        }
                    }
                }
                Ev::Start { empty: false, .. } if data_depth > 0 => data_depth += 1,
                Ev::End { .. } if data_depth > 1 => data_depth -= 1,
                Ev::End { name: "Data" } if data_depth == 1 => data_depth = 0,
                Ev::Text(t) if data_depth > 0 && skip_depth == 0 => {
                    if let Some(d) = cell.as_mut().and_then(|c| c.data.as_mut()) {
                        d.push_str(&t);
                        b.check_text(d)?;
                    }
                }
                Ev::End { name: "Cell" } if skip_depth == 0 => {
                    if let Some(raw) = cell.take() {
                        self.put(&mut b, raw, &mut fmts, &general_fmt, date1904)?;
                    }
                    data_depth = 0;
                }
                _ => {}
            }
        }
        Ok(b.finish())
    }

    fn put<'s>(
        &'s self,
        b: &mut Builder,
        raw: RawCell,
        fmts: &mut BTreeMap<&'s str, NumFmt>,
        general_fmt: &NumFmt,
        date1904: bool,
    ) -> Result<(), Error> {
        let code = raw
            .style
            .as_deref()
            .and_then(|s| self.formats.get_key_value(s))
            .or_else(|| self.formats.get_key_value("Default"));
        let fmt = match code {
            Some((k, code)) => &*fmts.entry(k.as_str()).or_insert_with(|| NumFmt::parse(code)),
            None => general_fmt,
        };
        let mut cell = match (raw.kind.as_deref(), raw.data) {
            (_, None) => Cell::empty(),
            (Some("Number"), Some(d)) => {
                let s = d.trim();
                match s.parse::<f64>() {
                    Ok(n) if n.is_finite() && !s.contains(['i', 'I', 'n', 'N']) => {
                        number_cell(n, String::from(s), fmt, date1904)
                    }
                    _ => text_cell(d, fmt),
                }
            }
            (Some("DateTime"), Some(d)) => match date::from_iso(&d, date1904) {
                Some(n) => {
                    let value = match date::iso(n, date1904) {
                        Some(iso) => Value::Date { serial: n, iso },
                        None => Value::Num(n, general(n)),
                    };
                    Cell { value, display: fmt.number(n, date1904), formula: None }
                }
                None => text_cell(d, fmt),
            },
            (Some("Boolean"), Some(d)) => match d.trim() {
                "1" | "true" | "TRUE" | "True" => {
                    Cell { value: Value::Bool(true), display: String::from("TRUE"), formula: None }
                }
                "0" | "false" | "FALSE" | "False" => {
                    Cell { value: Value::Bool(false), display: String::from("FALSE"), formula: None }
                }
                _ => text_cell(d, fmt),
            },
            (Some("Error"), Some(d)) => {
                let e = String::from(d.trim());
                Cell { value: Value::Err(e.clone()), display: e, formula: None }
            }
            (_, Some(d)) => text_cell(d, fmt),
        };
        cell.formula = raw.formula;
        b.put(raw.row, raw.col, cell)
    }
}
