//! A flat outline of what a document should look like once written: one line
//! per Hangul paragraph (or table / table cell) with its kind and its runs.
//! [`outline`] computes it from the model; [`crate::readback::read`]
//! computes it from written parts. The gate compares the two.

use crate::header::face;
use crate::model::{Align, Block, Doc, Inline, Style};
use crate::options::Options;
use crate::section::{
    BLACK, BULLETS, CODE_SHADE, LINK_BLUE, TASK_DONE, TASK_OPEN, code_lines, link_suffix, link_target, plain,
    table_cols,
};
use crate::xml::keep_char;
use alloc::string::String;
use alloc::vec::Vec;

/// What a line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Outline style "개요 N".
    Heading(u8),
    /// Body paragraph ("본문").
    Para,
    /// Paragraph inside a quote ("인용").
    Quote,
    /// A list item's numbered or bulleted paragraph; `depth` from 0.
    Item { depth: u8, mark: Mark },
    /// One line of a code block ("코드").
    Code,
    /// Horizontal rule.
    Rule,
    /// A table; its cells follow as [`Kind::Cell`] lines, row by row.
    Table { rows: u32, cols: u32, header: bool },
    /// A table cell.
    Cell { row: u32, col: u32, header: bool, align: Align },
}

/// Number or bullet of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// `list`: the n-th numbered list of the document (from 1); `start` its first number.
    Number {
        list: u32,
        start: u32,
    },
    Bullet(char),
}

/// A run of text with one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    /// Latin and Hangul font faces.
    pub font: String,
    pub hangul_font: String,
    /// Height, 1/100 pt.
    pub size: u32,
    pub color: u32,
    pub shade: Option<u32>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub sup: bool,
    pub sub: bool,
    /// Hyperlink target.
    pub link: Option<String>,
}

/// One line of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    pub page_break: bool,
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

#[derive(Clone, Copy)]
enum Font {
    Body,
    Heading,
    Code,
}

struct Ctx {
    quote: bool,
    depth: u8,
}

struct Out<'a> {
    opts: &'a Options,
    lines: Vec<Line>,
    page_break: bool,
    lists: u32,
    open_headings: Vec<u8>,
}

/// The outline `doc` should produce with `opts`.
pub fn outline(doc: &Doc, opts: &Options) -> Vec<Line> {
    let mut o = Out { opts, lines: Vec::new(), page_break: false, lists: 0, open_headings: Vec::new() };
    o.blocks(&doc.blocks, &Ctx { quote: false, depth: 0 });
    if o.lines.is_empty() || o.page_break {
        o.push(Kind::Para, Vec::new());
    }
    o.lines
}

