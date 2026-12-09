//! Read written parts back into an [`Line`] outline, from the XML alone:
//! styles by name, list marks from the paragraph shape's numbering or bullet,
//! character looks from the header's character shapes, links from hyperlink
//! fields. Used by the gate; also a quick way to see what a file holds.

use crate::Part;
use crate::image::Format;
use crate::model::{Align, ParaAlign};
use crate::outline::{Kind, Line, Mark, Run, fold_cell, normalize_runs};
use crate::xml::{Element, Node, parse};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

struct CharShape {
    hangul: usize,
    latin: usize,
    size: u32,
    color: u32,
    shade: Option<u32>,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    sup: bool,
    sub: bool,
}

struct ParaShape {
    head: (String, u32, u8),
    align: String,
    border: u32,
}

struct Header {
    hangul_fonts: Vec<String>,
    latin_fonts: Vec<String>,
    chars: Vec<CharShape>,
    paras: Vec<ParaShape>,
    /// numbering id -> start per level (1-based index into the vec + 1)
    numberings: BTreeMap<u32, Vec<u32>>,
    bullets: BTreeMap<u32, char>,
    styles: Vec<String>,
    /// border fill id -> (left, right, top, bottom) line types
    fills: BTreeMap<u32, [String; 4]>,
}

fn num<T: core::str::FromStr>(e: &Element, a: &str) -> Result<T, String> {
    e.get(a)
        .ok_or_else(|| format!("{} without {a}", e.name))?
        .parse()
        .map_err(|_| format!("{} {a} is not a number", e.name))
}

fn color(s: &str) -> Option<u32> {
    s.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok())
}

fn heading_of(p: &Element) -> Option<&Element> {
    if let Some(h) = p.child("hh:heading") {
        return Some(h);
    }
    // inside hp:switch: the case Hangul reads
    let sw = p.child("hp:switch")?;
    sw.child("hp:case").and_then(|c| c.child("hh:heading"))
}

fn header(xml: &Element) -> Result<Header, String> {
    let mut h = Header {
        hangul_fonts: Vec::new(),
        latin_fonts: Vec::new(),
        chars: Vec::new(),
        paras: Vec::new(),
        numberings: BTreeMap::new(),
        bullets: BTreeMap::new(),
        styles: Vec::new(),
        fills: BTreeMap::new(),
    };
    let refs = xml.child("hh:refList").ok_or("header without hh:refList")?;
    for list in refs.elements() {
        match list.name.as_str() {
            "hh:fontfaces" => {
                for ff in list.elements() {
                    let faces: Vec<String> = ff.elements().map(|f| f.get("face").unwrap_or("").to_string()).collect();
                    match ff.get("lang") {
                        Some("HANGUL") => h.hangul_fonts = faces,
                        Some("LATIN") => h.latin_fonts = faces,
                        _ => {}
                    }
                }
            }
            "hh:borderFills" => {
                for b in list.elements() {
                    let side = |n: &str| b.child(n).and_then(|e| e.get("type")).unwrap_or("NONE").to_string();
                    h.fills.insert(
                        num(b, "id")?,
                        [side("hh:leftBorder"), side("hh:rightBorder"), side("hh:topBorder"), side("hh:bottomBorder")],
                    );
                }
            }
            "hh:charProperties" => {
                for (i, c) in list.elements().enumerate() {
                    if num::<usize>(c, "id")? != i {
                        return Err(format!("charPr {i} has id {:?}", c.get("id")));
                    }
                    let fr = c.child("hh:fontRef").ok_or("charPr without fontRef")?;
                    h.chars.push(CharShape {
                        hangul: num(fr, "hangul")?,
                        latin: num(fr, "latin")?,
                        size: num(c, "height")?,
                        color: color(c.get("textColor").unwrap_or("")).ok_or("charPr textColor")?,
                        shade: color(c.get("shadeColor").unwrap_or("none")),
                        bold: c.child("hh:bold").is_some(),
                        italic: c.child("hh:italic").is_some(),
                        underline: c.child("hh:underline").and_then(|u| u.get("type")).is_some_and(|t| t != "NONE"),
                        strike: c.child("hh:strikeout").and_then(|u| u.get("shape")).is_some_and(|t| t != "NONE"),
                        sup: c.child("hh:supscript").is_some(),
                        sub: c.child("hh:subscript").is_some(),
                    });
                }
            }
            "hh:numberings" => {
                for n in list.elements() {
                    let mut starts = Vec::new();
                    for (i, ph) in n.elements().filter(|e| e.name == "hh:paraHead").enumerate() {
                        if num::<usize>(ph, "level")? != i + 1 {
                            return Err("numbering levels out of order".to_string());
                        }
                        starts.push(num(ph, "start")?);
                    }
                    h.numberings.insert(num(n, "id")?, starts);
                }
            }
            "hh:bullets" => {
                for b in list.elements() {
                    let c = b.get("char").and_then(|s| s.chars().next()).ok_or("bullet without char")?;
                    h.bullets.insert(num(b, "id")?, c);
                }
            }
            "hh:paraProperties" => {
                for (i, p) in list.elements().enumerate() {
                    if num::<usize>(p, "id")? != i {
                        return Err(format!("paraPr {i} has id {:?}", p.get("id")));
                    }
                    let hd = heading_of(p).ok_or("paraPr without heading")?;
                    h.paras.push(ParaShape {
                        head: (hd.get("type").unwrap_or("").to_string(), num(hd, "idRef")?, num(hd, "level")?),
                        align: p.child("hh:align").and_then(|a| a.get("horizontal")).unwrap_or("").to_string(),
                        border: p.child("hh:border").map(|b| num(b, "borderFillIDRef")).transpose()?.unwrap_or(0),
                    });
                }
            }
            "hh:styles" => {
                for (i, s) in list.elements().enumerate() {
                    if num::<usize>(s, "id")? != i {
                        return Err(format!("style {i} has id {:?}", s.get("id")));
                    }
                    h.styles.push(s.get("name").unwrap_or("").to_string());
                }
            }
            _ => {}
        }
    }
    Ok(h)
}

