//! A flat outline of what a document should look like once written: one line
//! per Word paragraph (or table / table cell) with its kind, its left indent and
//! its runs with their effective look. [`outline`] computes it from the model;
//! [`crate::readback::read`] computes it from written parts by resolving styles
//! the way Word does. The gate compares the two.

use crate::document::{CELL_MARGIN, MAX_TABLE_DEPTH, NO_PICTURE, half_points};
use crate::image::{Format, printed_size};
use crate::model::{Align, Block, Doc, Inline, ParaAlign, Style};
use crate::options::{ListNumbers, Options};
use crate::text::{
    HeadingLevels, STEP, Slot, TASK_DONE, TASK_OPEN, Target, block_cell, blocks_plain, code_lines, column_widths, grid,
    link_suffix, link_target, plain, table_cols,
};
use crate::xml::keep_char;
use alloc::string::String;
use alloc::vec::Vec;

/// What a line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Built-in style "heading N".
    Heading(u8),
    /// Body paragraph ("Normal"; "No Spacing" in a cell).
    Para,
    /// Body paragraph with its own alignment (`w:jc`).
    Aligned(ParaAlign),
    /// A picture's paragraph: printed size in hundredths of a point.
    Image { width: u32, height: u32 },
    /// Paragraph in a quote ("Quote").
    Quote,
    /// A list item's numbered or bulleted paragraph ("List Paragraph"); `depth`
    /// is the Word list level, 0..=8.
    Item { depth: u8, mark: Mark },
    /// One line of a code block ("Code").
    Code,
    /// Horizontal rule (an empty paragraph with a bottom border).
    Rule,
    /// A table; its cells follow as [`Kind::Cell`] lines, row by row (a
    /// merged cell once, at its top-left place).
    Table { rows: u32, cols: u32, header: bool },
    /// A table cell ("No Spacing"); `align` is `None` for left; `rows` and
    /// `cols` are how many grid places it covers. A cell holding one
    /// paragraph carries its runs; any other cell has no runs and its
    /// paragraphs and tables follow as lines of their own.
    Cell { row: u32, col: u32, header: bool, align: Align, rows: u32, cols: u32 },
}

/// Number or bullet of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// `list`: the n-th numbered list of the document (from 1); `start` its first
    /// number; `format` and `text` Word's `w:numFmt` and `w:lvlText`.
    Number {
        list: u32,
        start: u32,
        format: String,
        text: String,
    },
    Bullet(String),
}

/// A run of text with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    /// Latin (`w:ascii`) and East Asian (`w:eastAsia`) font.
    pub font: String,
    pub east_font: String,
    /// Size in half-points.
    pub size: u32,
    /// `w:color` (`auto` when none).
    pub color: String,
    /// Run shading fill, if any.
    pub shade: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub sup: bool,
    pub sub: bool,
    /// Hyperlink: `#name` for a bookmark, else the relationship target.
    pub link: Option<String>,
}

/// One line of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// Starts a new page.
    pub page_break: bool,
    /// Effective left indent in twips (for a numbered or bulleted item, where the
    /// text starts; for a table, its indent).
    pub left: u32,
    pub runs: Vec<Run>,
}

/// Canonical runs: characters XML cannot carry dropped, empty runs dropped, a
/// line break takes the look of the character before it (or after it), and
/// neighbours with the same look merged.
pub fn normalize_runs(runs: Vec<Run>) -> Vec<Run> {
    let mut chars: Vec<(char, Run)> = Vec::new();
    for r in runs {
        for c in r.text.chars().filter(|&c| keep_char(c)) {
            chars.push((c, Run { text: String::new(), ..r.clone() }));
        }
    }
    for i in 0..chars.len() {
        if chars[i].0 == '\n' {
            if i > 0 {
                chars[i].1 = chars[i - 1].1.clone();
            } else if let Some(j) = (1..chars.len()).find(|&j| chars[j].0 != '\n') {
                chars[i].1 = chars[j].1.clone();
            }
        }
    }
    let mut out: Vec<Run> = Vec::new();
    for (c, look) in chars {
        match out.last_mut() {
            Some(last) if Run { text: String::new(), ..last.clone() } == look => last.text.push(c),
            _ => {
                let mut r = look;
                r.text.push(c);
                out.push(r);
            }
        }
    }
    out
}

/// A font name as written to an attribute: characters XML cannot carry dropped.
fn font_name(s: &str) -> String {
    s.chars().filter(|&c| keep_char(c)).collect()
}

