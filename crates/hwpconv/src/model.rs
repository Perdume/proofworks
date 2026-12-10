//! A read `.hwp` document ([`hwp5read::Document`]) as the writers' document
//! model: `docxwrite`'s, copied into `hwpxwrite`'s (the same types) by
//! [`to_hwpx`].
//!
//! What goes where:
//! - a paragraph → a paragraph with its alignment (양쪽, 왼쪽, 가운데, 오른쪽,
//!   배분; 나눔 as 배분), its number or bullet as text in front, its runs with
//!   bold, italic, underline, strikeout, super/subscript, size and font;
//! - a table → a table with its merged cells and every cell's own paragraphs
//!   (nested tables and pictures included), its caption above or below;
//! - a picture → the picture's bytes from `BinData`, at the size it has in the
//!   document; a picture the file does not hold (linked) or in a format the
//!   writers do not take → its description as text;
//! - a footnote or endnote → a 9 pt paragraph "1) …" after the paragraph that
//!   refers to it; a header or footer → its paragraphs where its control sits;
//!   text boxes are already paragraphs in reading order (hwp5read).

use crate::Pictures;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use docxwrite::{Block, BlockCell, Cell, Doc, Image, Inline, ParaAlign, Span, Style, Table};
use hwp5read as h;

/// Size of note paragraphs, hundredths of a point.
pub const NOTE_SIZE: u32 = 900;

/// What the conversion moved, for the report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Paragraphs written (in cells, notes, headers and footers too).
    pub paragraphs: usize,
    pub tables: usize,
    pub cells: usize,
    /// Cells covering more than one place.
    pub merged: usize,
    /// Pictures written with their bytes.
    pub pictures: usize,
    /// Pictures written as their description (not in the file, or not a
    /// picture format the writers take).
    pub pictures_as_text: usize,
    pub notes: usize,
    pub headers_footers: usize,
    /// Tables whose cells did not fit their grid, written as text rows.
    pub tables_as_rows: usize,
}

struct Conv<'a> {
    pics: &'a Pictures,
    t: Tally,
}

/// The document model of `doc`, titled `title`.
pub fn build(doc: &h::Document, pics: &Pictures, title: &str) -> (Doc, Tally) {
    let mut c = Conv {
        pics,
        t: Tally::default(),
    };
    let mut blocks = Vec::new();
    c.blocks(&doc.blocks, &mut blocks);
    (
        Doc {
            title: String::from(title),
            blocks,
        },
        c.t,
    )
}

fn align(a: h::Align) -> ParaAlign {
    match a {
        h::Align::Justify => ParaAlign::Justify,
        h::Align::Left => ParaAlign::Left,
        h::Align::Right => ParaAlign::Right,
        h::Align::Center => ParaAlign::Center,
        h::Align::Distribute | h::Align::Divide => ParaAlign::Distribute,
    }
}

/// The writers' look of a run.
pub fn style(r: &h::Run) -> Style {
    Style {
        bold: r.bold,
        italic: r.italic,
        underline: r.underline,
        strike: r.strike,
        superscript: r.superscript,
        subscript: r.subscript && !r.superscript,
        size: r.size,
        font: r.font.clone(),
        ..Style::default()
    }
}

/// The inline content of a paragraph: its number or bullet (in the look of
/// its first run) and a space, then its runs.
pub fn content(p: &h::Para) -> Vec<Inline> {
    let mut out = Vec::new();
    if !p.list_label.is_empty() {
        let st = p.runs.first().map(style).unwrap_or_default();
        out.push(Inline::Text {
            text: format!("{} ", p.list_label),
            style: st,
        });
    }
    if p.runs.is_empty() {
        if !p.text.is_empty() {
            out.push(Inline::text(&p.text));
        }
    } else {
        for r in &p.runs {
            if !r.text.is_empty() {
                out.push(Inline::Text {
                    text: r.text.clone(),
                    style: style(r),
                });
            }
        }
    }
    out
}

