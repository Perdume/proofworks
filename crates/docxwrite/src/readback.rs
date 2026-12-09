//! Read written parts back into an [`outline`](crate::outline) by resolving
//! styles, numbering and relationships the way Word does: document defaults,
//! then the paragraph style chain (`w:basedOn`), then the character style, then
//! direct formatting; a paragraph's indent from direct formatting, else its
//! numbering level, else its style chain.

use crate::Part;
use crate::model::{Align, ParaAlign};
use crate::outline::{Kind, Line, Mark, Run, normalize_runs};
use crate::xml::{Element, Node, parse};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

fn part<'a>(parts: &'a [Part], name: &str) -> Result<&'a [u8], String> {
    parts.iter().find(|p| p.name == name).map(|p| p.data.as_slice()).ok_or_else(|| format!("missing part {name}"))
}

/// Run properties as far as the outline cares; `None` = not set at this layer.
#[derive(Clone, Debug, Default)]
struct RProps {
    font: Option<String>,
    east: Option<String>,
    size: Option<u32>,
    color: Option<String>,
    shade: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    vert: Option<String>,
}

fn on(e: &Element) -> bool {
    !matches!(e.attr("w:val"), Some("0" | "false" | "off"))
}

impl RProps {
    fn read(rpr: Option<&Element>) -> RProps {
        let mut p = RProps::default();
        let Some(rpr) = rpr else { return p };
        for e in rpr.elements() {
            match e.name.as_str() {
                "w:rFonts" => {
                    p.font = e.attr("w:ascii").map(String::from);
                    p.east = e.attr("w:eastAsia").map(String::from);
                }
                "w:sz" => p.size = e.attr("w:val").and_then(|v| v.parse().ok()),
                "w:color" => p.color = e.attr("w:val").map(String::from),
                "w:shd" => p.shade = e.attr("w:fill").map(String::from),
                "w:b" => p.bold = Some(on(e)),
                "w:i" => p.italic = Some(on(e)),
                "w:strike" => p.strike = Some(on(e)),
                "w:u" => p.underline = Some(!matches!(e.attr("w:val"), Some("none") | None)),
                "w:vertAlign" => p.vert = e.attr("w:val").map(String::from),
                _ => {}
            }
        }
        p
    }
    fn over(&mut self, o: &RProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if o.$f.is_some() { self.$f = o.$f.clone(); } )* };
        }
        take!(font, east, size, color, shade, bold, italic, underline, strike, vert);
    }
    fn run(&self, text: String, link: Option<String>) -> Run {
        Run {
            text,
            font: self.font.clone().unwrap_or_default(),
            east_font: self.east.clone().unwrap_or_default(),
            size: self.size.unwrap_or(20),
            color: self.color.clone().unwrap_or_else(|| String::from("auto")),
            shade: self.shade.clone(),
            bold: self.bold.unwrap_or(false),
            italic: self.italic.unwrap_or(false),
            underline: self.underline.unwrap_or(false),
            strike: self.strike.unwrap_or(false),
            sup: self.vert.as_deref() == Some("superscript"),
            sub: self.vert.as_deref() == Some("subscript"),
            link,
        }
    }
}

struct StyleDef {
    kind: String,
    based_on: Option<String>,
    rpr: RProps,
    left: Option<u32>,
}

struct Ctx {
    defaults: RProps,
    styles: BTreeMap<String, StyleDef>,
    /// numId -> abstract levels: ilvl -> (start, numFmt, lvlText, left)
    nums: BTreeMap<String, Levels>,
    rels: BTreeMap<String, String>,
    /// numId -> numbered list index, by first appearance
    list_ids: BTreeMap<String, u32>,
}

fn ind_left(ppr: Option<&Element>) -> Option<u32> {
    ppr.and_then(|p| p.child("w:ind")).and_then(|i| i.attr("w:left").or(i.attr("w:start"))).and_then(|v| v.parse().ok())
}