impl Out<'_> {
    fn push(&mut self, kind: Kind, runs: Vec<Run>) {
        let pb = !matches!(kind, Kind::Cell { .. }) && core::mem::take(&mut self.page_break);
        self.lines.push(Line { kind, page_break: pb, runs: normalize_runs(runs) });
    }

    fn run(&self, text: &str, font: Font, size: u32) -> Run {
        let f = &self.opts.fonts;
        let (font, hangul_font) = match font {
            Font::Body => (face(&f.body), face(&f.body)),
            Font::Heading => (face(&f.heading), face(&f.heading)),
            Font::Code => (face(&f.code), face(&f.code_hangul)),
        };
        Run {
            text: String::from(text),
            font,
            hangul_font,
            size,
            color: BLACK,
            shade: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            sup: false,
            sub: false,
            link: None,
        }
    }

    fn styled(&self, text: &str, font: Font, size: u32, s: &Style, bold: bool) -> Run {
        let code = s.code;
        let mut r = self.run(text, if code { Font::Code } else { font }, size);
        r.bold = bold || s.bold;
        r.italic = s.italic;
        r.underline = s.underline;
        r.strike = s.strike;
        r.sup = s.superscript;
        r.sub = s.subscript && !s.superscript;
        if code {
            r.shade = Some(CODE_SHADE);
        }
        r
    }

    fn inlines(&self, inl: &[Inline], font: Font, size: u32, bold: bool) -> Vec<Run> {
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
            let target = link.as_deref().map(link_target);
            for x in &inl[i..j] {
                let mut r = match x {
                    Inline::Text { text, style } => self.styled(text, font, size, style, bold),
                    Inline::Break => {
                        let mut r = self.run("\n", font, size);
                        r.bold = bold;
                        r
                    }
                };
                if let Some(t) = &target {
                    r.color = LINK_BLUE;
                    r.underline = true;
                    r.link = Some(t.clone());
                }
                runs.push(r);
            }
            if let Some(t) = &target
                && self.opts.link_urls
                && let Some(sfx) = link_suffix(&plain(&inl[i..j]), t)
            {
                let mut r = self.run(&sfx, font, size);
                r.bold = bold;
                runs.push(r);
            }
            i = j;
        }
        runs
    }

    fn blocks(&mut self, blocks: &[Block], ctx: &Ctx) {
        for b in blocks {
            self.block(b, ctx);
        }
    }

    fn block(&mut self, b: &Block, ctx: &Ctx) {
        let body = self.opts.body_size;
        match b {
            Block::Heading { level, content } => {
                let mut level = (*level).clamp(1, 6);
                if self.opts.heading_numbers {
                    let keep = self.open_headings.iter().take_while(|&&l| l < level).count();
                    self.open_headings.truncate(keep);
                    self.open_headings.push(level);
                    level = self.open_headings.len() as u8;
                }
                let runs = self.inlines(content, Font::Heading, self.opts.heading_size(level), true);
                self.push(Kind::Heading(level), runs);
            }
            Block::Paragraph(content) => {
                let runs = self.inlines(content, Font::Body, body, false);
                self.push(if ctx.quote { Kind::Quote } else { Kind::Para }, runs);
            }
            Block::List(l) => {
                if l.items.is_empty() {
                    return;
                }
                let depth = ctx.depth.min(9);
                let list = if l.ordered {
                    self.lists += 1;
                    self.lists
                } else {
                    0
                };
                for item in &l.items {
                    let mark = if l.ordered {
                        Mark::Number { list, start: l.start.max(1) }
                    } else {
                        Mark::Bullet(match item.checked {
                            Some(true) => TASK_DONE,
                            Some(false) => TASK_OPEN,
                            None => BULLETS[depth as usize % BULLETS.len()],
                        })
                    };
                    let (first, rest): (&[Inline], &[Block]) = match item.blocks.first() {
                        Some(Block::Paragraph(inl)) => (inl, &item.blocks[1..]),
                        _ => (&[], &item.blocks[..]),
                    };
                    let runs = self.inlines(first, Font::Body, body, false);
                    self.push(Kind::Item { depth, mark }, runs);
                    self.blocks(rest, &Ctx { quote: ctx.quote, depth: depth + 1 });
                }
            }
            Block::Table(t) => {
                let cols = table_cols(t);
                let rows = t.rows.len() + usize::from(t.header.is_some());
                if cols == 0 || rows == 0 {
                    return;
                }
                self.push(Kind::Table { rows: rows as u32, cols: cols as u32, header: t.header.is_some() }, Vec::new());
                let all = t.header.iter().map(|h| (true, h)).chain(t.rows.iter().map(|r| (false, r)));
                for (r, (head, row)) in all.enumerate() {
                    for c in 0..cols {
                        let align = match t.align.get(c).copied().unwrap_or_default() {
                            Align::None => Align::Left,
                            a => a,
                        };
                        let runs = match row.get(c) {
                            Some(cell) => self.inlines(cell, Font::Body, body, head),
                            None => Vec::new(),
                        };
                        self.push(Kind::Cell { row: r as u32, col: c as u32, header: head, align }, runs);
                    }
                }
            }
            Block::Quote(inner) => self.blocks(inner, &Ctx { quote: true, depth: ctx.depth }),
            Block::Code { text, .. } => {
                for line in code_lines(text) {
                    let r = self.run(&line, Font::Code, body * 9 / 10);
                    self.push(Kind::Code, alloc::vec![r]);
                }
            }
            Block::Rule => self.push(Kind::Rule, Vec::new()),
            Block::PageBreak => self.page_break = true,
        }
    }
}
