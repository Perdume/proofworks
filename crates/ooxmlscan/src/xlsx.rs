//! Spreadsheet (.xlsx, .xlsm) checks: every place a value can sit without being
//! seen, and every visible cell, as text items.

use crate::common::is_sml;
use crate::media;
use crate::package::{Package, Rel, is_rel_ns};
use crate::report::{Action, Handle, Place, SheetInfo, Where, col_name, quote_sheet};
use crate::sink::{Sink, attr_handle, clip, examples, fmt_n, text_handle};
use crate::style::{FADED_CONTRAST, Styles, TINY_POINTS, Theme, ValueClass, parse_f64};
use crate::xml::{self, Element, Event, Reader};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// A shared string and where it is.
#[derive(Clone, Debug, Default)]
pub(crate) struct SstEntry {
    pub text: String,
    pub tag_end: usize,
    pub close_start: usize,
    pub end: usize,
}

/// Zero-based inclusive cell range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub r1: u32,
    pub c1: u32,
    pub r2: u32,
    pub c2: u32,
}

impl Range {
    pub fn contains(&self, r: u32, c: u32) -> bool {
        r >= self.r1 && r <= self.r2 && c >= self.c1 && c <= self.c2
    }
}

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;

/// `A1` → (row, col), zero-based. `$` allowed. Missing parts give None.
pub fn parse_cell(s: &str) -> Option<(Option<u32>, Option<u32>)> {
    let b = s.trim().as_bytes();
    let mut i = 0;
    if b.get(i) == Some(&b'$') {
        i += 1;
    }
    let mut col: u64 = 0;
    let cs = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        col = col * 26 + (b[i].to_ascii_uppercase() - b'A' + 1) as u64;
        if col > 20_000 {
            return None;
        }
        i += 1;
    }
    let has_col = i > cs;
    if b.get(i) == Some(&b'$') {
        i += 1;
    }
    let mut row: u64 = 0;
    let rs = i;
    while i < b.len() && b[i].is_ascii_digit() {
        row = row * 10 + (b[i] - b'0') as u64;
        if row > 2_000_000 {
            return None;
        }
        i += 1;
    }
    let has_row = i > rs;
    if i != b.len() || (!has_col && !has_row) || (has_row && row == 0) {
        return None;
    }
    Some((if has_row { Some(row as u32 - 1) } else { None }, if has_col { Some(col as u32 - 1) } else { None }))
}

/// `A1:C3`, `A1`, `A:C`, `1:3` → range.
pub fn parse_range(s: &str) -> Option<Range> {
    let s = s.trim();
    let (a, b) = match s.split_once(':') {
        Some((a, b)) => (a, b),
        None => (s, s),
    };
    let (ra, ca) = parse_cell(a)?;
    let (rb, cb) = parse_cell(b)?;
    let r1 = ra.unwrap_or(0);
    let c1 = ca.unwrap_or(0);
    let r2 = rb.unwrap_or(MAX_ROW);
    let c2 = cb.unwrap_or(MAX_COL);
    Some(Range { r1: r1.min(r2), c1: c1.min(c2), r2: r1.max(r2), c2: c1.max(c2) })
}

/// Space-separated ranges (`sqref`).
pub fn parse_sqref(s: &str) -> Vec<Range> {
    s.split_ascii_whitespace().filter_map(parse_range).collect()
}