impl Ctx {
    /// Run properties of a style chain, base first.
    fn style_rpr(&self, id: &str, kind: &str) -> Result<RProps, String> {
        let mut chain = Vec::new();
        let mut cur = Some(id.to_string());
        while let Some(c) = cur {
            if chain.len() > 32 {
                return Err(format!("style chain of {id} loops"));
            }
            let s = self.styles.get(&c).ok_or_else(|| format!("style {c} not defined"))?;
            if s.kind != kind {
                return Err(format!("style {c} is a {} style, used as {kind}", s.kind));
            }
            chain.push(c.clone());
            cur = s.based_on.clone();
        }
        let mut p = RProps::default();
        for c in chain.iter().rev() {
            p.over(&self.styles[c].rpr);
        }
        Ok(p)
    }
    fn style_left(&self, id: &str) -> Option<u32> {
        let mut cur = Some(id.to_string());
        let mut n = 0;
        while let Some(c) = cur {
            let s = self.styles.get(&c)?;
            if s.left.is_some() || n > 32 {
                return s.left;
            }
            cur = s.based_on.clone();
            n += 1;
        }
        None
    }
}

fn read_styles(styles: &Element, defaults: &mut RProps) -> Result<BTreeMap<String, StyleDef>, String> {
    if let Some(d) = styles.child("w:docDefaults") {
        *defaults = RProps::read(d.child("w:rPrDefault").and_then(|r| r.child("w:rPr")));
    }
    let mut map = BTreeMap::new();
    for s in styles.elements().filter(|e| e.name == "w:style") {
        let id = s.attr("w:styleId").ok_or("style without an id")?.to_string();
        let def = StyleDef {
            kind: s.attr("w:type").unwrap_or("paragraph").to_string(),
            based_on: s.child_val("w:basedOn").map(String::from),
            rpr: RProps::read(s.child("w:rPr")),
            left: ind_left(s.child("w:pPr")),
        };
        if map.insert(id.clone(), def).is_some() {
            return Err(format!("style {id} defined twice"));
        }
    }
    Ok(map)
}

type Levels = BTreeMap<u8, (u32, String, String, Option<u32>)>;

fn read_numbering(num: &Element) -> Result<BTreeMap<String, Levels>, String> {
    let mut abs: BTreeMap<String, Levels> = BTreeMap::new();
    for a in num.elements().filter(|e| e.name == "w:abstractNum") {
        let id = a.attr("w:abstractNumId").ok_or("abstractNum without an id")?.to_string();
        let mut levels = BTreeMap::new();
        for l in a.elements().filter(|e| e.name == "w:lvl") {
            let k: u8 = l.attr("w:ilvl").and_then(|v| v.parse().ok()).ok_or("lvl without ilvl")?;
            let start = l.child_val("w:start").and_then(|v| v.parse().ok()).unwrap_or(0);
            let fmt = l.child_val("w:numFmt").unwrap_or("decimal").to_string();
            let text = l.child_val("w:lvlText").unwrap_or("").to_string();
            levels.insert(k, (start, fmt, text, ind_left(l.child("w:pPr"))));
        }
        abs.insert(id, levels);
    }
    let mut nums = BTreeMap::new();
    for n in num.elements().filter(|e| e.name == "w:num") {
        let id = n.attr("w:numId").ok_or("num without an id")?.to_string();
        let a = n.child_val("w:abstractNumId").ok_or("num without abstractNumId")?;
        let levels = abs.get(a).ok_or_else(|| format!("num {id} names a missing abstractNum {a}"))?.clone();
        nums.insert(id, levels);
    }
    Ok(nums)
}

fn read_rels(rels: &Element) -> BTreeMap<String, String> {
    rels.elements().filter_map(|r| Some((r.attr("Id")?.to_string(), r.attr("Target")?.to_string()))).collect()
}

