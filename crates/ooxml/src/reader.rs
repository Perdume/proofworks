//! Reads cell values back from a SpreadsheetML package (the parts of an `.xlsx`).
//!
//! Enough of the format to check what [`crate::WorkbookWriter`] wrote, and to read simple
//! workbooks from other writers: sheets in workbook order, shared strings (plain and rich
//! text), inline strings, numbers, booleans, errors and formula results. `_xHHHH_` escapes
//! are decoded as Excel does.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::col_index;
use crate::xml::{Token, XmlError, tokenize, unescape_xstring};

/// A cell value as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    /// No cell, or an empty one.
    Empty,
    /// A string (shared, inline or formula result).
    Text(String),
    /// A number, as written in the file.
    Number(String),
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// An error value such as `#N/A`.
    Error(String),
}

/// One sheet: its name and a dense grid of rows (trailing empty cells dropped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    /// Sheet name.
    pub name: String,
    /// Rows from row 1; missing rows are empty vectors.
    pub rows: Vec<Vec<Cell>>,
    /// Style index of each non-empty cell, by (row, col), 0-based.
    pub styles: BTreeMap<(usize, usize), usize>,
}

/// Why reading failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// A required part is missing.
    MissingPart(String),
    /// A part is not UTF-8.
    NotUtf8(String),
    /// A part is not well-formed XML.
    Xml(String, XmlError),
    /// A cell reference or shared string index is invalid.
    Invalid(String),
}

fn text<'a>(parts: &'a [(&str, &[u8])], name: &str) -> Result<Option<&'a str>, ReadError> {
    match parts.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        None => Ok(None),
        Some((_, d)) => {
            let d = d.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(d);
            core::str::from_utf8(d).map(Some).map_err(|_| ReadError::NotUtf8(String::from(name)))
        }
    }
}

fn tokens<'a>(src: &'a str, name: &str) -> Result<Vec<Token<'a>>, ReadError> {
    tokenize(src).map_err(|e| ReadError::Xml(String::from(name), e))
}

