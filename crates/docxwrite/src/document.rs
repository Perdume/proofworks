//! `word/document.xml`: the body.

use crate::image::{Format, printed_size};
use crate::model::{Align, Block, Image, Inline, ListItem, ParaAlign, Style, Table};
use crate::options::Options;
use crate::text::{
    HeadingLevels, STEP, Slot, TASK_DONE, TASK_OPEN, Target, block_cell, code_lines, column_widths, grid, link_suffix,
    link_target, plain, table_cols,
};
use crate::xml::{attr, keep_char, push_text, val_str};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// Style ids written to `styles.xml` and used here.
pub mod sid {
    pub const HEADING: [&str; 6] = ["Heading1", "Heading2", "Heading3", "Heading4", "Heading5", "Heading6"];
    pub const QUOTE: &str = "Quote";
    pub const LIST: &str = "ListParagraph";
    pub const CODE: &str = "Code";
    pub const CELL: &str = "NoSpacing";
    pub const HYPERLINK: &str = "Hyperlink";
    pub const TABLE: &str = "TableGrid";
}

/// Shade of inline code and code blocks (`w:shd w:fill`).
pub const CODE_SHADE: &str = "F2F2F2";
/// Shade of table header cells.
pub const HEAD_SHADE: &str = "E7E6E6";

/// One numbering definition per list block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListDef {
    pub ordered: bool,
    /// First number (clamped to Word's range).
    pub start: u32,
    /// Word list level of the items (depth, clamped to 0..=8).
    pub ilvl: u8,
    /// Where the number sits (twips from the margin); text at `left + STEP`.
    pub left: u32,
}

/// Number of the first list's `w:num` (1 is the heading numbering).
pub const FIRST_LIST_NUM: u32 = 2;
/// Relationship id of the first hyperlink (`rId1`..`rId3` are styles,
/// numbering and settings).
pub const FIRST_LINK_RID: usize = 4;
/// Tables nested deeper than this inside cells are written as paragraphs
/// (one per row, cells separated by tabs).
pub const MAX_TABLE_DEPTH: u32 = 16;
/// Left and right cell margins of the "Table Grid" style (twips).
pub const CELL_MARGIN: u32 = 108;
/// Placeholder text of a picture that is not in a format Word shows.
pub const NO_PICTURE: &str = "[그림]";

/// Namespaces of the drawing markup, declared on `w:document` when the body
/// holds a picture.
pub const DRAWING_NS: &str = concat!(
    r#" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#,
    r#" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
    r#" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#
);

/// Word's `w:jc` value for a paragraph alignment.
pub fn jc(a: ParaAlign) -> &'static str {
    match a {
        ParaAlign::Left => "left",
        ParaAlign::Center => "center",
        ParaAlign::Right => "right",
        ParaAlign::Justify => "both",
        ParaAlign::Distribute => "distribute",
    }
}

/// A run's size in Word's half points (1..=3276), from hundredths of a point.
pub fn half_points(size: u32) -> u32 {
    ((size.saturating_add(25)) / 50).clamp(1, 3276)
}

/// Hundredths of a point to EMU (12,700 per point).
pub fn emu(v: u32) -> u64 {
    v as u64 * 127
}

/// One picture of the package: `word/media/image<n>.<ext>`, relationship
/// `rImg<n>` (n from 1, in order of first use; identical pictures share one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    pub format: Format,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Default)]
struct Ctx {
    /// Left indent from enclosing lists and quotes (twips).
    left: u32,
    /// Quote depth.
    quote: u8,
    /// List depth for the next list.
    depth: u8,
    /// Inside a table cell of this width (twips); 0 in the body.
    cell: u32,
}

/// A level of the explicit walk: blocks in a context, or a list's items
/// (with its `w:num`, its level and the list's context).
enum Frame<'b> {
    Blocks(core::slice::Iter<'b, Block>, Ctx),
    Items(core::slice::Iter<'b, ListItem>, u32, u8, Ctx),
}

/// Paragraph properties written directly.
#[derive(Default)]
struct PPr<'s> {
    style: Option<&'s str>,
    num: Option<(u32, u8)>,
    rule: bool,
    after: Option<u32>,
    left: Option<u32>,
    jc: Option<&'static str>,
}