/// Pending work of the walk.
enum Task<'b> {
    Block(&'b Block, Ctx),
    /// A list item at a Word level, with its mark, in its list's context.
    Item(&'b crate::model::ListItem, u8, Mark, Ctx),
}

#[derive(Clone, Copy)]
struct Ctx {
    left: u32,
    quote: bool,
    depth: u8,
    /// Width of the enclosing cell (twips), 0 in the body.
    cell: u32,
}

/// The look a paragraph gives its runs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Body,
    Heading(u8),
    Quote,
    Code,
    HeaderCell,
}

struct Out<'a> {
    opts: &'a Options,
    lines: Vec<Line>,
    page_break: bool,
    last_table: bool,
    numbered_lists: u32,
    headings: HeadingLevels,
    table_depth: u32,
}

/// The outline `doc` should produce with `opts`.
pub fn outline(doc: &Doc, opts: &Options) -> Vec<Line> {
    let mut o = Out {
        opts,
        lines: Vec::new(),
        page_break: false,
        last_table: false,
        numbered_lists: 0,
        headings: HeadingLevels::default(),
        table_depth: 0,
    };
    o.blocks(&doc.blocks, Ctx { left: 0, quote: false, depth: 0, cell: 0 });
    if o.lines.is_empty() || o.page_break || o.last_table {
        o.push(Kind::Para, 0, Vec::new());
    }
    o.lines
}

/// Word number format and level text of list level `k`.
fn number_format(numbers: ListNumbers, k: u8) -> (String, String) {
    let (f, t) = match numbers {
        ListNumbers::Arabic => ("decimal", ""),
        ListNumbers::Korean => match k {
            0 => ("decimal", "%1."),
            1 => ("ganada", "%2."),
            2 => ("decimal", "%3)"),
            3 => ("ganada", "%4)"),
            4 => ("decimal", "(%5)"),
            5 => ("ganada", "(%6)"),
            6 => ("decimalEnclosedCircle", "%7"),
            7 => ("chosung", "%8."),
            _ => ("decimal", "%9."),
        },
    };
    let mut text = String::from(t);
    if text.is_empty() {
        text.push('%');
        text.push(char::from(b'1' + k));
        text.push('.');
    }
    (String::from(f), text)
}