/// Split a defined-name formula like `'명단'!$A$1:$C$9,Sheet2!$A:$A` into (sheet, ref) areas.
pub fn parse_areas(formula: &str) -> Vec<(Option<String>, Range)> {
    let mut out = Vec::new();
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = formula.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                if quoted && chars.peek() == Some(&'\'') {
                    cur.push('\'');
                    chars.next();
                } else {
                    quoted = !quoted;
                    cur.push('\u{1}');
                }
            }
            ',' if !quoted => parts.push(core::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    parts.push(cur);
    for p in parts {
        let p = p.trim();
        let (sheet, r) = match p.rfind('!') {
            Some(i) => (Some(p[..i].replace('\u{1}', "")), &p[i + 1..]),
            None => (None, p),
        };
        if let Some(range) = parse_range(r) {
            out.push((sheet, range));
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SheetState {
    Visible,
    Hidden,
    VeryHidden,
}

#[derive(Clone, Debug)]
struct SheetEntry {
    name: String,
    state: SheetState,
    part: Option<String>,
    kind: String,
}

#[derive(Clone, Copy, Debug)]
struct ColInfo {
    min: u32,
    max: u32,
    hidden: bool,
    outline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Val {
    Shared(u32),
    Text,
    Number,
    Bool,
    Error,
}

#[derive(Clone, Debug)]
struct Cell {
    row: u32,
    col: u32,
    style: u32,
    val: Val,
    text: String,
    formula: bool,
    start: u32,
    end: u32,
}

/// Rows hidden and why.
#[derive(Clone, Copy, Debug)]
struct RowInfo {
    hidden: bool,
    outline: bool,
}

#[derive(Default)]
struct SheetData {
    cols: Vec<ColInfo>,
    rows: BTreeMap<u32, RowInfo>,
    zero_height: bool,
    cells: Vec<Cell>,
    merges: Vec<Range>,
    autofilter: Option<Range>,
    cf: Vec<Range>,
    prefix: String,
    /// (label, text, span)
    header_footer: Vec<(String, String, (usize, usize))>,
    /// (ref, r:id)
    hyperlinks: Vec<(String, String)>,
    /// (label, text, handle span, attr)
    validations: Vec<(String, String, (usize, usize), bool)>,
}

fn sheet_kind_ko(kind: &str) -> &'static str {
    match kind {
        "chartsheet" => "차트 시트",
        "dialogsheet" => "대화 상자 시트",
        "macrosheet" | "xlMacrosheet" | "xlIntlMacrosheet" => "매크로 시트",
        _ => "시트",
    }
}

fn truthy(v: Option<alloc::borrow::Cow<'_, str>>) -> bool {
    v.is_some_and(|v| v == "1" || v == "true")
}

fn read_sst(pkg: &Package, sink: &mut Sink, part: &str) -> Vec<SstEntry> {
    let Some(text) = sink.load(pkg, part) else { return Vec::new() };
    let mut out = Vec::new();
    let mut r = Reader::with_limits(&text, sink.limits.xml);
    let mut cur: Option<SstEntry> = None;
    let mut in_rph = 0usize;
    let mut in_t = false;
    loop {
        match r.next() {
            Ok(Some(Event::Start(t))) => {
                if !is_sml(&t.ns) {
                    continue;
                }
                match t.local {
                    "si" => cur = Some(SstEntry { tag_end: t.end, ..Default::default() }),
                    "rPh" => in_rph += 1,
                    "t" => in_t = true,
                    _ => {}
                }
            }
            Ok(Some(Event::End(e))) => {
                if !is_sml(&e.ns) {
                    continue;
                }
                match e.local {
                    "si" => {
                        if let Some(mut s) = cur.take() {
                            s.close_start = e.start;
                            s.end = e.end;
                            out.push(s);
                        }
                    }
                    "rPh" => in_rph = in_rph.saturating_sub(1),
                    "t" => in_t = false,
                    _ => {}
                }
            }
            Ok(Some(Event::Text(t))) => {
                if in_t && in_rph == 0 {
                    if let Some(s) = cur.as_mut() {
                        s.text.push_str(&t.decode());
                    }
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => {
                sink.unreadable(part, e);
                break;
            }
        }
    }
    for s in &mut out {
        s.text = unescape_x(&s.text);
    }
    out
}

/// Decode OOXML `_xHHHH_` escapes.
pub fn unescape_x(s: &str) -> String {
    if !s.contains("_x") {
        return s.into();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut last = 0;
    while i + 7 <= b.len() {
        if b[i] == b'_' && b[i + 1] == b'x' && b[i + 6] == b'_' && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit) {
            let v = u32::from_str_radix(&s[i + 2..i + 6], 16).unwrap_or(0xFFFD);
            out.push_str(&s[last..i]);
            out.push(char::from_u32(v).unwrap_or('\u{FFFD}'));
            i += 7;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[last..]);
    out
}

fn read_sheet(text: &str, sink: &mut Sink, part: &str, sst_len: usize) -> SheetData {
    let mut d = SheetData::default();
    let mut r = Reader::with_limits(text, sink.limits.xml);
    let mut row: u32 = 0;
    let mut next_row: u32 = 0;
    let mut next_col: u32 = 0;
    let mut cell: Option<Cell> = None;
    let mut in_v = false;
    let mut in_is = false;
    let mut in_t = false;
    let mut in_rph = 0usize;
    let mut v_text = String::new();
    let mut in_hf: Option<String> = None;
    let mut hf_text: Option<(String, (usize, usize))> = None;
    let mut in_dv = false;
    let mut in_formula: Option<String> = None;
    let mut in_table_filter = 0usize; // autoFilter nested inside something else (not top level)
    loop {
        let ev = match r.next() {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(e) => {
                sink.unreadable(part, e);
                break;
            }
        };
        match ev {
            Event::Start(t) => {
                if !is_sml(&t.ns) {
                    continue;
                }
                let depth = r.depth();
                match t.local {
                    "worksheet" | "chartsheet" | "dialogsheet" => d.prefix = t.prefix.into(),
                    "sheetPr" => {}
                    "sheetFormatPr" => d.zero_height = truthy(t.attr("zeroHeight")),
                    "col" => {
                        let min = t.attr("min").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).max(1) - 1;
                        let max = t.attr("max").and_then(|v| v.parse::<u32>().ok()).unwrap_or(min + 1).max(1) - 1;
                        let width0 = t.attr("width").and_then(|v| parse_f64(&v)).is_some_and(|w| w <= 0.0);
                        let hidden = truthy(t.attr("hidden")) || width0;
                        let outline = t.attr("outlineLevel").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0;
                        if hidden {
                            d.cols.push(ColInfo { min: min.min(MAX_COL), max: max.min(MAX_COL), hidden, outline });
                        }
                    }
                    "row" => {
                        row = t.attr("r").and_then(|v| v.parse::<u32>().ok()).map(|v| v.max(1) - 1).unwrap_or(next_row);
                        next_row = row + 1;
                        next_col = 0;
                        let hidden_attr = truthy(t.attr("hidden"));
                        let zero = truthy(t.attr("customHeight"))
                            && t.attr("ht").and_then(|v| parse_f64(&v)).is_some_and(|h| h <= 0.0);
                        let custom_visible = t.attr("ht").and_then(|v| parse_f64(&v)).is_some_and(|h| h > 0.0)
                            && truthy(t.attr("customHeight"));
                        let hidden = hidden_attr
                            || zero
                            || (d.zero_height && !custom_visible && t.attr("hidden").is_none_or(|v| v != "0"));
                        let outline = t.attr("outlineLevel").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0;
                        if hidden {
                            d.rows.insert(row, RowInfo { hidden, outline });
                        }
                    }
                    "c" if depth >= 3 => {
                        let (r0, c0) = match t.attr("r").and_then(|v| parse_cell(&v)) {
                            Some((Some(rr), Some(cc))) => (rr, cc),
                            _ => (row, next_col),
                        };
                        next_col = c0 + 1;
                        let style = t.attr("s").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                        let val = match t.attr("t").as_deref() {
                            Some("s") => Val::Shared(u32::MAX),
                            Some("inlineStr") | Some("str") => Val::Text,
                            Some("b") => Val::Bool,
                            Some("e") => Val::Error,
                            Some("d") => Val::Text,
                            _ => Val::Number,
                        };
                        cell = Some(Cell {
                            row: r0,
                            col: c0,
                            style,
                            val,
                            text: String::new(),
                            formula: false,
                            start: t.start as u32,
                            end: t.end as u32,
                        });
                        v_text.clear();
                    }
                    "v" if cell.is_some() => {
                        in_v = true;
                        v_text.clear();
                    }
                    "f" if cell.is_some() => {
                        if let Some(c) = cell.as_mut() {
                            c.formula = true;
                        }
                    }
                    "is" if cell.is_some() => in_is = true,
                    "rPh" if in_is => in_rph += 1,
                    "t" if in_is => in_t = true,
                    "mergeCell" => {
                        if let Some(rg) = t.attr("ref").and_then(|v| parse_range(&v)) {
                            d.merges.push(rg);
                        }
                    }
                    "autoFilter" => {
                        if depth == 2 {
                            d.autofilter = t.attr("ref").and_then(|v| parse_range(&v));
                        } else {
                            in_table_filter += 1;
                        }
                    }
                    "conditionalFormatting" => {
                        d.cf.extend(t.attr("sqref").map(|v| parse_sqref(&v)).unwrap_or_default())
                    }
                    "oddHeader" | "oddFooter" | "evenHeader" | "evenFooter" | "firstHeader" | "firstFooter" => {
                        in_hf = Some(t.local.into());
                        hf_text = None;
                    }
                    "hyperlink" => {
                        if let Some(id) = t.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)) {
                            d.hyperlinks.push((
                                t.attr("ref").map(|v| v.into_owned()).unwrap_or_default(),
                                id.value().into_owned(),
                            ));
                        }
                    }
                    "dataValidation" => {
                        in_dv = true;
                        let sq = t.attr("sqref").map(|v| v.into_owned()).unwrap_or_default();
                        for k in ["promptTitle", "prompt", "errorTitle", "error"] {
                            if let Some(a) = t.find_attr(k) {
                                let v = a.value();
                                if !v.trim().is_empty() {
                                    d.validations.push((
                                        format!("{sq} {k}"),
                                        v.into_owned(),
                                        (a.value_start, a.value_end),
                                        true,
                                    ));
                                }
                            }
                        }
                    }
                    "formula1" | "formula2" if in_dv => in_formula = Some(t.local.into()),
                    _ => {}
                }
            }
            Event::End(e) => {
                if !is_sml(&e.ns) {
                    continue;
                }
                match e.local {
                    "c" => {
                        if let Some(mut c) = cell.take() {
                            c.end = e.end as u32;
                            let t = core::mem::take(&mut v_text);
                            let keep = match c.val {
                                Val::Shared(_) => match t.trim().parse::<u32>() {
                                    Ok(i) if (i as usize) < sst_len => {
                                        c.val = Val::Shared(i);
                                        true
                                    }
                                    _ => false,
                                },
                                _ => {
                                    let t = unescape_x(&t);
                                    let nonempty = !t.is_empty();
                                    c.text = t;
                                    nonempty
                                }
                            };
                            if keep {
                                d.cells.push(c);
                            }
                        }
                        in_v = false;
                        in_is = false;
                    }
                    "v" => in_v = false,
                    "is" => in_is = false,
                    "rPh" => in_rph = in_rph.saturating_sub(1),
                    "t" => in_t = false,
                    "autoFilter" => {
                        in_table_filter = in_table_filter.saturating_sub(1);
                    }
                    "oddHeader" | "oddFooter" | "evenHeader" | "evenFooter" | "firstHeader" | "firstFooter" => {
                        if let (Some(label), Some((text, span))) = (in_hf.take(), hf_text.take()) {
                            d.header_footer.push((label, text, span));
                        }
                    }
                    "dataValidation" => in_dv = false,
                    "formula1" | "formula2" => in_formula = None,
                    _ => {}
                }
            }
            Event::Text(t) => {
                if in_v || (in_is && in_t && in_rph == 0) {
                    v_text.push_str(&t.decode());
                } else if in_hf.is_some() {
                    let s = t.decode().into_owned();
                    hf_text = Some(match hf_text.take() {
                        None => (s, (t.start, t.end)),
                        Some((mut a, (st, _))) => {
                            a.push_str(&s);
                            (a, (st, t.end))
                        }
                    });
                } else if let Some(label) = &in_formula {
                    let s = t.decode();
                    if !s.trim().is_empty() {
                        d.validations.push((label.clone(), s.into_owned(), (t.start, t.end), false));
                    }
                }
            }
            _ => {}
        }
    }
    let _ = in_table_filter;
    d.cols.sort_by_key(|c| c.min);
    d
}

/// Why one cell is not seen, most important reason first.
#[allow(clippy::too_many_arguments)]
fn classify(
    c: &Cell,
    d: &SheetData,
    state: SheetState,
    styles: &Styles,
    filters: &[Range],
    no_color_check: &[Range],
    print_area: &[Range],
    merged_away: &BTreeSet<(u32, u32)>,
) -> Place {
    match state {
        SheetState::Hidden => return Place::HiddenSheet,
        SheetState::VeryHidden => return Place::VeryHiddenSheet,
        SheetState::Visible => {}
    }
    if let Some(ri) = d.rows.get(&c.row) {
        if ri.hidden {
            if filters.iter().any(|f| f.contains(c.row, c.col) || (f.r1 < c.row && c.row <= f.r2)) {
                return Place::FilteredRows;
            }
            return if ri.outline { Place::CollapsedGroup } else { Place::HiddenRows };
        }
    }
    if let Some(ci) = col_info(&d.cols, c.col) {
        return if ci.outline { Place::CollapsedGroup } else { Place::HiddenColumns };
    }
    if merged_away.contains(&(c.row, c.col)) {
        return Place::MergedAway;
    }
    let class = match c.val {
        Val::Shared(_) | Val::Text => Some(ValueClass::Text),
        Val::Number | Val::Bool => {
            parse_f64(&c.text).or(if c.val == Val::Bool { Some(1.0) } else { None }).map(ValueClass::Number)
        }
        Val::Error => None,
    };
    if let Some(v) = class {
        let zero = matches!(v, ValueClass::Number(x) if x == 0.0);
        if !zero && styles.hides_value(c.style, v) {
            return Place::InvisibleFormat;
        }
    }
    if !no_color_check.iter().any(|r| r.contains(c.row, c.col)) {
        if let Some(ratio) = styles.contrast(c.style) {
            if ratio < FADED_CONTRAST {
                return Place::FadedText;
            }
        }
    }
    if styles.font_size(c.style).is_some_and(|s| s <= TINY_POINTS) {
        return Place::TinyText;
    }
    if !print_area.is_empty() && !print_area.iter().any(|r| r.contains(c.row, c.col)) {
        return Place::OutsidePrintArea;
    }
    Place::VisibleCells
}

fn col_info(cols: &[ColInfo], col: u32) -> Option<ColInfo> {
    // cols sorted by min; ranges do not overlap in valid files, but tolerate it.
    let idx = cols.partition_point(|c| c.min <= col);
    cols[..idx].iter().rev().take(4).find(|c| c.max >= col && c.hidden).copied()
}

/// Cells under a merge other than its top-left cell, among those with values.
fn merged_cells(cells: &[Cell], merges: &[Range]) -> BTreeSet<(u32, u32)> {
    let mut out = BTreeSet::new();
    if merges.is_empty() {
        return out;
    }
    let mut order: Vec<(u32, u32)> = cells.iter().map(|c| (c.row, c.col)).collect();
    order.sort_unstable();
    let mut budget: u64 = 20_000_000;
    for m in merges {
        let mut i = order.partition_point(|&(r, c)| (r, c) < (m.r1, m.c1));
        while i < order.len() && budget > 0 {
            budget -= 1;
            let (r, c) = order[i];
            if r > m.r2 {
                break;
            }
            if c >= m.c1 && c <= m.c2 && (r, c) != (m.r1, m.c1) {
                out.insert((r, c));
            }
            i += 1;
        }
    }
    out
}

#[derive(Default)]
struct Agg {
    cells: u64,
    rows: BTreeSet<u32>,
    cols: BTreeSet<u32>,
    examples: Vec<String>,
    finding: Option<u32>,
    formats: BTreeSet<String>,
}

pub(crate) fn scan(pkg: &Package, sink: &mut Sink, wb_part: &str) {
    let Some((_wb_text, wb)) = sink.dom(pkg, wb_part) else { return };
    let wb_rels = pkg.rels(wb_part);
    let rel = |kind: &str| wb_rels.iter().find(|r| !r.external && r.kind() == kind).cloned();
    let theme = rel("theme").and_then(|r| sink.dom(pkg, &r.target)).map(|(_, e)| Theme::parse(&e)).unwrap_or_default();
    let styles = rel("styles")
        .and_then(|r| sink.dom(pkg, &r.target))
        .map(|(_, e)| Styles::parse(&e, &theme))
        .unwrap_or_default();
    let sst_part = rel("sharedStrings").map(|r| r.target);
    let sst = sst_part.as_deref().map(|p| read_sst(pkg, sink, p)).unwrap_or_default();
    let mut sst_used = vec![false; sst.len()];

    // Sheets.
    let mut sheets: Vec<SheetEntry> = Vec::new();
    if let Some(list) = wb.child("sheets") {
        for s in list.children_named("sheet") {
            let state = match s.attr("state") {
                Some("hidden") => SheetState::Hidden,
                Some("veryHidden") => SheetState::VeryHidden,
                _ => SheetState::Visible,
            };
            let id = s.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| a.value.clone());
            let rel = id.and_then(|id| wb_rels.iter().find(|r| r.id == id).cloned());
            sheets.push(SheetEntry {
                name: s.attr("name").unwrap_or("").into(),
                state,
                part: rel.as_ref().filter(|r| !r.external).map(|r| r.target.clone()),
                kind: rel.map(|r| String::from(r.kind())).unwrap_or_default(),
            });
        }
    }

    // Defined names: print areas, hidden names, names holding constants.
    let mut print_areas: BTreeMap<usize, Vec<Range>> = BTreeMap::new();
    let wb_pi = sink.part(wb_part);
    if let Some(names) = wb.child("definedNames") {
        let mut hidden_items: Vec<&Element> = Vec::new();
        let mut const_items: Vec<&Element> = Vec::new();
        for n in names.children_named("definedName") {
            let name = n.attr("name").unwrap_or("");
            let formula = n.text();
            if name.eq_ignore_ascii_case("_xlnm.Print_Area") {
                if let Some(i) = n.attr("localSheetId").and_then(|v| v.parse::<usize>().ok()) {
                    print_areas.entry(i).or_default().extend(parse_areas(&formula).into_iter().map(|(_, r)| r));
                }
                continue;
            }
            let builtin = ["_xlnm.", "_xlfn.", "_xlpm.", "_xleta.", "_xludf."]
                .iter()
                .any(|p| name.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p)));
            if builtin {
                continue;
            }
            if n.attr("hidden").is_some_and(|v| v == "1" || v == "true") {
                hidden_items.push(n);
            } else if formula.contains('"') || formula.contains('{') {
                const_items.push(n);
            }
        }
        for (place, items, what) in [
            (Place::HiddenName, hidden_items, "숨긴 이름 정의"),
            (Place::DefinedName, const_items, "값을 담은 이름 정의"),
        ] {
            if items.is_empty() {
                continue;
            }
            let shown: Vec<String> =
                items.iter().map(|n| format!("{} = {}", n.attr("name").unwrap_or(""), clip(&n.text(), 40))).collect();
            let action = if place == Place::HiddenName { Action::RemoveHiddenNames } else { Action::MaskOnly };
            let f = sink.finding(
                place,
                wb_part,
                None,
                items.len() as u64,
                format!("{what} {}개: {}", items.len(), clip(&shown.join(", "), 100)),
                examples(&shown, 5),
                action,
            );
            for n in items {
                let name = n.attr("name").unwrap_or("");
                sink.text(
                    place,
                    Some(f),
                    wb_pi,
                    Where::Label(format!("이름 {name}")),
                    name,
                    &n.text(),
                    text_handle(wb_pi, n),
                );
            }
        }
    }
    // Who shares the workbook.
    if let Some(fs) = wb.child("fileSharing") {
        if let Some(u) = fs.attr("userName").filter(|u| !u.trim().is_empty()) {
            let f = sink.finding(
                Place::People,
                wb_part,
                None,
                1,
                format!("공유 설정에 사용자 이름 '{}'", clip(u, 40)),
                vec![u.into()],
                Action::ClearProperties,
            );
            sink.text(
                Place::People,
                Some(f),
                wb_pi,
                Where::Label("공유 사용자".into()),
                "공유 사용자",
                u,
                attr_handle(wb_pi, fs, "userName"),
            );
        }
    }

    for (i, s) in sheets.iter().enumerate() {
        let state_s = match s.state {
            SheetState::Visible => "visible",
            SheetState::Hidden => "hidden",
            SheetState::VeryHidden => "veryHidden",
        };
        sink.r.sheets.push(SheetInfo {
            name: s.name.clone(),
            part: s.part.clone().unwrap_or_default(),
            state: state_s.into(),
            worksheet: s.kind == "worksheet",
            cells: 0,
        });
        let Some(part) = s.part.clone() else { continue };
        if !pkg.contains(&part) {
            continue;
        }
        match s.kind.as_str() {
            "worksheet" => {
                let pa = print_areas.get(&i).cloned().unwrap_or_default();
                worksheet(pkg, sink, i as u32, s, &part, &styles, &sst, &mut sst_used, &pa);
            }
            "chartsheet" => {
                if s.state != SheetState::Visible {
                    hidden_sheet_finding(sink, s, &part, 0);
                }
                drawings(pkg, sink, &part, s, i as u32);
            }
            "dialogsheet" | "macrosheet" | "xlMacrosheet" | "xlIntlMacrosheet" => {
                sink.finding(
                    Place::Macros,
                    &part,
                    Some(&s.name),
                    1,
                    format!(
                        "{} '{}'{}",
                        sheet_kind_ko(&s.kind),
                        s.name,
                        if s.state != SheetState::Visible { " (숨김)" } else { "" }
                    ),
                    Vec::new(),
                    Action::ReportOnly,
                );
            }
            _ => {}
        }
    }

    // Shared strings nobody uses.
    if let Some(sp) = sst_part.as_deref() {
        let unused: Vec<usize> = (0..sst.len()).filter(|&i| !sst_used[i] && !sst[i].text.trim().is_empty()).collect();
        if !unused.is_empty() {
            let pi = sink.part(sp);
            let shown: Vec<String> = unused.iter().map(|&i| clip(&sst[i].text, 30)).collect();
            let f = sink.finding(
                Place::UnusedStrings,
                sp,
                None,
                unused.len() as u64,
                format!(
                    "어느 칸에서도 쓰지 않는 글자 {}개가 파일 안에 남아 있습니다: {}",
                    fmt_n(unused.len() as u64),
                    clip(&shown.join(", "), 80)
                ),
                examples(&shown, 5),
                Action::RemoveUnusedStrings,
            );
            let tag = String::from("t");
            for i in unused {
                let e = &sst[i];
                sink.text(
                    Place::UnusedStrings,
                    Some(f),
                    pi,
                    Where::Label(format!("글자 목록 {}번", i)),
                    "",
                    &e.text,
                    Handle::Inner { part: pi, start: e.tag_end as u32, end: e.close_start as u32, tag: tag.clone() },
                );
            }
        }
    }

    pivot_caches(pkg, sink, wb_part, &wb, &wb_rels, &sheets);
    external_links(pkg, sink, &wb_rels);
    connections(pkg, sink, &wb_rels);
    persons(pkg, sink, &wb_rels);
    revisions(pkg, sink, &wb_rels);
    rich_data(pkg, sink);
    web_extensions(pkg, sink);
}