impl Conv<'_> {
    fn blocks(&mut self, src: &[h::Block], out: &mut Vec<Block>) {
        for b in src {
            match b {
                h::Block::Para(p) => {
                    self.t.paragraphs += 1;
                    out.push(Block::Aligned {
                        align: align(p.align),
                        content: content(p),
                    });
                }
                h::Block::Table(t) => self.table(t, out),
                h::Block::Image(im) => out.push(self.image(im)),
                h::Block::Note(n) => {
                    self.t.notes += 1;
                    self.t.paragraphs += 1;
                    let st = Style {
                        size: NOTE_SIZE,
                        ..Style::default()
                    };
                    let mut text = n.label.clone();
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&n.text);
                    out.push(Block::Aligned {
                        align: ParaAlign::Justify,
                        content: alloc::vec![Inline::Text { text, style: st }],
                    });
                }
                h::Block::HeaderFooter(hf) => {
                    self.t.headers_footers += 1;
                    self.blocks(&hf.blocks, out);
                }
            }
        }
    }

    fn image(&mut self, im: &h::Image) -> Block {
        let found = if im.linked {
            None
        } else {
            self.pics.get(im.bin_id)
        };
        match found {
            Some(p) if p.format.is_some() => {
                self.t.pictures += 1;
                Block::Image(Image {
                    data: p.data.clone(),
                    width: im.width,
                    height: im.height,
                    alt: im.alt.clone(),
                })
            }
            _ => {
                self.t.pictures_as_text += 1;
                let alt = if !im.alt.trim().is_empty() {
                    format!("[그림: {}]", im.alt.trim())
                } else if !im.name.is_empty() {
                    format!("[그림: {}]", im.name)
                } else {
                    String::from("[그림]")
                };
                // no picture data: the writers put the description in its place
                Block::Image(Image {
                    data: Vec::new(),
                    width: im.width,
                    height: im.height,
                    alt,
                })
            }
        }
    }

    fn table(&mut self, t: &h::Table, out: &mut Vec<Block>) {
        let before = matches!(t.caption_side, h::Side::Top | h::Side::Left);
        if before {
            self.blocks(&t.caption, out);
        }
        let nrows = t.rows.len();
        let ncols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
        if nrows > 0 && ncols > 0 {
            self.t.tables += 1;
            let fits = t
                .cells
                .iter()
                .all(|c| (c.row as usize) < nrows && (c.col as usize) < ncols);
            let mut tb = Table::default();
            if fits {
                tb.rows = (0..nrows)
                    .map(|_| (0..ncols).map(|_| Cell::new()).collect())
                    .collect();
                for c in &t.cells {
                    self.t.cells += 1;
                    let (rows, cols) = (u32::from(c.row_span.max(1)), u32::from(c.col_span.max(1)));
                    if rows > 1 || cols > 1 {
                        self.t.merged += 1;
                        tb.spans.push(Span {
                            row: c.row.into(),
                            col: c.col.into(),
                            rows,
                            cols,
                        });
                    }
                    let mut blocks = Vec::new();
                    self.blocks(&c.blocks, &mut blocks);
                    tb.cells.push(BlockCell {
                        row: c.row.into(),
                        col: c.col.into(),
                        blocks,
                    });
                }
            } else {
                // hwp5read gave up on the grid (damaged spans): one row per cell
                self.t.tables_as_rows += 1;
                self.t.cells += t.rows.iter().map(Vec::len).sum::<usize>();
                tb.rows = t
                    .rows
                    .iter()
                    .map(|r| r.iter().map(|s| text_cell(s)).collect())
                    .collect();
            }
            out.push(Block::Table(tb));
        }
        if !before {
            self.blocks(&t.caption, out);
        }
    }
}

/// Plain text as cell content, line breaks kept.
fn text_cell(s: &str) -> Cell {
    let mut c = Cell::new();
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            c.push(Inline::Break);
        }
        if !line.is_empty() {
            c.push(Inline::text(line));
        }
    }
    c
}

