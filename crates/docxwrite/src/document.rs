//! `word/document.xml`: the body.

use crate::model::{Align, Block, Inline, ListItem, Style, Table};
use crate::options::Options;
use crate::text::{
    HeadingLevels, STEP, TASK_DONE, TASK_OPEN, Target, code_lines, column_widths, link_suffix, link_target, plain, table_cols,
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

#[derive(Clone, Copy, Default)]
struct Ctx {
    /// Left indent from enclosing lists and quotes (twips).
    left: u32,
    /// Quote depth.
    quote: u8,
    /// List depth for the next list.
    depth: u8,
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
        }
    }

    /// The largest left indent: two thirds of the text width.
    fn max_left(&self) -> u32 {
        self.opts.page.text_width() * 2 / 3
    }

    /// Write `blocks` and return `document.xml`.
    pub fn finish(mut self, blocks: &[Block]) -> (String, Vec<ListDef>, Vec<String>) {
        let mut doc = String::with_capacity(self.out.capacity() + 1024);
        doc.push_str(concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\r\n",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>"#
        ));
        self.blocks(blocks, Ctx::default());
        if self.out.is_empty() || self.page_break || self.last_table {
            self.para(&PPr::default(), &[], Mode::Normal);
        }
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
        (doc, self.lists, self.links)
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
                let style = if ctx.quote > 0 { Some(sid::QUOTE) } else { None };
                self.para(&PPr { style, left: self.indent(ctx), ..PPr::default() }, content, Mode::Normal);
            }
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
            Block::PageBreak => self.page_break = true,
        }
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
        if self.last_table {
            // Word joins tables that touch; keep them apart
            self.para(&PPr::default(), &[], Mode::Normal);
        }
        let left = ctx.left.min(self.max_left());
        let avail = self.opts.page.text_width().saturating_sub(left).max(cols as u32 * 600);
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
        let empty: Vec<Inline> = Vec::new();
        let rows = t.header.iter().map(|h| (true, h)).chain(t.rows.iter().map(|row| (false, row)));
        for (is_head, row) in rows {
            self.out.push_str("<w:tr>");
            if is_head {
                self.out.push_str("<w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>");
            }
            for (ci, w) in widths.iter().enumerate() {
                let cell = row.get(ci).unwrap_or(&empty);
                let _ = write!(self.out, r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>"#);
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
                self.para(&p, cell, if is_head { Mode::Header } else { Mode::Normal });
                self.out.push_str("</w:tc>");
            }
            self.out.push_str("</w:tr>");
        }
        self.out.push_str("</w:tbl>");
        self.last_table = true;
    }

    fn para(&mut self, p: &PPr, content: &[Inline], mode: Mode) {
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
        self.inlines(content, mode);
        self.out.push_str("</w:p>");
        self.last_table = false;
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

/// `w:rPr` of a run, in schema order (rStyle, rFonts, b, i, strike, u, shd, vertAlign).
fn rpr(out: &mut String, opts: &Options, s: &Style, mode: Mode, link: bool) {
    let mut r = String::new();
    if link {
        val_str(&mut r, "w:rStyle", sid::HYPERLINK);
    }
    if s.code {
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