fn hidden_sheet_finding(sink: &mut Sink, s: &SheetEntry, part: &str, cells: u64) -> u32 {
    let (place, extra) = match s.state {
        SheetState::VeryHidden => {
            (Place::VeryHiddenSheet, " 엑셀 메뉴로는 숨기기 취소도 안 되는 '아주 숨김' 상태입니다.")
        }
        _ => (Place::HiddenSheet, ""),
    };
    let what =
        if cells == 0 { String::from("값이 든 칸 없음") } else { format!("값이 든 칸 {}개", fmt_n(cells)) };
    sink.finding(
        place,
        part,
        Some(&s.name),
        cells,
        format!("숨긴 {} '{}': {}.{}", sheet_kind_ko(&s.kind), s.name, what, extra),
        Vec::new(),
        Action::RemoveHiddenSheets,
    )
}

#[allow(clippy::too_many_arguments)]
fn worksheet(
    pkg: &Package,
    sink: &mut Sink,
    index: u32,
    s: &SheetEntry,
    part: &str,
    styles: &Styles,
    sst: &[SstEntry],
    sst_used: &mut [bool],
    print_area: &[Range],
) {
    let Some(text) = sink.load(pkg, part) else { return };
    let d = read_sheet(&text, sink, part, sst.len());
    drop(text);
    let pi = sink.part(part);
    let sheet_rels = pkg.rels(part);

    // Tables: their filters hide rows; their styles colour cells.
    let mut filters: Vec<Range> = d.autofilter.into_iter().collect();
    let mut no_color: Vec<Range> = d.cf.clone();
    for r in sheet_rels.iter().filter(|r| !r.external && r.kind() == "table") {
        if let Some((_, t)) = sink.dom(pkg, &r.target) {
            if let Some(rg) = t.attr("ref").and_then(parse_range) {
                no_color.push(rg);
                if t.child("autoFilter").is_some() {
                    filters.push(rg);
                }
            }
        }
    }
    if no_color.len() > 4096 {
        no_color.truncate(4096);
    }
    let merged_away = merged_cells(&d.cells, &d.merges);

    // Header row: the first row that has a value.
    let header_row = d.cells.iter().map(|c| c.row).min();
    let mut headers: BTreeMap<u32, String> = BTreeMap::new();
    for c in d.cells.iter().filter(|c| Some(c.row) == header_row) {
        let t = match c.val {
            Val::Shared(i) => sst.get(i as usize).map(|e| e.text.clone()).unwrap_or_default(),
            _ => c.text.clone(),
        };
        headers.insert(c.col, clip(&t, 40));
    }

    let mut agg: BTreeMap<Place, Agg> = BTreeMap::new();
    let mut classified: Vec<Place> = Vec::with_capacity(d.cells.len());
    for c in &d.cells {
        let place = classify(c, &d, s.state, styles, &filters, &no_color, print_area, &merged_away);
        classified.push(place);
        let a = agg.entry(place).or_default();
        a.cells += 1;
        a.rows.insert(c.row);
        a.cols.insert(c.col);
        if a.examples.len() < 6 {
            a.examples.push(crate::report::cell_ref(c.row, c.col));
        }
        if place == Place::InvisibleFormat {
            if let Some(code) = styles.format_code(c.style) {
                if a.formats.len() < 3 {
                    a.formats.insert(code.into());
                }
            }
        }
    }
    if let Some(info) = sink.r.sheets.get_mut(index as usize) {
        info.cells = d.cells.len() as u64;
    }

    // Findings per place.
    let q = quote_sheet(&s.name);
    if s.state != SheetState::Visible {
        let n = agg.values().map(|a| a.cells).sum();
        let f = hidden_sheet_finding(sink, s, part, n);
        for a in agg.values_mut() {
            a.finding = Some(f);
        }
    } else {
        for (place, a) in agg.iter_mut() {
            if *place == Place::VisibleCells {
                continue;
            }
            let n = fmt_n(a.cells);
            let summary = match place {
                Place::HiddenRows => {
                    format!("'{}' 시트 숨긴 행 {}개에 값이 든 칸 {}개", s.name, fmt_n(a.rows.len() as u64), n)
                }
                Place::HiddenColumns => {
                    let cols: Vec<String> = a.cols.iter().take(8).map(|&c| col_name(c)).collect();
                    format!("'{}' 시트 숨긴 열 {}개({})에 값이 든 칸 {}개", s.name, a.cols.len(), cols.join(","), n)
                }
                Place::FilteredRows => {
                    format!("'{}' 시트 필터로 가린 행 {}개에 값이 든 칸 {}개", s.name, fmt_n(a.rows.len() as u64), n)
                }
                Place::CollapsedGroup => format!("'{}' 시트 그룹으로 접어 둔 행·열에 값이 든 칸 {}개", s.name, n),
                Place::InvisibleFormat => {
                    let f: Vec<String> = a.formats.iter().map(|x| format!("'{x}'")).collect();
                    format!("'{}' 시트 표시 형식({})으로 화면에 안 보이게 한 칸 {}개", s.name, f.join(", "), n)
                }
                Place::FadedText => format!("'{}' 시트 글자색이 배경색과 같아 안 보이는 칸 {}개", s.name, n),
                Place::TinyText => {
                    format!("'{}' 시트 글씨가 {}pt 이하로 작아 안 보이는 칸 {}개", s.name, TINY_POINTS as u32, n)
                }
                Place::MergedAway => format!("'{}' 시트 셀 병합 아래 가려진 값 {}개", s.name, n),
                Place::OutsidePrintArea => {
                    format!("'{}' 시트 인쇄 영역 밖에 값이 든 칸 {}개 (화면에는 보임)", s.name, n)
                }
                _ => format!("'{}' 시트 {} {}개", s.name, place.label_ko(), n),
            };
            let action = match place {
                Place::OutsidePrintArea => Action::MaskOnly,
                _ => Action::ClearHiddenCells,
            };
            let ex: Vec<String> = a.examples.iter().map(|e| format!("{q}!{e}")).collect();
            a.finding = Some(sink.finding(*place, part, Some(&s.name), a.cells, summary, ex, action));
        }
    }

    // Text items, one per cell.
    for (c, place) in d.cells.iter().zip(classified) {
        let (text, shared) = match c.val {
            Val::Shared(i) => {
                if let Some(u) = sst_used.get_mut(i as usize) {
                    *u = true;
                }
                (sst.get(i as usize).map(|e| e.text.as_str()).unwrap_or(""), Some(i))
            }
            _ => (c.text.as_str(), None),
        };
        let context =
            if Some(c.row) != header_row { headers.get(&c.col).map(String::as_str).unwrap_or("") } else { "" };
        let finding = agg.get(&place).and_then(|a| a.finding);
        let handle = Handle::Cell {
            part: pi,
            cell_start: c.start,
            cell_end: c.end,
            shared,
            formula: c.formula,
            prefix: d.prefix.clone(),
        };
        let text = String::from(text);
        sink.text(place, finding, pi, Where::Cell { sheet: index, row: c.row, col: c.col }, context, &text, handle);
    }

    // Header and footer (the default "Page &P" / "&A" kind carries nothing).
    let hf: Vec<&(String, String, (usize, usize))> =
        d.header_footer.iter().filter(|(_, t, _)| !is_default_hf(t)).collect();
    if !hf.is_empty() {
        let shown: Vec<String> = hf.iter().map(|(_, t, _)| clip(&strip_hf_codes(t), 30)).collect();
        {
            let f = sink.finding(
                Place::HeaderFooter,
                part,
                Some(&s.name),
                shown.len() as u64,
                format!("'{}' 시트 인쇄 머리글·바닥글: {}", s.name, clip(&shown.join(" / "), 80)),
                shown.clone(),
                Action::MaskOnly,
            );
            for (label, t, (st, en)) in hf {
                sink.text(
                    Place::HeaderFooter,
                    Some(f),
                    pi,
                    Where::Label(format!("{q} {label}")),
                    label,
                    t,
                    Handle::Span { part: pi, start: *st as u32, end: *en as u32, attr: false },
                );
            }
        }
    }

    // Data validation messages and lists.
    if !d.validations.is_empty() {
        let shown: Vec<String> = d.validations.iter().map(|(_, t, _, _)| clip(t, 30)).collect();
        let f = sink.finding(
            Place::DataValidation,
            part,
            Some(&s.name),
            d.validations.len() as u64,
            format!("'{}' 시트 입력 안내·목록 값 {}개: {}", s.name, d.validations.len(), clip(&shown.join(", "), 80)),
            examples(&shown, 5),
            Action::MaskOnly,
        );
        for (label, t, (st, en), attr) in &d.validations {
            sink.text(
                Place::DataValidation,
                Some(f),
                pi,
                Where::Label(format!("{q} {label}")),
                label,
                t,
                Handle::Span { part: pi, start: *st as u32, end: *en as u32, attr: *attr },
            );
        }
    }

    // External hyperlinks.
    hyperlinks(pkg, sink, part, s, &d.hyperlinks, &sheet_rels);
    // Comments.
    comments(pkg, sink, s, &sheet_rels);
    // Drawings: shapes, alt text, charts.
    drawings(pkg, sink, part, s, index);
    // Printer.
    for r in sheet_rels.iter().filter(|r| !r.external && r.kind() == "printerSettings") {
        if let Some(name) = pkg.get(&r.target).and_then(media::devmode_printer) {
            let ppi = sink.part(&r.target);
            let f = sink.finding(
                Place::PrinterSettings,
                &r.target,
                Some(&s.name),
                1,
                format!("'{}' 시트 프린터 설정: '{}'", s.name, name),
                vec![name.clone()],
                Action::RemovePrinterSettings,
            );
            sink.text(
                Place::PrinterSettings,
                Some(f),
                ppi,
                Where::Label("프린터".into()),
                "프린터",
                &name,
                Handle::None,
            );
        }
    }
}

