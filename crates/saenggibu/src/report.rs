//! The batch report: the checked sheet as an `.xlsx`, with problem cells
//! coloured (red: over the limit; yellow: 기재 금지 의심), a 바이트 and a
//! 점검 내용 column beside each checked column, and the reasons in a cell
//! note (메모) on each problem cell, plus a sheet that says which rules were
//! used.
//!
//! `ooxml` writes the workbook; the notes (`xl/comments1.xml` and the VML
//! shapes Excel draws them with) are added to its package here.

use crate::engine::{self, Boundary, RuleSet};
use crate::table::{Book, CellResult, Layout, Results};
use crate::{Checked, Settings};
use ooxml::xml::escape_text;
use ooxml::{Fill, Look, Package, Part, SheetOptions, Value, WorkbookWriter};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Name of the results sheet.
pub const SHEET: &str = "점검 결과";
/// Name of the rules sheet.
pub const ABOUT: &str = "점검 기준";
/// Author of the notes.
pub const AUTHOR: &str = "생기부 점검기";

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// What the 점검 내용 cell and the note say about a checked cell.
pub fn describe(c: &Checked, text: &str) -> String {
    let mut lines = Vec::new();
    if let (true, Some(limit)) = (c.over(), c.limit) {
        let mut l =
            format!("{}바이트 초과 (한도 {}바이트, 지금 {}바이트)", thousands(c.over_by()), thousands(limit), thousands(c.count.bytes));
        if let Some(t) = c.trim {
            let tail: String = text[..t.cut].chars().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
            let at = match t.boundary {
                Boundary::Sentence => "(문장 끝)",
                Boundary::Word => "(낱말 끝)",
                _ => "",
            };
            let _ = write!(l, " · 자를 곳: '…{}' 뒤{at}", tail.trim());
        }
        lines.push(l);
    }
    for f in &c.findings {
        lines.push(format!("{}: '{}' ({})", f.label, &text[f.span.clone()], f.source));
    }
    lines.join("\n")
}

fn fill_for(c: &CellResult) -> Fill {
    if c.checked.over() {
        Fill::Removed
    } else if !c.checked.findings.is_empty() {
        Fill::Changed
    } else {
        Fill::None
    }
}

/// Write the report.
pub fn write(book: &Book, sheet_ix: usize, layout: &Layout, res: &Results, s: &Settings) -> Vec<u8> {
    let sheet = &book.sheets[sheet_ix];
    let checked: Vec<usize> = layout.columns.iter().filter(|c| c.area.is_some()).map(|c| c.col).collect();
    let by_cell: BTreeMap<(usize, usize), &CellResult> =
        res.rows.iter().flat_map(|r| r.cells.iter().map(move |c| ((r.row, c.col), c))).collect();
    let width = layout.columns.len();

    let mut w = WorkbookWriter::new();
    w.start_sheet(SHEET, SheetOptions { header_rows: layout.header + 1, text_columns: Vec::new(), autofilter: false });
    // notes by output (row, col)
    let mut notes: Vec<(usize, usize, String)> = Vec::new();
    for (r, row) in sheet.grid.iter().enumerate() {
        let mut out: Vec<(String, bool, Look)> = Vec::with_capacity(width + 2 * checked.len());
        for col in 0..width {
            let v = row.get(col).cloned().unwrap_or_default();
            let is_checked = checked.contains(&col);
            if r < layout.header || !is_checked {
                // numbers stay numbers (번호), everything else is text as shown
                let num = r > layout.header && ooxml::number_shape(&v).is_some();
                out.push((v, num, Look::default()));
                continue;
            }
            if r == layout.header {
                let area = layout.columns[col].area.as_deref().and_then(|a| s.rules.limit(a));
                let limit = area.and_then(|a| a.bytes()).map_or(String::new(), |b| format!(" (한도 {})", thousands(b)));
                out.push((v.clone(), false, Look::default()));
                out.push((format!("{v} 바이트{limit}"), false, Look::default()));
                out.push((format!("{v} 점검 내용"), false, Look::default()));
                continue;
            }
            match by_cell.get(&(r, col)) {
                Some(c) => {
                    let fill = fill_for(c);
                    let why = describe(&c.checked, &c.text);
                    if c.problem() {
                        notes.push((r, out.len(), why.clone()));
                    }
                    out.push((v, false, Look { fill, ..Look::default() }));
                    out.push((
                        c.checked.count.bytes.to_string(),
                        true,
                        Look { fill: if c.checked.over() { Fill::Removed } else { Fill::None }, ..Look::default() },
                    ));
                    out.push((if why.is_empty() { "문제 없음".to_string() } else { why }, false, Look { fill, ..Look::default() }));
                }
                None => {
                    out.push((v, false, Look::default()));
                    out.push((String::new(), false, Look::default()));
                    out.push((String::new(), false, Look::default()));
                }
            }
        }
        let cells: Vec<(Value<'_>, Look)> = out
            .iter()
            .map(|(v, num, look)| {
                let val = if v.is_empty() {
                    Value::Empty
                } else if *num {
                    Value::Number(v)
                } else {
                    Value::Text(v)
                };
                (val, *look)
            })
            .collect();
        w.push_row_styled(&cells);
    }

    // the rules used
    w.start_sheet(ABOUT, SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: false });
    let rows = about_rows(&s.rules, s);
    for r in &rows {
        let cells: Vec<Value<'_>> = r.iter().map(|v| if v.is_empty() { Value::Empty } else { Value::Text(v) }).collect();
        w.push_row(&cells);
    }
    let mut pkg = w.finish();
    add_notes(&mut pkg, 1, &notes);
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for p in &pkg.parts {
        // names are ASCII and unique: cannot fail
        let _ = z.add_file(p.name.as_bytes(), &p.data, &opt);
    }
    z.finish(b"")
}