pub(crate) struct Body<'a> {
    opts: &'a Options,
    out: String,
    pub lists: Vec<ListDef>,
    /// External link targets, by relationship id order.
    pub links: Vec<String>,
    page_break: bool,
    /// The last thing written to the body was a table.
    last_table: bool,
    /// Open heading levels (numbered headings only).
    headings: HeadingLevels,
    /// Pictures, by `rImg` number.
    pub media: Vec<Media>,
    /// Drawing ids (`wp:docPr id`) given so far.
    drawings: u32,
    /// Tables open around the current block.
    table_depth: u32,
}

/// Mode of a paragraph's runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    /// Table header: bold.
    Header,
}

impl<'a> Body<'a> {
    pub fn new(opts: &'a Options) -> Body<'a> {
        Body {
            opts,
            out: String::with_capacity(65536),
            lists: Vec::new(),
            links: Vec::new(),
            page_break: false,
            last_table: false,
            headings: HeadingLevels::default(),
            media: Vec::new(),
            drawings: 0,
            table_depth: 0,
        }
    }

    /// The largest left indent: two thirds of the text width.
    fn max_left(&self) -> u32 {
        self.opts.page.text_width() * 2 / 3
    }

    /// Write `blocks` and return `document.xml`, the lists, the link targets
    /// and the pictures.
    pub fn finish(mut self, blocks: &[Block]) -> (String, Vec<ListDef>, Vec<String>, Vec<Media>) {
        self.blocks(blocks, Ctx::default());
        if self.out.is_empty() || self.page_break || self.last_table {
            self.para(&PPr::default(), &[], Mode::Normal);
        }
        let mut doc = String::with_capacity(self.out.len() + 1024);
        doc.push_str(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\r\n",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#,
        ));
        if self.drawings > 0 {
            doc.push_str(DRAWING_NS);
        }
        doc.push_str("><w:body>");
        doc.push_str(&self.out);
        let p = &self.opts.page;
        let (w, h) = if p.landscape { (p.height, p.width) } else { (p.width, p.height) };
        let _ = write!(doc, r#"<w:sectPr><w:pgSz w:w="{w}" w:h="{h}""#);
        if p.landscape {
            doc.push_str(r#" w:orient="landscape""#);
        }
        let _ = write!(
            doc,
            concat!(
                r#"/><w:pgMar w:top="{}" w:right="{}" w:bottom="{}" w:left="{}" w:header="{}" w:footer="{}" w:gutter="0"/>"#,
                r#"<w:cols w:space="425"/><w:docGrid w:linePitch="360"/></w:sectPr></w:body></w:document>"#
            ),
            p.top, p.right, p.bottom, p.left, p.header, p.footer
        );
        (doc, self.lists, self.links, self.media)
    }

    /// Walk `blocks` with an explicit stack, so nesting depth (a Markdown line of
    /// ten thousand `>`) never grows the call stack.
    fn blocks<'b>(&mut self, blocks: &'b [Block], ctx: Ctx) {
        let mut stack: Vec<Frame<'b>> = alloc::vec![Frame::Blocks(blocks.iter(), ctx)];
        while let Some(top) = stack.last_mut() {
            match top {
                Frame::Blocks(it, ctx) => {
                    let ctx = *ctx;
                    match it.next() {
                        None => {
                            stack.pop();
                        }
                        Some(Block::Quote(inner)) => {
                            let c = Ctx {
                                left: ctx.left.saturating_add(STEP),
                                quote: ctx.quote.saturating_add(1),
                                depth: ctx.depth,
                                cell: ctx.cell,
                            };
                            stack.push(Frame::Blocks(inner.iter(), c));
                        }
                        Some(Block::List(l)) => {
                            if !l.items.is_empty() {
                                let ilvl = ctx.depth.min(8);
                                let left = ctx.left.min(self.max_left());
                                let start = l.start.min(crate::text::MAX_START);
                                self.lists.push(ListDef { ordered: l.ordered, start, ilvl, left });
                                let num = FIRST_LIST_NUM + self.lists.len() as u32 - 1;
                                stack.push(Frame::Items(l.items.iter(), num, ilvl, ctx));
                            }
                        }
                        Some(b) => self.block(b, ctx),
                    }
                }
                Frame::Items(it, num, ilvl, ctx) => {
                    let (num, ilvl, ctx) = (*num, *ilvl, *ctx);
                    match it.next() {
                        None => {
                            stack.pop();
                        }
                        Some(item) => {
                            let rest = self.item(item, num, ilvl);
                            let inner = Ctx {
                                left: ctx.left.saturating_add(STEP),
                                quote: ctx.quote,
                                depth: ctx.depth.saturating_add(1),
                                cell: ctx.cell,
                            };
                            stack.push(Frame::Blocks(rest.iter(), inner));
                        }
                    }
                }
            }
        }
    }

    fn indent(&self, ctx: Ctx) -> Option<u32> {
        if ctx.left == 0 { None } else { Some(ctx.left.min(self.max_left())) }
    }

    fn block(&mut self, b: &Block, ctx: Ctx) {
        match b {
            Block::Heading { level, content } => {
                let mut level = (*level).clamp(1, 6);
                if self.opts.heading_numbers {
                    // numbered headings follow the outline: siblings stay
                    // siblings and no level is skipped (1. then 가. then 1))
                    level = self.headings.next(level);
                }
                let p = PPr { style: Some(sid::HEADING[level as usize - 1]), left: self.indent(ctx), ..PPr::default() };
                self.para(&p, content, Mode::Normal);
            }
            Block::Paragraph(content) => {
                let style = body_style(ctx);
                self.para(&PPr { style, left: self.indent(ctx), ..PPr::default() }, content, Mode::Normal);
            }
            Block::Aligned { align, content } => {
                let p = PPr { style: body_style(ctx), left: self.indent(ctx), jc: Some(jc(*align)), ..PPr::default() };
                self.para(&p, content, Mode::Normal);
            }
            Block::Image(im) => self.image(im, ctx),
            Block::Table(t) => self.table(t, ctx),
            // walked by `blocks`
            Block::List(_) | Block::Quote(_) => {}
            Block::Code { text, .. } => {
                let lines = code_lines(text);
                let n = lines.len();
                for (i, line) in lines.into_iter().enumerate() {
                    let p = PPr {
                        style: Some(sid::CODE),
                        left: self.indent(ctx),
                        after: if i + 1 == n { Some(self.opts.para_after) } else { None },
                        ..PPr::default()
                    };
                    self.para(&p, &[Inline::Text { text: line, style: Style::default() }], Mode::Normal);
                }
            }
            Block::Rule => {
                self.para(&PPr { rule: true, left: self.indent(ctx), ..PPr::default() }, &[], Mode::Normal);
            }
            // a page break inside a cell has no place to go
            Block::PageBreak => self.page_break |= ctx.cell == 0,
        }
    }

    /// A picture in a paragraph of its own; a paragraph with its description
    /// when the data is not a picture Word shows.
    fn image(&mut self, im: &Image, ctx: Ctx) {
        let style = body_style(ctx);
        let Some(format) = Format::sniff(&im.data) else {
            let text = if im.alt.trim().is_empty() { NO_PICTURE } else { im.alt.as_str() };
            let p = PPr { style, left: self.indent(ctx), ..PPr::default() };
            self.para(&p, &[Inline::text(text)], Mode::Normal);
            return;
        };
        let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
        let room = room.saturating_sub(self.indent(ctx).unwrap_or(0)).max(567);
        // twips to hundredths of a point: x 5
        let (w, h) = printed_size(&im.data, im.width, im.height, room.saturating_mul(5));
        let n = match self.media.iter().position(|m| m.format == format && m.data == im.data) {
            Some(k) => k + 1,
            None => {
                self.media.push(Media { format, data: im.data.clone() });
                self.media.len()
            }
        };
        self.drawings += 1;
        let id = self.drawings;
        let p = PPr { style, left: self.indent(ctx), ..PPr::default() };
        self.open_para(&p);
        let (cx, cy) = (emu(w), emu(h));
        let _ = write!(
            self.out,
            concat!(
                r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>"#,
                r#"<wp:effectExtent l="0" t="0" r="0" b="0"/><wp:docPr id="{id}" name="그림 {id}""#
            ),
            cx = cx,
            cy = cy,
            id = id
        );
        let alt: String = im.alt.chars().filter(|&c| crate::xml::keep_char(c)).collect();
        if !alt.is_empty() {
            attr(&mut self.out, "descr", &alt);
        }
        let _ = write!(
            self.out,
            concat!(
                r#"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>"#,
                r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
                r#"<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image{n}.{ext}"/><pic:cNvPicPr/></pic:nvPicPr>"#,
                r#"<pic:blipFill><a:blip r:embed="rImg{n}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
                r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>"#,
                r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>"#,
                r#"</wp:inline></w:drawing></w:r></w:p>"#
            ),
            n = n,
            ext = format.ext(),
            cx = cx,
            cy = cy
        );
        self.last_table = false;
    }

    /// Write an item's numbered paragraph; return its later blocks.
    fn item<'b>(&mut self, item: &'b ListItem, num: u32, ilvl: u8) -> &'b [Block] {
        let (first, rest): (&[Inline], &[Block]) = match item.blocks.first() {
            Some(Block::Paragraph(inl)) => (inl, &item.blocks[1..]),
            _ => (&[], &item.blocks[..]),
        };
        let mut content: Vec<Inline>;
        let first = match item.checked {
            Some(done) => {
                content = alloc::vec![Inline::text(if done { TASK_DONE } else { TASK_OPEN })];
                content.extend_from_slice(first);
                &content[..]
            }
            None => first,
        };
        let p = PPr { style: Some(sid::LIST), num: Some((num, ilvl)), ..PPr::default() };
        self.para(&p, first, Mode::Normal);
        rest
    }

    fn table(&mut self, t: &Table, ctx: Ctx) {
        let cols = table_cols(t);
        let nrows = t.rows.len() + usize::from(t.header.is_some());
        if cols == 0 || nrows == 0 {
            return;
        }
        if self.table_depth >= MAX_TABLE_DEPTH {
            self.flat_table(t, ctx);
            return;
        }
        if self.last_table {
            // Word joins tables that touch; keep them apart
            self.para(&PPr::default(), &[], Mode::Normal);
        }
        let left = ctx.left.min(self.max_left());
        let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
        let avail = room.saturating_sub(left).max(cols as u32 * 600);
        let widths = column_widths(t, cols, avail);
        let total: u32 = widths.iter().sum();
        let _ = write!(
            self.out,
            r#"<w:tbl><w:tblPr><w:tblStyle w:val="{}"/><w:tblW w:w="{total}" w:type="dxa"/>"#,
            sid::TABLE
        );
        if left > 0 {
            let _ = write!(self.out, r#"<w:tblInd w:w="{left}" w:type="dxa"/>"#);
        }
        self.out.push_str(concat!(
            r#"<w:tblLayout w:type="fixed"/><w:tblLook w:val="04A0" w:firstRow="1" w:lastRow="0""#,
            r#" w:firstColumn="1" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid>"#
        ));
        for w in &widths {
            let _ = write!(self.out, r#"<w:gridCol w:w="{w}"/>"#);
        }
        self.out.push_str("</w:tblGrid>");
        let g = grid(t, nrows, cols);
        let empty: Vec<Inline> = Vec::new();
        let rows = t.header.iter().map(|h| (true, h)).chain(t.rows.iter().map(|row| (false, row)));
        self.table_depth += 1;
        for (ri, (is_head, row)) in rows.enumerate() {
            self.out.push_str("<w:tr>");
            if is_head {
                self.out.push_str("<w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>");
            }
            let mut ci = 0;
            while ci < cols {
                let (span_rows, span_cols, cont) = match g[ri][ci] {
                    Slot::Cell { rows, cols } => (rows, cols as usize, false),
                    // the rows below a merged cell's first row hold an empty
                    // continuation cell as wide as the merged cell
                    Slot::Covered { row, col } if col as usize == ci => match g[row as usize][ci] {
                        Slot::Cell { cols, .. } => (1, cols as usize, true),
                        Slot::Covered { .. } => (1, 1, true),
                    },
                    Slot::Covered { .. } => {
                        ci += 1;
                        continue;
                    }
                };
                let w: u32 = widths[ci..ci + span_cols].iter().sum();
                let _ = write!(self.out, r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>"#);
                if span_cols > 1 {
                    let _ = write!(self.out, r#"<w:gridSpan w:val="{span_cols}"/>"#);
                }
                if cont {
                    self.out.push_str("<w:vMerge/>");
                } else if span_rows > 1 {
                    self.out.push_str(r#"<w:vMerge w:val="restart"/>"#);
                }
                if is_head {
                    let _ = write!(self.out, r#"<w:shd w:val="clear" w:color="auto" w:fill="{HEAD_SHADE}"/>"#);
                }
                self.out.push_str("</w:tcPr>");
                let jc = match t.align.get(ci).copied().unwrap_or_default() {
                    Align::Center => Some("center"),
                    Align::Right => Some("right"),
                    Align::Left | Align::None => None,
                };
                let p = PPr { style: Some(sid::CELL), jc, ..PPr::default() };
                match (cont, block_cell(t, ri, ci)) {
                    (true, _) => self.para(&PPr { style: Some(sid::CELL), ..PPr::default() }, &[], Mode::Normal),
                    (false, Some(blocks)) => {
                        let inner = Ctx { left: 0, quote: 0, depth: 0, cell: w.saturating_sub(2 * CELL_MARGIN).max(300) };
                        self.last_table = false;
                        self.blocks(blocks, inner);
                        if self.last_table || !self.out.ends_with("</w:p>") {
                            self.para(&PPr { style: Some(sid::CELL), ..PPr::default() }, &[], Mode::Normal);
                        }
                    }
                    (false, None) => {
                        let cell = row.get(ci).unwrap_or(&empty);
                        self.para(&p, cell, if is_head { Mode::Header } else { Mode::Normal });
                    }
                }
                self.out.push_str("</w:tc>");
                ci += span_cols;
            }
            self.out.push_str("</w:tr>");
        }
        self.table_depth -= 1;
        self.out.push_str("</w:tbl>");
        self.last_table = true;
    }

    /// A table too deeply nested: one paragraph per row, cells separated by
    /// tabs (block cells by their text).
    fn flat_table(&mut self, t: &Table, ctx: Ctx) {
        let cols = table_cols(t);
        let empty: Vec<Inline> = Vec::new();
        for (ri, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
            let mut content: Vec<Inline> = Vec::new();
            for ci in 0..cols {
                if ci > 0 {
                    content.push(Inline::text("\t"));
                }
                match block_cell(t, ri, ci) {
                    Some(b) => content.push(Inline::text(&crate::text::blocks_plain(b))),
                    None => content.extend(row.get(ci).unwrap_or(&empty).iter().cloned()),
                }
            }
            let p = PPr { style: body_style(ctx), left: self.indent(ctx), ..PPr::default() };
            self.para(&p, &content, Mode::Normal);
        }
    }

    fn para(&mut self, p: &PPr, content: &[Inline], mode: Mode) {
        self.open_para(p);
        self.inlines(content, mode);
        self.out.push_str("</w:p>");
        self.last_table = false;
    }

    /// `<w:p>` and its properties.
    fn open_para(&mut self, p: &PPr) {
        self.out.push_str("<w:p>");
        let page_break = core::mem::take(&mut self.page_break);
        let mut ppr = String::new();
        if let Some(s) = p.style {
            val_str(&mut ppr, "w:pStyle", s);
        }
        if page_break {
            ppr.push_str("<w:pageBreakBefore/>");
        }
        if let Some((num, ilvl)) = p.num {
            let _ = write!(ppr, r#"<w:numPr><w:ilvl w:val="{ilvl}"/><w:numId w:val="{num}"/></w:numPr>"#);
        }
        if p.rule {
            ppr.push_str(r#"<w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="auto"/></w:pBdr>"#);
        }
        if let Some(a) = p.after {
            let _ = write!(ppr, r#"<w:spacing w:after="{a}"/>"#);
        }
        if let Some(l) = p.left {
            let _ = write!(ppr, r#"<w:ind w:left="{l}"/>"#);
        }
        if let Some(j) = p.jc {
            val_str(&mut ppr, "w:jc", j);
        }
        if !ppr.is_empty() {
            self.out.push_str("<w:pPr>");
            self.out.push_str(&ppr);
            self.out.push_str("</w:pPr>");
        }
    }

    fn inlines(&mut self, inl: &[Inline], mode: Mode) {
        let mut i = 0;
        while i < inl.len() {
            let link = match &inl[i] {
                Inline::Text { style, .. } => style.link.as_deref(),
                Inline::Break => None,
            };
            let mut j = i + 1;
            while j < inl.len() {
                let l = match &inl[j] {
                    Inline::Text { style, .. } => style.link.as_deref(),
                    Inline::Break => link,
                };
                if l != link {
                    break;
                }
                j += 1;
            }
            let group = &inl[i..j];
            let target = link.map_or(Target::None, link_target);
            let mut body = String::new();
            for x in group {
                run(&mut body, self.opts, x, mode, target != Target::None);
            }
            match &target {
                Target::None => self.out.push_str(&body),
                _ if body.is_empty() => {}
                Target::Anchor(name) => {
                    self.out.push_str("<w:hyperlink");
                    attr(&mut self.out, "w:anchor", name);
                    self.out.push_str(r#" w:history="1">"#);
                    self.out.push_str(&body);
                    self.out.push_str("</w:hyperlink>");
                }
                Target::External(url) => {
                    let idx = match self.links.iter().position(|u| u == url) {
                        Some(k) => k,
                        None => {
                            self.links.push(url.clone());
                            self.links.len() - 1
                        }
                    };
                    let _ = write!(self.out, r#"<w:hyperlink r:id="rId{}" w:history="1">"#, FIRST_LINK_RID + idx);
                    self.out.push_str(&body);
                    self.out.push_str("</w:hyperlink>");
                }
            }
            if let Some(url) = link {
                if self.opts.link_urls {
                    if let Some(sfx) = link_suffix(&plain(group), url) {
                        run(&mut self.out, self.opts, &Inline::text(&sfx), mode, false);
                    }
                }
            }
            i = j;
        }
    }
}

/// Paragraph style of body text: "Quote" in a quote, "No Spacing" in a cell,
/// else none ("Normal").
fn body_style(ctx: Ctx) -> Option<&'static str> {
    if ctx.quote > 0 {
        Some(sid::QUOTE)
    } else if ctx.cell > 0 {
        Some(sid::CELL)
    } else {
        None
    }
}

/// `w:rPr` of a run, in schema order (rStyle, rFonts, b, i, strike, u, shd, vertAlign).
fn rpr(out: &mut String, opts: &Options, s: &Style, mode: Mode, link: bool) {
    let mut r = String::new();
    if link {
        val_str(&mut r, "w:rStyle", sid::HYPERLINK);
    }
    let font: String = s.font.chars().filter(|&c| crate::xml::keep_char(c)).collect();
    if !font.is_empty() {
        r.push_str("<w:rFonts");
        for a in ["w:ascii", "w:eastAsia", "w:hAnsi", "w:cs"] {
            attr(&mut r, a, &font);
        }
        r.push_str("/>");
    } else if s.code {
        r.push_str("<w:rFonts");
        attr(&mut r, "w:ascii", &opts.fonts.code);
        attr(&mut r, "w:eastAsia", &opts.fonts.code_hangul);
        attr(&mut r, "w:hAnsi", &opts.fonts.code);
        attr(&mut r, "w:cs", &opts.fonts.code);
        r.push_str("/>");
    }
    if s.bold || mode == Mode::Header {
        r.push_str("<w:b/><w:bCs/>");
    }
    if s.italic {
        r.push_str("<w:i/><w:iCs/>");
    }
    if s.strike {
        r.push_str("<w:strike/>");
    }
    if s.size > 0 {
        let hp = half_points(s.size);
        let _ = write!(r, r#"<w:sz w:val="{hp}"/><w:szCs w:val="{hp}"/>"#);
    }
    if s.underline {
        r.push_str(r#"<w:u w:val="single"/>"#);
    }
    if s.code {
        let _ = write!(r, r#"<w:shd w:val="clear" w:color="auto" w:fill="{CODE_SHADE}"/>"#);
    }
    if s.superscript {
        r.push_str(r#"<w:vertAlign w:val="superscript"/>"#);
    } else if s.subscript {
        r.push_str(r#"<w:vertAlign w:val="subscript"/>"#);
    }
    if !r.is_empty() {
        out.push_str("<w:rPr>");
        out.push_str(&r);
        out.push_str("</w:rPr>");
    }
}

/// One `w:r` for `x` (nothing when it carries no character XML can hold):
/// text in `w:t`, `\n` as `w:br`, `\t` as `w:tab`.
fn run(out: &mut String, opts: &Options, x: &Inline, mode: Mode, link: bool) {
    let (text, style) = match x {
        Inline::Break => {
            out.push_str("<w:r>");
            rpr(out, opts, &Style::default(), mode, link);
            out.push_str("<w:br/></w:r>");
            return;
        }
        Inline::Text { text, style } => (text, style),
    };
    if !text.chars().any(keep_char) {
        return;
    }
    out.push_str("<w:r>");
    rpr(out, opts, style, mode, link);
    let mut open = false;
    for c in text.chars().filter(|&c| keep_char(c)) {
        match c {
            '\n' | '\t' => {
                if open {
                    out.push_str("</w:t>");
                    open = false;
                }
                out.push_str(if c == '\n' { "<w:br/>" } else { "<w:tab/>" });
            }
            c => {
                if !open {
                    out.push_str(r#"<w:t xml:space="preserve">"#);
                    open = true;
                }
                let mut b = [0u8; 4];
                push_text(out, c.encode_utf8(&mut b));
            }
        }
    }
    if open {
        out.push_str("</w:t>");
    }
    out.push_str("</w:r>");
}