/// Header/footer text that is only page numbers, sheet names and the words around them.
fn is_default_hf(t: &str) -> bool {
    let mut s = strip_hf_codes(t).to_lowercase();
    for w in ["page", "페이지", "쪽", "of", "sheet", "시트", "/", "-", "(", ")", "of"] {
        s = s.replace(w, "");
    }
    !s.chars().any(char::is_alphanumeric)
}

/// Alt text a program filled in by itself (`Picture`, `그림 3`, the shape's own name).
fn is_default_alt(alt: &str, name: &str) -> bool {
    let a = alt.trim();
    if a.eq_ignore_ascii_case(name.trim()) {
        return true;
    }
    let word = a.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').to_lowercase();
    [
        "picture",
        "image",
        "그림",
        "사진",
        "chart",
        "차트",
        "graphic",
        "도형",
        "textbox",
        "text box",
        "텍스트 상자",
        "object",
        "개체",
    ]
    .contains(&word.as_str())
}

/// Header/footer text without its `&` codes.
pub fn strip_hf_codes(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('&') => out.push('&'),
            Some('"') => {
                for x in it.by_ref() {
                    if x == '"' {
                        break;
                    }
                }
            }
            Some('K') => {
                for _ in 0..6 {
                    it.next();
                }
            }
            Some(d) if d.is_ascii_digit() => {
                while it.peek().is_some_and(char::is_ascii_digit) {
                    it.next();
                }
            }
            Some('L' | 'C' | 'R') => out.push(' '),
            Some(_) | None => {}
        }
    }
    String::from(out.trim())
}