fn about_rows(rs: &RuleSet, s: &Settings) -> Vec<Vec<String>> {
    let mut rows = vec![vec!["항목".to_string(), "내용".into(), "근거".into()]];
    rows.push(vec!["기준".into(), format!("{} ({})", rs.title, rs.level.korean()), String::new()]);
    rows.push(vec![
        "바이트 계산".into(),
        format!("한글 1자 3바이트, 영문·숫자 1자 1바이트, 줄바꿈 {}바이트 (그 밖의 문자는 UTF-8 길이)", s.bytes.newline),
        engine::byte_source(rs),
    ]);
    rows.push(vec!["빨간 칸".into(), "바이트 한도를 넘었어요.".into(), String::new()]);
    rows.push(vec![
        "노란 칸".into(),
        "기재 금지 사항으로 의심되는 표현이 있어요. 칸의 메모와 '점검 내용' 열을 보세요.".into(),
        String::new(),
    ]);
    rows.push(vec![
        "주의".into(),
        "규칙은 학년도마다 바뀌어요. 위 '기준'의 학년도가 올해 기재요령인지 확인하세요. 표시는 의심 표현이고 판단은 선생님이 해요.".into(),
        String::new(),
    ]);
    for l in engine::prose_limits(rs) {
        let v = match l.chars {
            Some(c) => format!(
                "{}자 ({}바이트){}",
                thousands(c as usize),
                thousands(c as usize * 3),
                if l.per.is_empty() { String::new() } else { format!(", {}", l.per) }
            ),
            None => "제한 없음".to_string(),
        };
        rows.push(vec![format!("한도: {}", engine::area_name(l)), v, engine::limit_source(rs, l)]);
    }
    for (id, label) in rs.categories() {
        let rule = rs.rules.iter().find(|r| r.category == id);
        rows.push(vec![
            format!("금지: {label}"),
            rule.map_or(String::new(), |r| r.message.clone()),
            rule.map_or(String::new(), |r| r.source.clone()),
        ]);
    }
    rows
}