/// The same document in `hwpxwrite`'s types.
pub fn to_hwpx(doc: &Doc) -> hwpxwrite::Doc {
    hwpxwrite::Doc {
        title: doc.title.clone(),
        blocks: doc.blocks.iter().map(hblock).collect(),
    }
}

fn hblock(b: &Block) -> hwpxwrite::Block {
    use hwpxwrite::Block as H;
    match b {
        Block::Heading { level, content } => H::Heading {
            level: *level,
            content: hinlines(content),
        },
        Block::Paragraph(c) => H::Paragraph(hinlines(c)),
        Block::Aligned { align, content } => H::Aligned {
            align: halign(*align),
            content: hinlines(content),
        },
        Block::List(l) => H::List(hwpxwrite::List {
            ordered: l.ordered,
            start: l.start,
            items: l
                .items
                .iter()
                .map(|i| hwpxwrite::ListItem {
                    checked: i.checked,
                    blocks: i.blocks.iter().map(hblock).collect(),
                })
                .collect(),
        }),
        Block::Table(t) => H::Table(hwpxwrite::Table {
            align: t.align.iter().map(|a| hcol(*a)).collect(),
            header: t
                .header
                .as_ref()
                .map(|h| h.iter().map(|c| hinlines(c)).collect()),
            rows: t
                .rows
                .iter()
                .map(|r| r.iter().map(|c| hinlines(c)).collect())
                .collect(),
            spans: t
                .spans
                .iter()
                .map(|s| hwpxwrite::Span {
                    row: s.row,
                    col: s.col,
                    rows: s.rows,
                    cols: s.cols,
                })
                .collect(),
            cells: t
                .cells
                .iter()
                .map(|c| hwpxwrite::BlockCell {
                    row: c.row,
                    col: c.col,
                    blocks: c.blocks.iter().map(hblock).collect(),
                })
                .collect(),
        }),
        Block::Quote(bs) => H::Quote(bs.iter().map(hblock).collect()),
        Block::Code { lang, text } => H::Code {
            lang: lang.clone(),
            text: text.clone(),
        },
        Block::Rule => H::Rule,
        Block::PageBreak => H::PageBreak,
        Block::Image(im) => H::Image(hwpxwrite::Image {
            data: im.data.clone(),
            width: im.width,
            height: im.height,
            alt: im.alt.clone(),
        }),
    }
}

fn halign(a: ParaAlign) -> hwpxwrite::ParaAlign {
    use hwpxwrite::ParaAlign as H;
    match a {
        ParaAlign::Left => H::Left,
        ParaAlign::Center => H::Center,
        ParaAlign::Right => H::Right,
        ParaAlign::Justify => H::Justify,
        ParaAlign::Distribute => H::Distribute,
    }
}

fn hcol(a: docxwrite::Align) -> hwpxwrite::Align {
    match a {
        docxwrite::Align::None => hwpxwrite::Align::None,
        docxwrite::Align::Left => hwpxwrite::Align::Left,
        docxwrite::Align::Center => hwpxwrite::Align::Center,
        docxwrite::Align::Right => hwpxwrite::Align::Right,
    }
}

fn hinlines(v: &[Inline]) -> Vec<hwpxwrite::Inline> {
    v.iter()
        .map(|i| match i {
            Inline::Text { text, style } => hwpxwrite::Inline::Text {
                text: text.clone(),
                style: hwpxwrite::Style {
                    bold: style.bold,
                    italic: style.italic,
                    underline: style.underline,
                    strike: style.strike,
                    code: style.code,
                    superscript: style.superscript,
                    subscript: style.subscript,
                    link: style.link.clone(),
                    size: style.size,
                    font: style.font.clone(),
                },
            },
            Inline::Break => hwpxwrite::Inline::Break,
        })
        .collect()
}