fn rel_target_handle(pkg: &Package, sink: &mut Sink, source: &str, id: &str) -> Handle {
    let rp = crate::package::rels_name(source);
    let Some((_, root)) = sink.dom(pkg, &rp) else { return Handle::None };
    let pi = sink.part(&rp);
    root.elements().find(|e| e.attr("Id") == Some(id)).map(|e| attr_handle(pi, e, "Target")).unwrap_or(Handle::None)
}

fn hyperlinks(pkg: &Package, sink: &mut Sink, part: &str, s: &SheetEntry, links: &[(String, String)], rels: &[Rel]) {
    let mut found: Vec<(String, String, String)> = Vec::new();
    for (r, id) in links {
        if let Some(rel) = rels.iter().find(|x| &x.id == id && x.external) {
            found.push((r.clone(), id.clone(), rel.raw_target.clone()));
        }
    }
    if found.is_empty() {
        return;
    }
    let local = found.iter().filter(|(_, _, t)| is_local_path(t)).count();
    let mail = found.iter().filter(|(_, _, t)| t.to_ascii_lowercase().starts_with("mailto:")).count();
    let mut extra = Vec::new();
    if local > 0 {
        extra.push(format!("내 컴퓨터·사내 경로 {local}개"));
    }
    if mail > 0 {
        extra.push(format!("메일 주소 {mail}개"));
    }
    let shown: Vec<String> = found.iter().map(|(_, _, t)| clip(t, 60)).collect();
    let f = sink.finding(
        Place::Hyperlinks,
        part,
        Some(&s.name),
        found.len() as u64,
        format!(
            "'{}' 시트 링크 {}개{}",
            s.name,
            found.len(),
            if extra.is_empty() { String::new() } else { format!(" ({})", extra.join(", ")) }
        ),
        examples(&shown, 5),
        Action::MaskOnly,
    );
    let rp = crate::package::rels_name(part);
    let rpi = sink.part(&rp);
    for (r, id, t) in found {
        let h = rel_target_handle(pkg, sink, part, &id);
        sink.text(
            Place::Hyperlinks,
            Some(f),
            rpi,
            Where::Label(format!("{} {r} 링크", quote_sheet(&s.name))),
            "링크",
            &t,
            h,
        );
    }
}

/// `file:///C:/Users/...`, `C:\...`, `\\server\...`
pub fn is_local_path(t: &str) -> bool {
    let l = t.to_ascii_lowercase();
    let b = t.as_bytes();
    l.starts_with("file:")
        || t.starts_with("\\\\")
        || (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
}

fn comments(pkg: &Package, sink: &mut Sink, s: &SheetEntry, rels: &[Rel]) {
    let q = quote_sheet(&s.name);
    for r in rels.iter().filter(|r| !r.external && r.kind() == "comments") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let authors: Vec<&Element> =
            root.child("authors").map(|a| a.children_named("author").collect()).unwrap_or_default();
        let list: Vec<&Element> =
            root.child("commentList").map(|l| l.children_named("comment").collect()).unwrap_or_default();
        if list.is_empty() {
            continue;
        }
        let names: BTreeSet<String> = list
            .iter()
            .filter_map(|c| {
                c.attr("authorId").and_then(|v| v.parse::<usize>().ok()).and_then(|i| authors.get(i)).map(|a| a.text())
            })
            .filter(|n| !n.trim().is_empty())
            .collect();
        let refs: Vec<String> = list.iter().map(|c| format!("{q}!{}", c.attr("ref").unwrap_or("?"))).collect();
        let names_v: Vec<String> = names.iter().cloned().collect();
        let f = sink.finding(
            Place::Comments,
            &r.target,
            Some(&s.name),
            list.len() as u64,
            format!(
                "'{}' 시트 메모 {}개{}",
                s.name,
                list.len(),
                if names_v.is_empty() {
                    String::new()
                } else {
                    format!(" (작성자: {})", clip(&names_v.join(", "), 60))
                }
            ),
            examples(&refs, 5),
            Action::RemoveComments,
        );
        for c in &list {
            let reference = c.attr("ref").unwrap_or("?");
            let author = c
                .attr("authorId")
                .and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| authors.get(i))
                .map(|a| a.text())
                .unwrap_or_default();
            if let Some(t) = c.child("text") {
                let tag = t.qualified("t");
                sink.text(
                    Place::Comments,
                    Some(f),
                    pi,
                    Where::Label(format!("{q}!{reference} 메모")),
                    &author,
                    &unescape_x(&t.text()),
                    Handle::Inner { part: pi, start: t.tag_end as u32, end: t.close_start as u32, tag },
                );
            }
        }
        for a in authors {
            let n = a.text();
            if !n.trim().is_empty() {
                sink.text(
                    Place::Comments,
                    Some(f),
                    pi,
                    Where::Label(format!("{q} 메모 작성자")),
                    "메모 작성자",
                    &n,
                    text_handle(pi, a),
                );
            }
        }
    }
    for r in rels.iter().filter(|r| !r.external && r.kind() == "threadedComment") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let list: Vec<&Element> = root.children_named("threadedComment").collect();
        if list.is_empty() {
            continue;
        }
        let refs: Vec<String> = list.iter().map(|c| format!("{q}!{}", c.attr("ref").unwrap_or("?"))).collect();
        let replies = list.iter().filter(|c| c.attr("parentId").is_some()).count();
        let f = sink.finding(
            Place::ThreadedComments,
            &r.target,
            Some(&s.name),
            list.len() as u64,
            format!("'{}' 시트 대화형 메모 {}개 (답글 {}개)", s.name, list.len() - replies, replies),
            examples(&refs, 5),
            Action::RemoveComments,
        );
        for c in list {
            if let Some(t) = c.child("text") {
                sink.text(
                    Place::ThreadedComments,
                    Some(f),
                    pi,
                    Where::Label(format!("{q}!{} 대화형 메모", c.attr("ref").unwrap_or("?"))),
                    "",
                    &t.text(),
                    text_handle(pi, t),
                );
            }
        }
    }
}