/// Read `word/document.xml` (with styles, numbering and relationships) back to
/// outline lines.
pub fn read(parts: &[Part]) -> Result<Vec<Line>, String> {
    let doc = parse(part(parts, "word/document.xml")?)?;
    let mut defaults = RProps::default();
    let styles = read_styles(&parse(part(parts, "word/styles.xml")?)?, &mut defaults)?;
    let nums = read_numbering(&parse(part(parts, "word/numbering.xml")?)?)?;
    let rels = read_rels(&parse(part(parts, "word/_rels/document.xml.rels")?)?);
    let mut cx = Ctx { defaults, styles, nums, rels, list_ids: BTreeMap::new() };
    let body = doc.child("w:body").ok_or("no w:body")?;
    let mut lines = Vec::new();
    for e in body.elements() {
        match e.name.as_str() {
            "w:p" => lines.push(para(&mut cx, e, false)?),
            "w:tbl" => table(&mut cx, e, &mut lines)?,
            "w:sectPr" => {}
            n => return Err(format!("unexpected {n} in the body")),
        }
    }
    Ok(lines)
}

fn table(cx: &mut Ctx, t: &Element, lines: &mut Vec<Line>) -> Result<(), String> {
    let left = t
        .child("w:tblPr")
        .and_then(|p| p.child("w:tblInd"))
        .and_then(|i| i.attr("w:w"))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let rows: Vec<&Element> = t.elements().filter(|e| e.name == "w:tr").collect();
    let cols = t.child("w:tblGrid").map_or(0, |g| g.elements().filter(|e| e.name == "w:gridCol").count());
    let header = rows.first().is_some_and(|r| r.child("w:trPr").and_then(|p| p.child("w:tblHeader")).is_some());
    let at = lines.len();
    lines.push(Line {
        kind: Kind::Table { rows: rows.len() as u32, cols: cols as u32, header },
        page_break: false,
        left,
        runs: Vec::new(),
    });
    // cells of each row at their grid columns: (grid column, span, vMerge)
    let span = |c: &Element| c.child("w:tcPr").and_then(|p| p.child_val("w:gridSpan")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
    let vmerge = |c: &Element| {
        c.child("w:tcPr").and_then(|p| p.child("w:vMerge")).map(|m| match m.attr("w:val") {
            Some("restart") => true,
            _ => false,
        })
    };
    let placed: Vec<Vec<(usize, usize, Option<bool>, &Element)>> = rows
        .iter()
        .map(|r| {
            let mut gc = 0;
            r.elements()
                .filter(|e| e.name == "w:tc")
                .map(|c| {
                    let x = (gc, span(c), vmerge(c), c);
                    gc += x.1;
                    x
                })
                .collect()
        })
        .collect();
    for (ri, r) in rows.iter().enumerate() {
        let head = r.child("w:trPr").and_then(|p| p.child("w:tblHeader")).is_some();
        for &(gc, cs, vm, c) in &placed[ri] {
            if vm == Some(false) {
                // a continuation of the merged cell above
                let above = (0..ri).rev().find_map(|k| placed[k].iter().find(|x| x.0 == gc).map(|x| (x.1, x.2)));
                match above {
                    Some((s, Some(_))) if s == cs => {}
                    _ => return Err(format!("cell {ri},{gc} continues no merged cell")),
                }
                let ps: Vec<&Element> = c.elements().filter(|e| e.name != "w:tcPr").collect();
                if ps.len() != 1 || ps[0].name != "w:p" || !ps[0].elements().all(|e| e.name == "w:pPr") {
                    return Err(format!("continuation cell {ri},{gc} is not one empty paragraph"));
                }
                continue;
            }
            let mut span_rows = 1;
            if vm == Some(true) {
                for below in &placed[ri + 1..] {
                    match below.iter().find(|x| x.0 == gc) {
                        Some(x) if x.2 == Some(false) && x.1 == cs => span_rows += 1,
                        _ => break,
                    }
                }
            }
            let kids: Vec<&Element> = c.elements().filter(|e| e.name != "w:tcPr").collect();
            let first = ri == 0 && gc == 0;
            let inline = kids.len() == 1 && kids[0].name == "w:p" && !has_drawing(kids[0]);
            if inline {
                let mut l = para(cx, kids[0], true)?;
                let align = match kids[0].child("w:pPr").and_then(|p| p.child_val("w:jc")) {
                    Some("center") => Align::Center,
                    Some("right" | "end") => Align::Right,
                    Some("left" | "start") => Align::Left,
                    _ => Align::None,
                };
                if l.page_break {
                    if first {
                        // Word and LibreOffice start the table on a new page
                        lines[at].page_break = true;
                        l.page_break = false;
                    } else {
                        return Err(format!("page break inside cell {ri},{gc}"));
                    }
                }
                l.kind = Kind::Cell { row: ri as u32, col: gc as u32, header: head, align, rows: span_rows, cols: cs as u32 };
                lines.push(l);
            } else {
                lines.push(Line {
                    kind: Kind::Cell { row: ri as u32, col: gc as u32, header: head, align: Align::None, rows: span_rows, cols: cs as u32 },
                    page_break: false,
                    left: 0,
                    runs: Vec::new(),
                });
                let from = lines.len();
                for k in &kids {
                    match k.name.as_str() {
                        "w:p" => lines.push(para(cx, k, true)?),
                        "w:tbl" => table(cx, k, lines)?,
                        n => return Err(format!("unexpected {n} in cell {ri},{gc}")),
                    }
                }
                if first && lines.get(from).is_some_and(|l| l.page_break) {
                    lines[from].page_break = false;
                    lines[at].page_break = true;
                }
                if lines[from..].iter().any(|l| l.page_break) {
                    return Err(format!("page break inside cell {ri},{gc}"));
                }
            }
        }
    }
    Ok(())
}

fn has_drawing(p: &Element) -> bool {
    p.elements().any(|r| r.name == "w:r" && r.child("w:drawing").is_some())
}

/// The printed size of the picture in a run's `w:drawing`, after checking its
/// picture relationship (hundredths of a point).
fn drawing(cx: &Ctx, d: &Element) -> Result<(u32, u32), String> {
    let inline = d.child("wp:inline").ok_or("w:drawing without wp:inline")?;
    let ext = inline.child("wp:extent").ok_or("wp:inline without wp:extent")?;
    let num = |k: &str| ext.attr(k).and_then(|v| v.parse::<u64>().ok()).ok_or_else(|| format!("wp:extent without {k}"));
    let (w, h) = (num("cx")?, num("cy")?);
    if w % 127 != 0 || h % 127 != 0 {
        return Err("picture size is not a whole number of hundredths of a point".to_string());
    }
    let blip = inline
        .child("a:graphic")
        .and_then(|g| g.child("a:graphicData"))
        .and_then(|g| g.child("pic:pic"))
        .and_then(|p| p.child("pic:blipFill"))
        .and_then(|b| b.child("a:blip"))
        .ok_or("drawing without pic:pic/a:blip")?;
    let id = blip.attr("r:embed").ok_or("a:blip without r:embed")?;
    let target = cx.rels.get(id).ok_or_else(|| format!("picture {id} has no relationship"))?;
    if !target.starts_with("media/") {
        return Err(format!("picture {id} points to {target}"));
    }
    Ok(((w / 127) as u32, (h / 127) as u32))
}

fn para(cx: &mut Ctx, p: &Element, in_cell: bool) -> Result<Line, String> {
    let ppr = p.child("w:pPr");
    let style = ppr.and_then(|x| x.child_val("w:pStyle")).unwrap_or("Normal").to_string();
    let page_break = ppr.and_then(|x| x.child("w:pageBreakBefore")).is_some_and(on);
    let mut base = cx.defaults.clone();
    base.over(&cx.style_rpr(&style, "paragraph")?);
    let num = ppr.and_then(|x| x.child("w:numPr")).map(|n| {
        (
            n.child_val("w:numId").unwrap_or("").to_string(),
            n.child_val("w:ilvl").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0),
        )
    });
    let mut left = ind_left(ppr);
    let kind = if let Some(level) = style.strip_prefix("Heading").and_then(|n| n.parse::<u8>().ok()) {
        Kind::Heading(level)
    } else if let Some((id, ilvl)) = &num {
        let levels = cx.nums.get(id).ok_or_else(|| format!("numId {id} not defined"))?;
        let (start, fmt, text, lvl_left) =
            levels.get(ilvl).ok_or_else(|| format!("numId {id} has no level {ilvl}"))?.clone();
        if left.is_none() {
            left = lvl_left;
        }
        let mark = if fmt == "bullet" {
            Mark::Bullet(text)
        } else {
            let n = cx.list_ids.len() as u32 + 1;
            let list = *cx.list_ids.entry(id.clone()).or_insert(n);
            Mark::Number { list, start, format: fmt, text }
        };
        Kind::Item { depth: *ilvl, mark }
    } else if style == "Code" {
        Kind::Code
    } else if style == "Quote" {
        Kind::Quote
    } else if ppr.and_then(|x| x.child("w:pBdr")).and_then(|b| b.child("w:bottom")).is_some() {
        Kind::Rule
    } else {
        Kind::Para
    };
    if left.is_none() {
        left = cx.style_left(&style);
    }
    let kind = match (kind, ppr.and_then(|x| x.child_val("w:jc"))) {
        (Kind::Para, Some(j)) => match j {
            "left" => Kind::Aligned(ParaAlign::Left),
            "center" => Kind::Aligned(ParaAlign::Center),
            "right" => Kind::Aligned(ParaAlign::Right),
            "both" => Kind::Aligned(ParaAlign::Justify),
            "distribute" => Kind::Aligned(ParaAlign::Distribute),
            other => return Err(format!("unexpected w:jc {other}")),
        },
        (k, _) => k,
    };
    if has_drawing(p) {
        let rs: Vec<&Element> = p.elements().filter(|e| e.name != "w:pPr").collect();
        let [r] = rs[..] else { return Err("a picture paragraph holds more than one run".to_string()) };
        let kids: Vec<&Element> = r.elements().filter(|e| e.name != "w:rPr").collect();
        let [d] = kids[..] else { return Err("a picture run holds more than the drawing".to_string()) };
        let (width, height) = drawing(cx, d)?;
        return Ok(Line { kind: Kind::Image { width, height }, page_break, left: left.unwrap_or_else(|| cx.style_left(&style).unwrap_or(0)), runs: Vec::new() });
    }
    let mut runs = Vec::new();
    for n in &p.children {
        let Node::Element(e) = n else { continue };
        match e.name.as_str() {
            "w:pPr" => {}
            "w:r" => runs.push(run(cx, &base, e, None)?),
            "w:hyperlink" => {
                let link = match (e.attr("r:id"), e.attr("w:anchor")) {
                    (Some(id), None) => {
                        cx.rels.get(id).cloned().ok_or_else(|| format!("hyperlink {id} has no relationship"))?
                    }
                    (None, Some(a)) => format!("#{a}"),
                    _ => return Err("hyperlink needs exactly one of r:id and w:anchor".to_string()),
                };
                for r in e.elements() {
                    if r.name != "w:r" {
                        return Err(format!("{} inside a hyperlink", r.name));
                    }
                    runs.push(run(cx, &base, r, Some(link.clone()))?);
                }
            }
            other => return Err(format!("unexpected {other} in a paragraph")),
        }
    }
    let _ = in_cell;
    Ok(Line { kind, page_break, left: left.unwrap_or(0), runs: normalize_runs(runs) })
}

fn run(cx: &Ctx, base: &RProps, r: &Element, link: Option<String>) -> Result<Run, String> {
    let rpr = r.child("w:rPr");
    let mut p = base.clone();
    if let Some(cs) = rpr.and_then(|x| x.child_val("w:rStyle")) {
        p.over(&cx.style_rpr(cs, "character")?);
    }
    p.over(&RProps::read(rpr));
    let mut text = String::new();
    for e in r.elements() {
        match e.name.as_str() {
            "w:rPr" => {}
            "w:t" => text.push_str(&e.text()),
            "w:br" => text.push('\n'),
            "w:tab" => text.push('\t'),
            other => return Err(format!("unexpected {other} in a run")),
        }
    }
    Ok(p.run(text, link))
}