fn attr<'a>(attrs: &'a [(&str, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
}

/// Shared strings: the text of each `<si>` (all `<t>` inside, rich runs concatenated,
/// phonetic runs `<rPh>` skipped).
fn shared_strings(src: &str) -> Result<Vec<String>, ReadError> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut in_t = false;
    let mut in_rph = 0;
    for t in tokens(src, "sharedStrings")? {
        match t {
            Token::Start { name: "si", empty, .. } => {
                if empty {
                    out.push(String::new());
                } else {
                    cur = Some(String::new());
                }
            }
            Token::End("si") => out.push(unescape_xstring(&cur.take().unwrap_or_default())),
            Token::Start { name: "rPh", empty: false, .. } => in_rph += 1,
            Token::End("rPh") => in_rph -= 1,
            Token::Start { name: "t", empty, .. } => in_t = !empty,
            Token::End("t") => in_t = false,
            Token::Text(s) if in_t && in_rph == 0 => {
                if let Some(c) = cur.as_mut() {
                    c.push_str(&s);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn split_ref(r: &str) -> Option<(usize, usize)> {
    let digits = r.find(|c: char| c.is_ascii_digit())?;
    let col = col_index(&r[..digits])?;
    let row: usize = r[digits..].parse().ok()?;
    (row >= 1).then(|| (row - 1, col))
}

fn resolve(base: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return String::from(abs);
    }
    let mut segs: Vec<&str> = base.split('/').collect();
    segs.pop();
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

/// Reads every sheet of a package given as (part name, bytes) pairs.
pub fn read(parts: &[(&str, &[u8])]) -> Result<Vec<Sheet>, ReadError> {
    let wb_name = "xl/workbook.xml";
    let wb = text(parts, wb_name)?.ok_or_else(|| ReadError::MissingPart(String::from(wb_name)))?;
    let rels_name = "xl/_rels/workbook.xml.rels";
    let rels = text(parts, rels_name)?.ok_or_else(|| ReadError::MissingPart(String::from(rels_name)))?;
    let mut targets = BTreeMap::new();
    let mut sst_target = None;
    for t in tokens(rels, rels_name)? {
        if let Token::Start { name: "Relationship", attrs, .. } = t {
            let (Some(id), Some(target)) = (attr(&attrs, "Id"), attr(&attrs, "Target")) else { continue };
            let path = resolve(wb_name, target);
            if attr(&attrs, "Type").is_some_and(|ty| ty.ends_with("/sharedStrings")) {
                sst_target = Some(path.clone());
            }
            targets.insert(String::from(id), path);
        }
    }
    let sst = match sst_target.as_deref().map(|p| text(parts, p)).transpose()?.flatten() {
        Some(src) => shared_strings(src)?,
        None => Vec::new(),
    };
    let mut sheets = Vec::new();
    for t in tokens(wb, wb_name)? {
        if let Token::Start { name: "sheet", attrs, .. } = t {
            let name = String::from(attr(&attrs, "name").unwrap_or(""));
            let id = attr(&attrs, "id").ok_or_else(|| ReadError::Invalid(String::from("sheet without r:id")))?;
            let path = targets.get(id).ok_or_else(|| ReadError::Invalid(String::from("sheet r:id not in rels")))?;
            let src = text(parts, path)?.ok_or_else(|| ReadError::MissingPart(path.clone()))?;
            sheets.push(read_sheet(name, src, path, &sst)?);
        }
    }
    Ok(sheets)
}

fn read_sheet(name: String, src: &str, part: &str, sst: &[String]) -> Result<Sheet, ReadError> {
    let mut sheet = Sheet { name, rows: Vec::new(), styles: BTreeMap::new() };
    let mut row_no = 0usize;
    let mut col_no = 0usize;
    let mut cell: Option<(usize, usize, String, Option<usize>)> = None; // row, col, type, style
    let mut value = String::new();
    let mut inline = String::new();
    let (mut in_v, mut in_t, mut in_is, mut in_rph) = (false, false, false, 0);
    let bad = |what: &str| ReadError::Invalid(alloc::format!("{part}: {what}"));
    for t in tokens(src, part)? {
        match t {
            Token::Start { name: "row", attrs, .. } => {
                row_no = match attr(&attrs, "r") {
                    Some(r) => {
                        r.parse::<usize>().map_err(|_| bad("row number"))?.checked_sub(1).ok_or_else(|| bad("row 0"))?
                    }
                    None => sheet.rows.len(),
                };
                col_no = 0;
            }
            Token::Start { name: "c", attrs, empty } => {
                let (r, c) = match attr(&attrs, "r") {
                    Some(r) => split_ref(r).ok_or_else(|| bad("cell reference"))?,
                    None => (row_no, col_no),
                };
                col_no = c + 1;
                let ty = String::from(attr(&attrs, "t").unwrap_or("n"));
                let style = attr(&attrs, "s").and_then(|s| s.parse().ok());
                value.clear();
                inline.clear();
                if empty {
                    if let Some(s) = style {
                        sheet.styles.insert((r, c), s);
                    }
                } else {
                    cell = Some((r, c, ty, style));
                }
            }
            Token::Start { name: "v", empty: false, .. } => in_v = true,
            Token::End("v") => in_v = false,
            Token::Start { name: "is", empty: false, .. } => in_is = true,
            Token::End("is") => in_is = false,
            Token::Start { name: "rPh", empty: false, .. } => in_rph += 1,
            Token::End("rPh") => in_rph -= 1,
            Token::Start { name: "t", empty, .. } => in_t = !empty,
            Token::End("t") => in_t = false,
            Token::Text(s) => {
                if in_v {
                    value.push_str(&s);
                } else if in_is && in_t && in_rph == 0 {
                    inline.push_str(&s);
                }
            }
            Token::End("c") => {
                let Some((r, c, ty, style)) = cell.take() else { continue };
                let v = match ty.as_str() {
                    "s" => {
                        let i: usize = value.trim().parse().map_err(|_| bad("shared string index"))?;
                        Cell::Text(sst.get(i).cloned().ok_or_else(|| bad("shared string index out of range"))?)
                    }
                    "inlineStr" => Cell::Text(unescape_xstring(&inline)),
                    "str" => Cell::Text(unescape_xstring(&value)),
                    "b" => Cell::Bool(value.trim() == "1"),
                    "e" => Cell::Error(value.clone()),
                    _ if value.is_empty() => Cell::Empty,
                    _ => Cell::Number(String::from(value.trim())),
                };
                if let Some(s) = style {
                    sheet.styles.insert((r, c), s);
                }
                if v != Cell::Empty {
                    if sheet.rows.len() <= r {
                        sheet.rows.resize(r + 1, Vec::new());
                    }
                    let row = &mut sheet.rows[r];
                    if row.len() <= c {
                        row.resize(c + 1, Cell::Empty);
                    }
                    row[c] = v;
                }
            }
            _ => {}
        }
    }
    Ok(sheet)
}