impl Out<'_> {
    fn max_left(&self) -> u32 {
        self.opts.page.text_width() * 2 / 3
    }

    fn push(&mut self, kind: Kind, left: u32, runs: Vec<Run>) {
        let pb = !matches!(kind, Kind::Cell { .. }) && core::mem::take(&mut self.page_break);
        self.last_table = matches!(kind, Kind::Table { .. } | Kind::Cell { .. });
        self.lines.push(Line { kind, page_break: pb, left, runs: normalize_runs(runs) });
    }

    fn base(&self, look: Look) -> Run {
        let f = &self.opts.fonts;
        let (font, east, size) = match look {
            Look::Heading(l) => (&f.heading, &f.heading, self.opts.heading_size(l)),
            Look::Code => (&f.code, &f.code_hangul, self.opts.code_size()),
            _ => (&f.body, &f.body, self.opts.body_size),
        };
        Run {
            text: String::new(),
            font: font_name(font),
            east_font: font_name(east),
            size,
            color: String::from(if look == Look::Quote { "595959" } else { "auto" }),
            shade: None,
            bold: matches!(look, Look::Heading(_) | Look::HeaderCell),
            italic: false,
            underline: false,
            strike: false,
            sup: false,
            sub: false,
            link: None,
        }
    }

    fn styled(&self, text: &str, look: Look, s: &Style, link: &Target) -> Run {
        let mut r = self.base(look);
        r.text = String::from(text);
        if s.code {
            r.font = font_name(&self.opts.fonts.code);
            r.east_font = font_name(&self.opts.fonts.code_hangul);
            r.shade = Some(String::from("F2F2F2"));
        }
        r.bold |= s.bold;
        r.italic = s.italic;
        r.strike = s.strike;
        r.underline = s.underline;
        r.sup = s.superscript;
        r.sub = s.subscript && !s.superscript;
        let font = font_name(&s.font);
        if !font.is_empty() {
            r.font = font.clone();
            r.east_font = font;
        }
        if s.size > 0 {
            r.size = half_points(s.size);
        }
        match link {
            Target::None => {}
            Target::Anchor(a) => {
                let mut l = String::from("#");
                l.push_str(a);
                r.link = Some(l);
            }
            Target::External(u) => r.link = Some(u.clone()),
        }
        if r.link.is_some() {
            r.color = String::from("0563C1");
            r.underline = true;
        }
        r
    }

    fn inlines(&self, inl: &[Inline], look: Look) -> Vec<Run> {
        let mut runs = Vec::new();
        let mut i = 0;
        while i < inl.len() {
            let link = match &inl[i] {
                Inline::Text { style, .. } => style.link.clone(),
                Inline::Break => None,
            };
            let mut j = i + 1;
            while j < inl.len() {
                let l = match &inl[j] {
                    Inline::Text { style, .. } => style.link.clone(),
                    Inline::Break => link.clone(),
                };
                if l != link {
                    break;
                }
                j += 1;
            }
            let target = link.as_deref().map_or(Target::None, link_target);
            for x in &inl[i..j] {
                match x {
                    Inline::Text { text, style } => runs.push(self.styled(text, look, style, &target)),
                    Inline::Break => runs.push(self.styled("\n", look, &Style::default(), &target)),
                }
            }
            if let Some(url) = &link {
                if self.opts.link_urls {
                    if let Some(sfx) = link_suffix(&plain(&inl[i..j]), url) {
                        runs.push(self.styled(&sfx, look, &Style::default(), &Target::None));
                    }
                }
            }
            i = j;
        }
        runs
    }

    /// Walk `blocks` from a to-do list (pushed in reverse, popped in document
    /// order), so nesting depth never grows the call stack.
    fn blocks<'b>(&mut self, blocks: &'b [Block], ctx: Ctx) {
        let mut todo: Vec<Task<'b>> = blocks.iter().rev().map(|b| Task::Block(b, ctx)).collect();
        while let Some(t) = todo.pop() {
            match t {
                Task::Block(Block::Quote(inner), ctx) => {
                    let c = Ctx { left: ctx.left.saturating_add(STEP), quote: true, depth: ctx.depth, cell: ctx.cell };
                    todo.extend(inner.iter().rev().map(|b| Task::Block(b, c)));
                }
                Task::Block(Block::List(l), ctx) => {
                    if l.items.is_empty() {
                        continue;
                    }
                    let depth = ctx.depth.min(8);
                    let mark = if l.ordered {
                        self.numbered_lists += 1;
                        let (format, text) = number_format(self.opts.list_numbers, depth);
                        Mark::Number { list: self.numbered_lists, start: l.start.min(32767), format, text }
                    } else {
                        Mark::Bullet(String::from(["•", "◦", "▪"][depth as usize % 3]))
                    };
                    todo.extend(l.items.iter().rev().map(|it| Task::Item(it, depth, mark.clone(), ctx)));
                }
                Task::Block(b, ctx) => self.block(b, ctx),
                Task::Item(item, depth, mark, ctx) => {
                    let (first, rest): (&[Inline], &[Block]) = match item.blocks.first() {
                        Some(Block::Paragraph(inl)) => (inl, &item.blocks[1..]),
                        _ => (&[], &item.blocks[..]),
                    };
                    let mut runs = Vec::new();
                    if let Some(done) = item.checked {
                        let mut r = self.base(Look::Body);
                        r.text.push_str(if done { TASK_DONE } else { TASK_OPEN });
                        runs.push(r);
                    }
                    runs.extend(self.inlines(first, Look::Body));
                    let left = ctx.left.min(self.max_left());
                    self.push(Kind::Item { depth, mark }, left + STEP, runs);
                    let inner = Ctx {
                        left: ctx.left.saturating_add(STEP),
                        quote: ctx.quote,
                        depth: ctx.depth.saturating_add(1),
                        cell: ctx.cell,
                    };
                    todo.extend(rest.iter().rev().map(|b| Task::Block(b, inner)));
                }
            }
        }
    }

    fn block(&mut self, b: &Block, ctx: Ctx) {
        let left = ctx.left.min(self.max_left());
        match b {
            Block::Heading { level, content } => {
                let mut level = (*level).clamp(1, 6);
                if self.opts.heading_numbers {
                    level = self.headings.next(level);
                }
                let runs = self.inlines(content, Look::Heading(level));
                self.push(Kind::Heading(level), left, runs);
            }
            Block::Paragraph(content) => {
                let look = if ctx.quote { Look::Quote } else { Look::Body };
                let runs = self.inlines(content, look);
                self.push(if ctx.quote { Kind::Quote } else { Kind::Para }, left, runs);
            }
            Block::Aligned { align, content } => {
                let look = if ctx.quote { Look::Quote } else { Look::Body };
                let runs = self.inlines(content, look);
                // a quote keeps its style (the alignment is not in the outline)
                self.push(if ctx.quote { Kind::Quote } else { Kind::Aligned(*align) }, left, runs);
            }
            Block::Image(im) => {
                if Format::sniff(&im.data).is_none() {
                    let look = if ctx.quote { Look::Quote } else { Look::Body };
                    let text = if im.alt.trim().is_empty() { NO_PICTURE } else { im.alt.as_str() };
                    let runs = self.inlines(&[Inline::text(text)], look);
                    self.push(if ctx.quote { Kind::Quote } else { Kind::Para }, left, runs);
                } else {
                    let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
                    let room = room.saturating_sub(left).max(567);
                    let (width, height) = printed_size(&im.data, im.width, im.height, room.saturating_mul(5));
                    self.push(Kind::Image { width, height }, left, Vec::new());
                }
            }
            Block::Table(t) => self.table(t, ctx),
            // walked by `blocks`
            Block::List(_) | Block::Quote(_) => {}
            Block::Code { text, .. } => {
                for line in code_lines(text) {
                    let mut r = self.base(Look::Code);
                    r.text = line;
                    self.push(Kind::Code, left, alloc::vec![r]);
                }
            }
            Block::Rule => self.push(Kind::Rule, left, Vec::new()),
            Block::PageBreak => self.page_break |= ctx.cell == 0,
        }
    }

    fn table(&mut self, t: &crate::model::Table, ctx: Ctx) {
        let left = ctx.left.min(self.max_left());
        let cols = table_cols(t);
        let nrows = t.rows.len() + usize::from(t.header.is_some());
        if cols == 0 || nrows == 0 {
            return;
        }
        if self.table_depth >= MAX_TABLE_DEPTH {
            let empty: Vec<Inline> = Vec::new();
            for (ri, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
                let mut content: Vec<Inline> = Vec::new();
                for ci in 0..cols {
                    if ci > 0 {
                        content.push(Inline::text("\t"));
                    }
                    match block_cell(t, ri, ci) {
                        Some(b) => content.push(Inline::text(&blocks_plain(b))),
                        None => content.extend(row.get(ci).unwrap_or(&empty).iter().cloned()),
                    }
                }
                self.block(&Block::Paragraph(content), ctx);
            }
            return;
        }
        if self.last_table {
            self.push(Kind::Para, 0, Vec::new());
        }
        self.push(Kind::Table { rows: nrows as u32, cols: cols as u32, header: t.header.is_some() }, left, Vec::new());
        let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
        let avail = room.saturating_sub(left).max(cols as u32 * 600);
        let widths = column_widths(t, cols, avail);
        let g = grid(t, nrows, cols);
        let empty: Vec<Inline> = Vec::new();
        let rows = t.header.iter().map(|h| (true, h)).chain(t.rows.iter().map(|r| (false, r)));
        self.table_depth += 1;
        for (ri, (head, row)) in rows.enumerate() {
            for ci in 0..cols {
                let Slot::Cell { rows: span_rows, cols: span_cols } = g[ri][ci] else { continue };
                let align = match t.align.get(ci).copied().unwrap_or_default() {
                    Align::Left | Align::None => Align::None,
                    a => a,
                };
                let kind = |align| Kind::Cell {
                    row: ri as u32,
                    col: ci as u32,
                    header: head,
                    align,
                    rows: span_rows,
                    cols: span_cols,
                };
                match block_cell(t, ri, ci) {
                    None => {
                        let runs = self.inlines(row.get(ci).unwrap_or(&empty), if head { Look::HeaderCell } else { Look::Body });
                        self.push(kind(align), 0, runs);
                    }
                    Some(blocks) => {
                        let w: u32 = widths[ci..ci + span_cols as usize].iter().sum();
                        let inner = Ctx { left: 0, quote: false, depth: 0, cell: w.saturating_sub(2 * CELL_MARGIN).max(300) };
                        let at = self.lines.len();
                        self.last_table = false;
                        self.blocks(blocks, inner);
                        if self.last_table || self.lines.len() == at {
                            self.push(Kind::Para, 0, Vec::new());
                        }
                        // a cell of one paragraph reads back as a cell with runs
                        let single = self.lines.len() == at + 1
                            && !matches!(self.lines[at].kind, Kind::Table { .. } | Kind::Cell { .. } | Kind::Image { .. });
                        if single {
                            let l = self.lines.pop().unwrap_or(Line { kind: Kind::Para, page_break: false, left: 0, runs: Vec::new() });
                            let a = match l.kind {
                                Kind::Aligned(ParaAlign::Left) => Align::Left,
                                Kind::Aligned(ParaAlign::Center) => Align::Center,
                                Kind::Aligned(ParaAlign::Right) => Align::Right,
                                _ => Align::None,
                            };
                            self.lines.push(Line { kind: kind(a), page_break: false, left: l.left, runs: l.runs });
                        } else {
                            let line = Line { kind: kind(Align::None), page_break: false, left: 0, runs: Vec::new() };
                            self.lines.insert(at, line);
                        }
                        self.last_table = true;
                    }
                }
            }
        }
        self.table_depth -= 1;
        self.last_table = true;
    }
}