fn drawings(pkg: &Package, sink: &mut Sink, part: &str, s: &SheetEntry, _index: u32) {
    let rels = pkg.rels(part);
    let sheet_hidden = s.state != SheetState::Visible;
    for r in rels.iter().filter(|r| !r.external && r.kind() == "drawing") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let drels = pkg.rels(&r.target);
        let mut shapes: Vec<Shape> = Vec::new();
        walk_shapes(&root, false, &mut shapes, &mut Vec::new());
        let q = quote_sheet(&s.name);
        // Text in shapes.
        for hidden in [false, true] {
            let place = if hidden { Place::HiddenShape } else { Place::ShapeText };
            let set: Vec<&Shape> = shapes
                .iter()
                .filter(|sh| (sh.hidden || sheet_hidden) == hidden && (!sh.texts.is_empty() || hidden))
                .collect();
            if set.is_empty() {
                continue;
            }
            let names: Vec<String> = set.iter().map(|sh| sh.name.clone()).collect();
            let with_text = set.iter().filter(|sh| !sh.texts.is_empty()).count();
            let summary = if hidden {
                format!("'{}' 시트 숨긴 도형·그림 {}개 (글이 든 것 {}개)", s.name, set.len(), with_text)
            } else {
                format!("'{}' 시트 도형·텍스트 상자 {}개에 글이 있습니다", s.name, set.len())
            };
            let f = sink.finding(
                place,
                &r.target,
                Some(&s.name),
                set.len() as u64,
                summary,
                examples(&names, 5),
                Action::MaskOnly,
            );
            for sh in set {
                for (t, span) in &sh.texts {
                    sink.text(
                        place,
                        Some(f),
                        pi,
                        Where::Label(format!("{q} 도형 '{}'", sh.name)),
                        &sh.name,
                        t,
                        Handle::Span { part: pi, start: span.0 as u32, end: span.1 as u32, attr: false },
                    );
                }
            }
        }
        // Alt text.
        let alts: Vec<&Shape> = shapes.iter().filter(|sh| !sh.alt.is_empty()).collect();
        if !alts.is_empty() {
            let shown: Vec<String> = alts.iter().flat_map(|sh| sh.alt.iter().map(|(t, _)| clip(t, 30))).collect();
            let f = sink.finding(
                Place::AltText,
                &r.target,
                Some(&s.name),
                shown.len() as u64,
                format!("'{}' 시트 그림·도형 대체 텍스트 {}개: {}", s.name, shown.len(), clip(&shown.join(", "), 80)),
                examples(&shown, 5),
                Action::MaskOnly,
            );
            for sh in alts {
                for (t, span) in &sh.alt {
                    sink.text(
                        Place::AltText,
                        Some(f),
                        pi,
                        Where::Label(format!("{q} 도형 '{}' 대체 텍스트", sh.name)),
                        &sh.name,
                        t,
                        Handle::Span { part: pi, start: span.0 as u32, end: span.1 as u32, attr: true },
                    );
                }
            }
        }
        // Charts.
        for sh in &shapes {
            for id in &sh.charts {
                if let Some(cr) = drels.iter().find(|x| &x.id == id && !x.external) {
                    chart(pkg, sink, &cr.target, s);
                }
            }
        }
    }
}

#[derive(Default, Debug)]
struct Shape {
    name: String,
    hidden: bool,
    texts: Vec<(String, (usize, usize))>,
    alt: Vec<(String, (usize, usize))>,
    charts: Vec<String>,
}

fn walk_shapes(e: &Element, hidden: bool, out: &mut Vec<Shape>, _path: &mut Vec<String>) {
    for c in e.elements() {
        if c.local == "Fallback" {
            continue;
        }
        match c.local.as_str() {
            "sp" | "pic" | "graphicFrame" | "cxnSp" | "grpSp" => {
                let nv = c.elements().find(|x| x.local.starts_with("nv")).and_then(|nv| nv.child("cNvPr"));
                let h = hidden || nv.is_some_and(|n| n.attr("hidden").is_some_and(|v| v == "1" || v == "true"));
                let mut sh = Shape {
                    name: nv.and_then(|n| n.attr("name")).unwrap_or("").into(),
                    hidden: h,
                    ..Default::default()
                };
                if let Some(n) = nv {
                    for k in ["descr", "title"] {
                        if let Some(a) = n.find_attr(k) {
                            if !a.value.trim().is_empty() && !is_default_alt(&a.value, n.attr("name").unwrap_or("")) {
                                sh.alt.push((a.value.clone(), (a.value_start, a.value_end)));
                            }
                        }
                    }
                }
                if c.local != "grpSp" {
                    for d in c.descendants() {
                        if d.local == "t" && (d.ns == xml::ns::A || d.ns == xml::ns::A_STRICT) {
                            if let Some(span) = d.text_span() {
                                let t = d.text();
                                if !t.trim().is_empty() {
                                    sh.texts.push((t, span));
                                }
                            }
                        }
                        if d.local == "chart" && d.ns == xml::ns::C {
                            if let Some(id) = d.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)) {
                                sh.charts.push(id.value.clone());
                            }
                        }
                    }
                    out.push(sh);
                } else {
                    out.push(sh);
                    walk_shapes(c, h, out, _path);
                }
            }
            _ => walk_shapes(c, hidden, out, _path),
        }
    }
}

fn chart(pkg: &Package, sink: &mut Sink, part: &str, s: &SheetEntry) {
    let Some((_, root)) = sink.dom(pkg, part) else { return };
    let pi = sink.part(part);
    let mut values: Vec<(String, (usize, usize))> = Vec::new();
    let mut refs: Vec<String> = Vec::new();
    for d in root.descendants() {
        if d.ns != xml::ns::C {
            continue;
        }
        match d.local.as_str() {
            "strCache" | "numCache" | "multiLvlStrCache" => {
                for v in d.descendants().filter(|x| x.local == "v") {
                    if let Some(span) = v.text_span() {
                        values.push((v.text(), span));
                    }
                }
            }
            "f" => refs.push(d.text()),
            _ => {}
        }
    }
    if values.is_empty() {
        return;
    }
    let f = sink.finding(
        Place::ChartCache,
        part,
        Some(&s.name),
        values.len() as u64,
        format!(
            "'{}' 시트 차트에 저장된 값 {}개 (참조: {})",
            s.name,
            fmt_n(values.len() as u64),
            clip(&refs.join(", "), 60)
        ),
        examples(&refs, 3),
        Action::MaskOnly,
    );
    for (t, span) in values {
        sink.text(
            Place::ChartCache,
            Some(f),
            pi,
            Where::Label(format!("{} 차트", quote_sheet(&s.name))),
            "차트 값",
            &t,
            Handle::Span { part: pi, start: span.0 as u32, end: span.1 as u32, attr: false },
        );
    }
}

/// Cache fields each pivot table shows as row, column or page labels, by cache
/// definition part. Values of those fields are on the sheet anyway.
pub(crate) fn displayed_pivot_fields(pkg: &Package) -> BTreeMap<String, BTreeSet<usize>> {
    let mut out: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let tables: Vec<String> = pkg
        .names()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l.contains("pivottable") && l.ends_with(".xml") && !l.contains("/_rels/")
        })
        .map(String::from)
        .collect();
    for t in tables {
        let Some(def) = pkg.rel_of_kind(&t, "pivotCacheDefinition") else { continue };
        let Some(Ok(text)) = pkg.xml_text(&t) else { continue };
        let Ok(root) = xml::parse(&text) else { continue };
        let set = out.entry(def.target).or_default();
        if let Some(fields) = root.child("pivotFields") {
            for (i, f) in fields.children_named("pivotField").enumerate() {
                if f.attr("axis").is_some() {
                    set.insert(i);
                }
            }
        }
    }
    out
}

