//! The document model. It is `docxwrite`'s (`hwpxwrite` defines the same types
//! with the same JSON; [`to_hwpx`] copies a document across), plus the small
//! helpers the readers share.

pub use docxwrite::{Align, Block, Cell, Doc, Inline, List, ListItem, Style, Table};

use alloc::string::String;
use alloc::vec::Vec;

/// Append text with a style, merged into the previous run when the style is
/// the same; empty text is dropped.
pub fn push_text(out: &mut Vec<Inline>, text: String, style: Style) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text { text: t, style: s }) = out.last_mut() {
        if *s == style {
            t.push_str(&text);
            return;
        }
    }
    out.push(Inline::Text { text, style });
}

/// Drop leading and trailing white space (and line breaks) of a paragraph.
pub fn trim_inlines(v: &mut Vec<Inline>) {
    while matches!(v.first(), Some(Inline::Break)) {
        v.remove(0);
    }
    while matches!(v.last(), Some(Inline::Break)) {
        v.pop();
    }
    if let Some(Inline::Text { text, style }) = v.first_mut() {
        if !style.code {
            let t = text.trim_start_matches(is_space);
            if t.len() != text.len() {
                *text = String::from(t);
            }
        }
    }
    if let Some(Inline::Text { text, style }) = v.last_mut() {
        if !style.code {
            let t = text.trim_end_matches(is_space);
            if t.len() != text.len() {
                *text = String::from(t);
            }
        }
    }
    v.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
}

/// ASCII white space (what HTML and Markdown collapse; not U+00A0 or U+3000).
pub fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// The plain text of inline content (line breaks as spaces).
pub fn plain(v: &[Inline]) -> String {
    let mut s = String::new();
    for i in v {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Break => s.push(' '),
        }
    }
    s
}

/// The same document in `hwpxwrite`'s types.
pub fn to_hwpx(doc: &Doc) -> hwpxwrite::Doc {
    hwpxwrite::Doc {
        title: doc.title.clone(),
        blocks: doc.blocks.iter().map(block).collect(),
    }
}

fn block(b: &Block) -> hwpxwrite::Block {
    use hwpxwrite::Block as H;
    match b {
        Block::Heading { level, content } => H::Heading {
            level: *level,
            content: inlines(content),
        },
        Block::Paragraph(c) => H::Paragraph(inlines(c)),
        Block::List(l) => H::List(hwpxwrite::List {
            ordered: l.ordered,
            start: l.start,
            items: l
                .items
                .iter()
                .map(|i| hwpxwrite::ListItem {
                    checked: i.checked,
                    blocks: i.blocks.iter().map(block).collect(),
                })
                .collect(),
        }),
        Block::Table(t) => H::Table(hwpxwrite::Table {
            align: t.align.iter().map(|a| align(*a)).collect(),
            header: t
                .header
                .as_ref()
                .map(|h| h.iter().map(|c| inlines(c)).collect()),
            rows: t
                .rows
                .iter()
                .map(|r| r.iter().map(|c| inlines(c)).collect())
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
                    blocks: c.blocks.iter().map(block).collect(),
                })
                .collect(),
        }),
        Block::Quote(bs) => H::Quote(bs.iter().map(block).collect()),
        Block::Code { lang, text } => H::Code {
            lang: lang.clone(),
            text: text.clone(),
        },
        Block::Rule => H::Rule,
        Block::PageBreak => H::PageBreak,
        Block::Aligned { align, content } => H::Aligned {
            align: para_align(*align),
            content: inlines(content),
        },
        Block::Image(im) => H::Image(hwpxwrite::Image {
            data: im.data.clone(),
            width: im.width,
            height: im.height,
            alt: im.alt.clone(),
        }),
    }
}

fn para_align(a: docxwrite::ParaAlign) -> hwpxwrite::ParaAlign {
    use docxwrite::ParaAlign as D;
    use hwpxwrite::ParaAlign as H;
    match a {
        D::Left => H::Left,
        D::Center => H::Center,
        D::Right => H::Right,
        D::Justify => H::Justify,
        D::Distribute => H::Distribute,
    }
}

fn align(a: Align) -> hwpxwrite::Align {
    match a {
        Align::None => hwpxwrite::Align::None,
        Align::Left => hwpxwrite::Align::Left,
        Align::Center => hwpxwrite::Align::Center,
        Align::Right => hwpxwrite::Align::Right,
    }
}

fn inlines(v: &[Inline]) -> Vec<hwpxwrite::Inline> {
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