struct Reader<'a> {
    h: &'a Header,
    lines: Vec<Line>,
    list_ids: Vec<u32>,
    /// Manifest item id -> the picture part's format.
    pictures: BTreeMap<String, Format>,
    /// Tables open around the current paragraph.
    depth: u32,
}

/// Command string of a hyperlink back to the target (`#name` for bookmarks).
fn command_target(cmd: &str) -> String {
    let mut body = cmd;
    // drop the kind tail ";n;n;n;" / ";n;n;n"
    for _ in 0..4 {
        if let Some(p) = body.rfind(';') {
            let tail = &body[p + 1..];
            if tail.is_empty() || tail.bytes().all(|b| b.is_ascii_digit()) {
                body = &body[..p];
                continue;
            }
        }
        break;
    }
    let mut out = String::new();
    let mut esc = false;
    for c in body.chars() {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else {
            out.push(c);
        }
    }
    match out.strip_prefix('?') {
        Some(mark) => format!("#{mark}"),
        None => out,
    }
}

fn link_of(field: &Element) -> String {
    let mut path = None;
    let mut cmd = None;
    if let Some(ps) = field.child("hp:parameters") {
        for p in ps.elements() {
            match p.get("name") {
                Some("Path") => path = Some(p.text()),
                Some("Command") => cmd = Some(p.text()),
                _ => {}
            }
        }
    }
    path.or_else(|| cmd.map(|c| command_target(&c))).unwrap_or_default()
}