/// Add cell notes to sheet `sheet` (1-based part number) of a package.
/// `notes`: (row, col, text), 0-based.
pub fn add_notes(pkg: &mut Package, sheet: usize, notes: &[(usize, usize, String)]) {
    if notes.is_empty() {
        return;
    }
    let sheet_name = format!("xl/worksheets/sheet{sheet}.xml");
    let comments_name = format!("xl/comments{sheet}.xml");
    let vml_name = format!("xl/drawings/vmlDrawing{sheet}.vml");

    let mut c = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors><author>",
    );
    escape_text(AUTHOR, &mut c);
    c.push_str("</author></authors><commentList>");
    let mut v = String::from(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"1\"/></o:shapelayout><v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>",
    );
    for (i, (r, col, text)) in notes.iter().enumerate() {
        let _ = write!(c, "<comment ref=\"{}{}\" authorId=\"0\"><text><r><t xml:space=\"preserve\">", ooxml::col_name(*col), r + 1);
        escape_text(text, &mut c);
        c.push_str("</t></r></text></comment>");
        let lines = text.lines().count().max(1);
        let _ = write!(
            v,
            "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:80pt;margin-top:2pt;width:260pt;height:{}pt;z-index:{};visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/><v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {}, 2, {}, 15, {}, 2</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{}</x:Row><x:Column>{}</x:Column></x:ClientData></v:shape>",
            1025 + i,
            18 * lines + 14,
            i + 1,
            col + 1,
            r,
            col + 4,
            r + 2 + lines,
            r,
            col
        );
    }
    c.push_str("</commentList></comments>");
    v.push_str("</xml>");

    for p in pkg.parts.iter_mut() {
        if p.name == "[Content_Types].xml" {
            let mut s = String::from_utf8_lossy(&p.data).into_owned();
            let add = format!(
                "<Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/><Override PartName=\"/{comments_name}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/></Types>"
            );
            s = s.replacen("</Types>", &add, 1);
            p.data = s.into_bytes();
        } else if p.name == sheet_name {
            let s = String::from_utf8_lossy(&p.data).replacen("</worksheet>", "<legacyDrawing r:id=\"rIdNoteVml\"/></worksheet>", 1);
            p.data = s.into_bytes();
        }
    }
    let rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rIdNotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"../comments{sheet}.xml\"/><Relationship Id=\"rIdNoteVml\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing\" Target=\"../drawings/vmlDrawing{sheet}.vml\"/></Relationships>"
    );
    pkg.parts.push(Part { name: format!("xl/worksheets/_rels/sheet{sheet}.xml.rels"), data: rels.into_bytes() });
    pkg.parts.push(Part { name: comments_name, data: c.into_bytes() });
    pkg.parts.push(Part { name: vml_name, data: v.into_bytes() });
}

/// Read back the notes of a report (for tests): (cell ref, text).
pub fn read_notes(xlsx: &[u8]) -> Vec<(String, String)> {
    let Ok(ar) = zipkit::read::Archive::open(xlsx) else { return Vec::new() };
    let Some(e) = ar.entries.iter().find(|e| e.name == b"xl/comments1.xml") else { return Vec::new() };
    let Ok(data) = ar.extract(xlsx, e, 64 << 20) else { return Vec::new() };
    let src = String::from_utf8_lossy(&data);
    let Ok(tokens) = ooxml::xml::tokenize(&src) else { return Vec::new() };
    let mut out = Vec::new();
    let mut cur: Option<(String, String)> = None;
    let mut in_t = false;
    for t in tokens {
        match t {
            ooxml::xml::Token::Start { name: "comment", attrs, .. } => {
                let r = attrs.iter().find(|(k, _)| *k == "ref").map(|(_, v)| v.clone()).unwrap_or_default();
                cur = Some((r, String::new()));
            }
            ooxml::xml::Token::End("comment") => out.extend(cur.take()),
            ooxml::xml::Token::Start { name: "t", empty, .. } => in_t = !empty,
            ooxml::xml::Token::End("t") => in_t = false,
            ooxml::xml::Token::Text(s) if in_t => {
                if let Some((_, t)) = cur.as_mut() {
                    t.push_str(&s);
                }
            }
            _ => {}
        }
    }
    out
}