fn pivot_caches(pkg: &Package, sink: &mut Sink, _wb_part: &str, _wb: &Element, wb_rels: &[Rel], sheets: &[SheetEntry]) {
    let mut defs: Vec<String> = wb_rels
        .iter()
        .filter(|r| !r.external && r.kind() == "pivotCacheDefinition")
        .map(|r| r.target.clone())
        .collect();
    // Caches only reachable from pivot tables.
    for n in pkg.names() {
        if n.to_ascii_lowercase().contains("pivotcachedefinition")
            && n.ends_with(".xml")
            && !defs.iter().any(|d| d.eq_ignore_ascii_case(n))
        {
            defs.push(n.into());
        }
    }
    let displayed = displayed_pivot_fields(pkg);
    for def in defs {
        let Some((_, root)) = sink.dom(pkg, &def) else { continue };
        let pi = sink.part(&def);
        let shown_fields =
            displayed.iter().find(|(k, _)| k.eq_ignore_ascii_case(&def)).map(|(_, v)| v.clone()).unwrap_or_default();
        let fields: Vec<&Element> =
            root.child("cacheFields").map(|c| c.children_named("cacheField").collect()).unwrap_or_default();
        let names: Vec<String> = fields.iter().map(|f| String::from(f.attr("name").unwrap_or(""))).collect();
        let src = root.child("cacheSource").and_then(|c| c.child("worksheetSource"));
        let src_desc = src
            .map(|w| {
                let sheet = w.attr("sheet").unwrap_or("");
                let r = w.attr("ref").or(w.attr("name")).unwrap_or("");
                if sheet.is_empty() { String::from(r) } else { format!("{}!{}", quote_sheet(sheet), r) }
            })
            .unwrap_or_default();
        let src_hidden = src
            .and_then(|w| w.attr("sheet"))
            .and_then(|n| sheets.iter().find(|s| s.name == n))
            .is_some_and(|s| s.state != SheetState::Visible);
        let src_missing = src.and_then(|w| w.attr("sheet")).is_some_and(|n| !sheets.iter().any(|s| s.name == n));
        let rec_rel =
            root.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).and_then(|a| pkg.rel_by_id(&def, &a.value));
        let records_part = rec_rel.filter(|r| !r.external).map(|r| r.target).filter(|t| pkg.contains(t));
        let mut record_count: u64 = 0;
        let mut items: Vec<(String, String, Handle)> = Vec::new();
        // Distinct values of fields the pivot tables do not show.
        for (fi, fe) in fields.iter().enumerate() {
            if shown_fields.contains(&fi) {
                continue;
            }
            if let Some(si) = fe.child("sharedItems") {
                for it in si.elements() {
                    if let Some(a) = it.find_attr("v") {
                        if matches!(it.local.as_str(), "s" | "n" | "d" | "e") && !a.value.trim().is_empty() {
                            items.push((
                                names[fi].clone(),
                                a.value.clone(),
                                Handle::Span {
                                    part: pi,
                                    start: a.value_start as u32,
                                    end: a.value_end as u32,
                                    attr: true,
                                },
                            ));
                        }
                    }
                }
            }
        }
        if let Some(u) = root.find_attr("refreshedBy").filter(|a| !a.value.trim().is_empty()) {
            items.push((
                String::from("새로 고친 사람"),
                u.value.clone(),
                Handle::Span { part: pi, start: u.value_start as u32, end: u.value_end as u32, attr: true },
            ));
        }
        if let Some(rp) = records_part.as_deref() {
            if let Some(text) = sink.load(pkg, rp) {
                let rpi = sink.part(rp);
                let mut r = Reader::with_limits(&text, sink.limits.xml);
                let mut col = 0usize;
                let mut depth_r = 0usize;
                loop {
                    match r.next() {
                        Ok(Some(Event::Start(t))) => {
                            if !is_sml(&t.ns) {
                                continue;
                            }
                            if t.local == "r" {
                                record_count += 1;
                                col = 0;
                                depth_r = r.depth();
                            } else if depth_r > 0 && r.depth() == depth_r + 1 {
                                if matches!(t.local, "s" | "n" | "d" | "e") {
                                    if let Some(a) = t.find_attr("v") {
                                        let v = a.value();
                                        if !v.trim().is_empty() {
                                            let name = names.get(col).cloned().unwrap_or_default();
                                            items.push((
                                                name,
                                                v.into_owned(),
                                                Handle::Span {
                                                    part: rpi,
                                                    start: a.value_start as u32,
                                                    end: a.value_end as u32,
                                                    attr: true,
                                                },
                                            ));
                                        }
                                    }
                                }
                                col += 1;
                            }
                        }
                        Ok(Some(Event::End(e))) => {
                            if e.local == "r" && is_sml(&e.ns) {
                                depth_r = 0;
                            }
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => break,
                        Err(e) => {
                            sink.unreadable(rp, e);
                            break;
                        }
                    }
                }
            }
        }
        if items.is_empty() && record_count == 0 {
            continue;
        }
        let mut summary = if record_count > 0 {
            format!(
                "피벗 표가 원본 데이터 사본을 갖고 있습니다: 레코드 {}개, 필드 {}개({})",
                fmt_n(record_count),
                names.len(),
                clip(&names.join(", "), 60)
            )
        } else {
            format!(
                "피벗 표 캐시에 표에 안 보이는 값 {}개가 남아 있습니다 (필드: {})",
                fmt_n(items.len() as u64),
                clip(&names.join(", "), 60)
            )
        };
        if !src_desc.is_empty() {
            summary.push_str(&format!(", 원본 {src_desc}"));
        }
        if src_hidden {
            summary.push_str(" — 원본이 숨긴 시트입니다");
        } else if src_missing {
            summary.push_str(" — 원본 시트는 이미 없지만 사본은 남아 있습니다");
        }
        let f = sink.finding(
            Place::PivotCache,
            records_part.as_deref().unwrap_or(&def),
            None,
            record_count.max(items.len() as u64),
            summary,
            examples(&names, 6),
            Action::DropPivotRecords,
        );
        for (name, v, h) in items {
            let label = format!("피벗 원본 '{name}'");
            let part_ix = match &h {
                Handle::Span { part, .. } => *part,
                _ => pi,
            };
            sink.text(Place::PivotCache, Some(f), part_ix, Where::Label(label), &name, &v, h);
        }
    }
}

fn external_links(pkg: &Package, sink: &mut Sink, wb_rels: &[Rel]) {
    for r in wb_rels.iter().filter(|r| !r.external && r.kind() == "externalLink") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let book = root.child("externalBook");
        let path_rel = book
            .and_then(|b| b.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)).map(|a| a.value.clone()))
            .and_then(|id| pkg.rel_by_id(&r.target, &id));
        let path = path_rel.as_ref().map(|p| p.raw_target.clone()).unwrap_or_default();
        let mut values: Vec<(String, (usize, usize))> = Vec::new();
        if let Some(b) = book {
            for d in b.descendants().filter(|x| x.local == "v") {
                if let Some(span) = d.text_span() {
                    let t = d.text();
                    if !t.trim().is_empty() {
                        values.push((t, span));
                    }
                }
            }
        }
        let sheet_names: Vec<String> = book
            .and_then(|b| b.child("sheetNames"))
            .map(|s| s.children_named("sheetName").filter_map(|x| x.attr("val").map(String::from)).collect())
            .unwrap_or_default();
        let f = sink.finding(
            Place::ExternalLink,
            &r.target,
            None,
            values.len() as u64,
            format!(
                "다른 파일 '{}'을(를) 참조합니다{}. 그 파일의 값 {}개가 이 파일에 복사돼 있습니다{}",
                clip(&path, 80),
                if sheet_names.is_empty() {
                    String::new()
                } else {
                    format!(" (시트: {})", clip(&sheet_names.join(", "), 40))
                },
                fmt_n(values.len() as u64),
                if is_local_path(&path) {
                    ". 경로에 컴퓨터 사용자 이름이 드러날 수 있습니다"
                } else {
                    ""
                }
            ),
            vec![path.clone()],
            if values.is_empty() { Action::MaskOnly } else { Action::RemoveExternalCache },
        );
        if !path.is_empty() {
            let h = path_rel.map(|p| rel_target_handle(pkg, sink, &r.target, &p.id)).unwrap_or(Handle::None);
            let rp = crate::package::rels_name(&r.target);
            let rpi = sink.part(&rp);
            sink.text(
                Place::ExternalLink,
                Some(f),
                rpi,
                Where::Label("외부 파일 경로".into()),
                "외부 파일 경로",
                &path,
                h,
            );
        }
        for (t, span) in values {
            sink.text(
                Place::ExternalLink,
                Some(f),
                pi,
                Where::Label("외부 파일 값".into()),
                "",
                &t,
                Handle::Span { part: pi, start: span.0 as u32, end: span.1 as u32, attr: false },
            );
        }
    }
}