impl Reader<'_> {
    fn look(&self, char_ref: usize, text: String, link: Option<String>) -> Result<Run, String> {
        let c = self.h.chars.get(char_ref).ok_or_else(|| format!("charPrIDRef {char_ref} out of range"))?;
        Ok(Run {
            text,
            font: self.h.latin_fonts.get(c.latin).cloned().ok_or("latin font out of range")?,
            hangul_font: self.h.hangul_fonts.get(c.hangul).cloned().ok_or("hangul font out of range")?,
            size: c.size,
            color: c.color,
            shade: c.shade,
            bold: c.bold,
            italic: c.italic,
            underline: c.underline,
            strike: c.strike,
            sup: c.sup,
            sub: c.sub,
            link,
        })
    }

    fn runs(&self, p: &Element) -> Result<Vec<Run>, String> {
        let mut runs = Vec::new();
        let mut link: Option<String> = None;
        for run in p.elements().filter(|e| e.name == "hp:run") {
            let cref: usize = num(run, "charPrIDRef")?;
            for item in run.elements() {
                match item.name.as_str() {
                    "hp:ctrl" => {
                        for f in item.elements() {
                            match (f.name.as_str(), f.get("type")) {
                                ("hp:fieldBegin", Some("HYPERLINK")) => link = Some(link_of(f)),
                                ("hp:fieldEnd", _) => link = None,
                                _ => {}
                            }
                        }
                    }
                    "hp:t" => {
                        let mut s = String::new();
                        for n in &item.children {
                            match n {
                                Node::Text(t) => s.push_str(t),
                                Node::Element(e) if e.name == "hp:lineBreak" => s.push('\n'),
                                Node::Element(e) if e.name == "hp:tab" => s.push('\t'),
                                Node::Element(e) => return Err(format!("unexpected {} in hp:t", e.name)),
                            }
                        }
                        runs.push(self.look(cref, s, link.clone())?);
                    }
                    _ => {}
                }
            }
        }
        Ok(normalize_runs(runs))
    }

    fn para(&mut self, p: &Element) -> Result<(), String> {
        let pb = p.get("pageBreak") == Some("1");
        let pref: usize = num(p, "paraPrIDRef")?;
        let sref: usize = num(p, "styleIDRef")?;
        let shape = self.h.paras.get(pref).ok_or_else(|| format!("paraPrIDRef {pref} out of range"))?;
        let style = self.h.styles.get(sref).ok_or_else(|| format!("styleIDRef {sref} out of range"))?;
        if pb && self.depth > 0 {
            return Err("page break inside a cell".to_string());
        }
        if let Some(tbl) =
            p.elements().filter(|e| e.name == "hp:run").flat_map(|r| r.elements()).find(|e| e.name == "hp:tbl")
        {
            return self.table(tbl, pb);
        }
        if let Some(pic) =
            p.elements().filter(|e| e.name == "hp:run").flat_map(|r| r.elements()).find(|e| e.name == "hp:pic")
        {
            return self.picture(pic, pb);
        }
        let runs = self.runs(p)?;
        let (htype, hid, hlevel) = &shape.head;
        let kind = if let Some(n) = style.strip_prefix("개요 ") {
            let level: u8 = n.parse().map_err(|_| "bad outline style name")?;
            if htype != "OUTLINE" || *hlevel + 1 != level {
                return Err(format!("style {style} with paragraph heading {htype} {hlevel}"));
            }
            Kind::Heading(level)
        } else if htype == "NUMBER" {
            let starts = self.h.numberings.get(hid).ok_or("numbering id out of range")?;
            let list = match self.list_ids.iter().position(|x| x == hid) {
                Some(i) => i + 1,
                None => {
                    self.list_ids.push(*hid);
                    self.list_ids.len()
                }
            } as u32;
            let start = *starts.get(*hlevel as usize).ok_or("numbering level out of range")?;
            Kind::Item { depth: *hlevel, mark: Mark::Number { list, start } }
        } else if htype == "BULLET" {
            let c = *self.h.bullets.get(hid).ok_or("bullet id out of range")?;
            Kind::Item { depth: *hlevel, mark: Mark::Bullet(c) }
        } else if style == "코드" {
            Kind::Code
        } else if style == "인용" {
            Kind::Quote
        } else if runs.is_empty()
            && self.h.fills.get(&shape.border).is_some_and(|f| f[3] != "NONE" && f[..3].iter().all(|s| s == "NONE"))
        {
            Kind::Rule
        } else {
            match shape.align.as_str() {
                "LEFT" => Kind::Aligned(ParaAlign::Left),
                "CENTER" => Kind::Aligned(ParaAlign::Center),
                "RIGHT" => Kind::Aligned(ParaAlign::Right),
                "DISTRIBUTE" => Kind::Aligned(ParaAlign::Distribute),
                _ => Kind::Para,
            }
        };
        if !matches!(kind, Kind::Code) && style == "코드" {
            return Err("code style on a list paragraph".to_string());
        }
        self.lines.push(Line { kind, page_break: pb, runs });
        Ok(())
    }

    /// A picture: its printed size, and its data must be a manifest item
    /// with a part in a picture format.
    fn picture(&mut self, pic: &Element, pb: bool) -> Result<(), String> {
        let img = pic.child("hc:img").ok_or("picture without hc:img")?;
        let id = img.get("binaryItemIDRef").ok_or("hc:img without binaryItemIDRef")?;
        if !self.pictures.contains_key(id) {
            return Err(format!("picture {id:?} is not a picture in the manifest"));
        }
        let sz = pic.child("hp:sz").ok_or("picture without hp:sz")?;
        let (width, height) = (num(sz, "width")?, num(sz, "height")?);
        if width == 0 || height == 0 {
            return Err("picture of size 0".to_string());
        }
        self.lines.push(Line { kind: Kind::Image { width, height }, page_break: pb, runs: Vec::new() });
        Ok(())
    }

    fn table(&mut self, tbl: &Element, pb: bool) -> Result<(), String> {
        let rows: u32 = num(tbl, "rowCnt")?;
        let cols: u32 = num(tbl, "colCnt")?;
        let trs: Vec<&Element> = tbl.elements().filter(|e| e.name == "hp:tr").collect();
        if trs.len() as u32 != rows {
            return Err(format!("rowCnt {rows} but {} rows", trs.len()));
        }
        if rows == 0 || cols == 0 || rows as usize * cols as usize > 1 << 24 {
            return Err(format!("table of {rows} x {cols}"));
        }
        let head_row = trs.first().is_some_and(|tr| tr.elements().all(|tc| tc.get("header") == Some("1")));
        let header = tbl.get("repeatHeader") == Some("1") && head_row;
        self.lines.push(Line { kind: Kind::Table { rows, cols, header }, page_break: pb, runs: Vec::new() });
        let (nr, nc) = (rows as usize, cols as usize);
        // places taken by the cells read so far
        let mut taken = alloc::vec![alloc::vec![false; nc]; nr];
        self.depth += 1;
        for (r, tr) in trs.iter().enumerate() {
            let mut c = 0;
            for tc in tr.elements().filter(|e| e.name == "hp:tc") {
                while c < nc && taken[r][c] {
                    c += 1;
                }
                if c == nc {
                    return Err(format!("row {r} has more cells than colCnt {cols}"));
                }
                let addr = tc.child("hp:cellAddr").ok_or("cell without cellAddr")?;
                if num::<usize>(addr, "rowAddr")? != r || num::<usize>(addr, "colAddr")? != c {
                    return Err(format!("cell {r},{c} has a wrong address"));
                }
                let (span_rows, span_cols): (u32, u32) = match tc.child("hp:cellSpan") {
                    Some(sp) => (num(sp, "rowSpan")?, num(sp, "colSpan")?),
                    None => (1, 1),
                };
                let (sr, sc) = (span_rows as usize, span_cols as usize);
                if sr == 0 || sc == 0 || r + sr > nr || c + sc > nc {
                    return Err(format!("cell {r},{c} spans {span_rows} x {span_cols} out of the table"));
                }
                for row in &mut taken[r..r + sr] {
                    for x in &mut row[c..c + sc] {
                        if *x {
                            return Err(format!("cell {r},{c} overlaps another cell"));
                        }
                        *x = true;
                    }
                }
                let sub = tc.child("hp:subList").ok_or("cell without subList")?;
                let ps: Vec<&Element> = sub.elements().filter(|e| e.name == "hp:p").collect();
                if ps.is_empty() {
                    return Err(format!("cell {r},{c} has no paragraph"));
                }
                let at = self.lines.len();
                for p in ps {
                    if p.get("pageBreak") != Some("0") {
                        return Err("page break inside a cell".to_string());
                    }
                    self.para(p)?;
                }
                let head = tc.get("header") == Some("1");
                let cell = Kind::Cell {
                    row: r as u32,
                    col: c as u32,
                    header: head,
                    align: Align::None,
                    rows: span_rows,
                    cols: span_cols,
                };
                fold_cell(&mut self.lines, at, cell);
                c += sc;
            }
        }
        self.depth -= 1;
        if let Some(r) = taken.iter().position(|row| row.iter().any(|x| !x)) {
            return Err(format!("row {r} has fewer cells than colCnt {cols}"));
        }
        Ok(())
    }
}

fn part<'a>(parts: &'a [Part], name: &str) -> Result<&'a [u8], String> {
    parts.iter().find(|p| p.name == name).map(|p| p.data.as_slice()).ok_or_else(|| format!("missing {name}"))
}

/// The pictures of the manifest (`Contents/content.hpf` items whose part is
/// under `BinData/`), each checked: the part exists and is in a picture format.
pub fn pictures(parts: &[Part]) -> Result<BTreeMap<String, Format>, String> {
    let mut out = BTreeMap::new();
    let Some(hpf) = parts.iter().find(|p| p.name == "Contents/content.hpf") else { return Ok(out) };
    let x = parse(&hpf.data).map_err(|e| format!("content.hpf: {} at {}", e.what, e.at))?;
    let Some(manifest) = x.child("opf:manifest") else { return Ok(out) };
    for item in manifest.elements().filter(|e| e.name == "opf:item") {
        let href = item.get("href").unwrap_or("");
        if !href.starts_with("BinData/") {
            continue;
        }
        let id = item.get("id").ok_or("manifest item without id")?;
        let data = part(parts, href)?;
        let f = Format::sniff(data).ok_or_else(|| format!("{href} is not a picture"))?;
        out.insert(id.to_string(), f);
    }
    Ok(out)
}

/// Read the outline of a written package.
pub fn read(parts: &[Part]) -> Result<Vec<Line>, String> {
    let hx = parse(part(parts, "Contents/header.xml")?).map_err(|e| format!("header.xml: {} at {}", e.what, e.at))?;
    let sx =
        parse(part(parts, "Contents/section0.xml")?).map_err(|e| format!("section0.xml: {} at {}", e.what, e.at))?;
    let h = header(&hx)?;
    let mut r = Reader { h: &h, lines: Vec::new(), list_ids: Vec::new(), pictures: pictures(parts)?, depth: 0 };
    for p in sx.elements() {
        if p.name != "hp:p" {
            return Err(format!("unexpected {} in the section", p.name));
        }
        r.para(p)?;
    }
    Ok(r.lines)
}