fn connections(pkg: &Package, sink: &mut Sink, wb_rels: &[Rel]) {
    for r in wb_rels.iter().filter(|r| !r.external && r.kind() == "connections") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let conns: Vec<&Element> = root.children_named("connection").collect();
        if conns.is_empty() {
            continue;
        }
        let mut items: Vec<(String, String, Handle)> = Vec::new();
        let mut password = false;
        for c in &conns {
            let name = c.attr("name").unwrap_or("");
            for (e, keys) in [
                (Some(*c), &["odcFile", "description", "sourceFile"][..]),
                (c.child("dbPr"), &["connection", "command"][..]),
                (c.child("webPr"), &["url"][..]),
                (c.child("textPr"), &["sourceFile"][..]),
                (c.child("olapPr"), &[][..]),
            ] {
                let Some(e) = e else { continue };
                for k in keys {
                    if let Some(v) = e.attr(k).filter(|v| !v.trim().is_empty()) {
                        let low = v.to_ascii_lowercase();
                        if low.contains("password=") || low.contains("pwd=") {
                            password = true;
                        }
                        items.push((format!("{name} {k}"), v.into(), attr_handle(pi, e, k)));
                    }
                }
            }
        }
        let shown: Vec<String> = items.iter().map(|(k, v, _)| format!("{k}: {}", clip(v, 40))).collect();
        let f = sink.finding(
            Place::DataConnections,
            &r.target,
            None,
            conns.len() as u64,
            format!(
                "데이터 연결 {}개{}",
                conns.len(),
                if password { " — 연결 문자열에 비밀번호가 들어 있습니다" } else { "" }
            ),
            examples(&shown, 4),
            Action::MaskOnly,
        );
        for (k, v, h) in items {
            sink.text(Place::DataConnections, Some(f), pi, Where::Label(k.clone()), &k, &v, h);
        }
    }
}

fn persons(pkg: &Package, sink: &mut Sink, wb_rels: &[Rel]) {
    for r in wb_rels.iter().filter(|r| !r.external && r.kind() == "person") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let pi = sink.part(&r.target);
        let ps: Vec<&Element> = root.children_named("person").collect();
        if ps.is_empty() {
            continue;
        }
        let names: Vec<String> = ps.iter().map(|p| String::from(p.attr("displayName").unwrap_or(""))).collect();
        let f = sink.finding(
            Place::People,
            &r.target,
            None,
            ps.len() as u64,
            format!("대화형 메모 작성자 {}명: {}", ps.len(), clip(&names.join(", "), 60)),
            examples(&names, 5),
            Action::RemoveComments,
        );
        for p in ps {
            for (k, label) in [("displayName", "이름"), ("userId", "계정")] {
                if let Some(v) = p.attr(k).filter(|v| !v.trim().is_empty()) {
                    sink.text(
                        Place::People,
                        Some(f),
                        pi,
                        Where::Label(format!("메모 작성자 {label}")),
                        label,
                        v,
                        attr_handle(pi, p, k),
                    );
                }
            }
        }
    }
}

fn revisions(pkg: &Package, sink: &mut Sink, wb_rels: &[Rel]) {
    for r in wb_rels.iter().filter(|r| !r.external && r.kind() == "usernames") {
        if let Some((_, root)) = sink.dom(pkg, &r.target) {
            let pi = sink.part(&r.target);
            let us: Vec<&Element> = root.children_named("userInfo").collect();
            if !us.is_empty() {
                let names: Vec<String> = us.iter().map(|u| String::from(u.attr("name").unwrap_or(""))).collect();
                let f = sink.finding(
                    Place::People,
                    &r.target,
                    None,
                    us.len() as u64,
                    format!("공동 작업자 {}명: {}", us.len(), clip(&names.join(", "), 60)),
                    examples(&names, 5),
                    Action::RemoveRevisions,
                );
                for u in us {
                    if let Some(v) = u.attr("name") {
                        sink.text(
                            Place::People,
                            Some(f),
                            pi,
                            Where::Label("공동 작업자".into()),
                            "공동 작업자",
                            v,
                            attr_handle(pi, u, "name"),
                        );
                    }
                }
            }
        }
    }
    for r in wb_rels.iter().filter(|r| !r.external && r.kind() == "revisionHeaders") {
        let Some((_, root)) = sink.dom(pkg, &r.target) else { continue };
        let hpi = sink.part(&r.target);
        let headers: Vec<&Element> = root.children_named("header").collect();
        let users: BTreeSet<String> = headers.iter().filter_map(|h| h.attr("userName").map(String::from)).collect();
        let mut values: Vec<(String, u32, Handle)> = Vec::new();
        for h in &headers {
            let Some(id) = h.attrs.iter().find(|a| a.local == "id" && is_rel_ns(&a.ns)) else { continue };
            let Some(log) = pkg.rel_by_id(&r.target, &id.value) else { continue };
            let Some((_, lroot)) = sink.dom(pkg, &log.target) else { continue };
            let lpi = sink.part(&log.target);
            for d in lroot.descendants().filter(|x| x.local == "v" || x.local == "t") {
                let t = d.text();
                if !t.trim().is_empty() {
                    values.push((t, lpi, text_handle(lpi, d)));
                }
            }
        }
        let users_v: Vec<String> = users.into_iter().collect();
        let f = sink.finding(
            Place::Revisions,
            &r.target,
            None,
            headers.len() as u64,
            format!(
                "변경 내용 기록 {}건 (예전 값 {}개, 고친 사람: {})",
                headers.len(),
                fmt_n(values.len() as u64),
                clip(&users_v.join(", "), 60)
            ),
            examples(&users_v, 5),
            Action::RemoveRevisions,
        );
        for h in &headers {
            if let Some(u) = h.attr("userName") {
                sink.text(
                    Place::Revisions,
                    Some(f),
                    hpi,
                    Where::Label("변경한 사람".into()),
                    "변경한 사람",
                    u,
                    attr_handle(hpi, h, "userName"),
                );
            }
        }
        for (t, lpi, hnd) in values {
            sink.text(Place::Revisions, Some(f), lpi, Where::Label("변경 기록 값".into()), "", &t, hnd);
        }
    }
}

fn rich_data(pkg: &Package, sink: &mut Sink) {
    let names: Vec<String> = pkg
        .names()
        .filter(|n| n.to_ascii_lowercase().starts_with("xl/richdata/rdrichvalue") && n.ends_with(".xml"))
        .map(String::from)
        .collect();
    for n in names {
        let Some((_, root)) = sink.dom(pkg, &n) else { continue };
        let pi = sink.part(&n);
        let vals: Vec<&Element> =
            root.descendants().filter(|e| e.local == "v").filter(|e| !e.text().trim().is_empty()).collect();
        if vals.is_empty() {
            continue;
        }
        let f = sink.finding(
            Place::RichData,
            &n,
            None,
            vals.len() as u64,
            format!("데이터 형식·셀 안 그림 정보 {}개", vals.len()),
            Vec::new(),
            Action::ReportOnly,
        );
        for v in vals {
            sink.text(
                Place::RichData,
                Some(f),
                pi,
                Where::Label("데이터 형식 값".into()),
                "",
                &v.text(),
                text_handle(pi, v),
            );
        }
    }
}

fn web_extensions(pkg: &Package, sink: &mut Sink) {
    let names: Vec<String> = pkg
        .names()
        .filter(|n| n.to_ascii_lowercase().starts_with("xl/webextensions/webextension") && n.ends_with(".xml"))
        .map(String::from)
        .collect();
    for n in names {
        let Some((_, root)) = sink.dom(pkg, &n) else { continue };
        let pi = sink.part(&n);
        let props: Vec<&Element> = root.descendants().filter(|e| e.local == "property").collect();
        let f = sink.finding(
            Place::WebExtension,
            &n,
            None,
            props.len() as u64,
            format!("추가 기능 데이터 {}개", props.len()),
            Vec::new(),
            Action::ReportOnly,
        );
        for p in props {
            if let Some(v) = p.attr("value") {
                sink.text(
                    Place::WebExtension,
                    Some(f),
                    pi,
                    Where::Label(String::from(p.attr("name").unwrap_or(""))),
                    p.attr("name").unwrap_or(""),
                    v,
                    attr_handle(pi, p, "value"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_and_ranges() {
        assert_eq!(parse_cell("A1"), Some((Some(0), Some(0))));
        assert_eq!(parse_cell("$AB$12"), Some((Some(11), Some(27))));
        assert_eq!(parse_cell("XFD1048576"), Some((Some(1_048_575), Some(16_383))));
        assert_eq!(parse_cell("A0"), None);
        assert_eq!(parse_range("B:D"), Some(Range { r1: 0, c1: 1, r2: MAX_ROW, c2: 3 }));
        assert_eq!(parse_range("3:5"), Some(Range { r1: 2, c1: 0, r2: 4, c2: MAX_COL }));
        let a = parse_areas("'명단 (1)'!$A$1:$C$9,Sheet2!$A:$A");
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].0.as_deref(), Some("명단 (1)"));
    }

    #[test]
    fn escapes() {
        assert_eq!(unescape_x("a_x000D__x000A_b"), "a\r\nb");
        assert_eq!(unescape_x("_x00"), "_x00");
        assert_eq!(strip_hf_codes("&L&\"맑은 고딕,굵게\"&12홍길동&R담당&&"), "홍길동 담당&");
        assert!(is_local_path("C:\\Users\\kim\\a.xlsx"));
        assert!(is_local_path("file:///C:/Users/kim/a.xlsx"));
        assert!(!is_local_path("https://example.com"));
    }
}
