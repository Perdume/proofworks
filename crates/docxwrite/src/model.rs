//! The document model: what a Markdown answer, an HTML clipboard or a form holds,
//! in the shape the `mdparse` engine produces. `hwpxwrite` defines the same types
//! with the same JSON, so the `aidoc` bundle fills one model and copies it into
//! the other (engines do not depend on each other).

use alloc::string::String;
use alloc::vec::Vec;

/// A whole document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    /// Document title for the package metadata (`dc:title`); not printed.
    pub title: String,
    /// The body, in order.
    pub blocks: Vec<Block>,
}

/// A block of the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A heading, level 1..=6 (clamped). Written with Word's built-in styles
    /// "heading 1" to "heading 6" (shown as "제목 1" .. in Korean Word), so it is
    /// in the navigation pane and a generated table of contents. With
    /// [`crate::Options::heading_numbers`] the levels are written as an
    /// outline (see [`crate::text::HeadingLevels`]): siblings stay siblings and
    /// no level is skipped, so an answer made of `### A`, `### B`, `#### C` is
    /// numbered `1.`, `2.`, `가.`, not `가)` under an invisible `1.` (how a
    /// skipped level is numbered is not pinned down between applications).
    Heading { level: u8, content: Vec<Inline> },
    /// A paragraph.
    Paragraph(Vec<Inline>),
    /// A list. Items may hold any blocks, nested lists included.
    List(List),
    /// A table. Rows shorter than the column count are padded with empty cells.
    Table(Table),
    /// A block quote (built-in style "Quote": indented, with a bar on the left).
    Quote(Vec<Block>),
    /// A code block: monospace, one paragraph per line, in a shaded box.
    Code { lang: String, text: String },
    /// A horizontal rule.
    Rule,
    /// Start the next block on a new page.
    PageBreak,
    /// A paragraph with its own alignment ([`Block::Paragraph`] keeps the
    /// style's, left in Word). Written with `w:jc`.
    Aligned { align: ParaAlign, content: Vec<Inline> },
    /// A picture on a line of its own (an inline drawing in its own paragraph).
    Image(Image),
}

/// Paragraph alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ParaAlign {
    #[default]
    Left,
    Center,
    Right,
    /// Both edges (Word "both", Hangul 양쪽 정렬).
    Justify,
    /// Characters spread over the line (Word "distribute", Hangul 배분 정렬).
    Distribute,
}

impl ParaAlign {
    /// Lower-case name used in JSON (`left`, `center`, `right`, `justify`, `distribute`).
    pub fn name(self) -> &'static str {
        match self {
            ParaAlign::Left => "left",
            ParaAlign::Center => "center",
            ParaAlign::Right => "right",
            ParaAlign::Justify => "justify",
            ParaAlign::Distribute => "distribute",
        }
    }
    /// The alignment named by [`ParaAlign::name`].
    pub fn from_name(s: &str) -> Option<ParaAlign> {
        Some(match s {
            "left" => ParaAlign::Left,
            "center" => ParaAlign::Center,
            "right" => ParaAlign::Right,
            "justify" => ParaAlign::Justify,
            "distribute" => ParaAlign::Distribute,
            _ => return None,
        })
    }
}

/// A picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// The picture file: PNG, JPEG, GIF, BMP, EMF or WMF, told apart by its
    /// first bytes ([`crate::image::Format`]). Anything else is written as a
    /// paragraph holding `alt` (or `[그림]`).
    pub data: Vec<u8>,
    /// Printed width and height in hundredths of a point (100 = 1 pt, Hangul's
    /// HWPUNIT). 0: the picture's pixel size at 96 dpi (10 × 7.5 cm when it
    /// cannot be read). Pictures wider than the text column are scaled down to
    /// it, keeping the aspect ratio.
    pub width: u32,
    pub height: u32,
    /// Alternative text (the drawing's description).
    pub alt: String,
}

/// A list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// Numbered (`true`) or bulleted.
    pub ordered: bool,
    /// First number of a numbered list (Word keeps 0..=32767; larger is clamped).
    pub start: u32,
    /// The items.
    pub items: Vec<ListItem>,
}

/// One list item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListItem {
    /// A task list box: `Some(true)` checked (☑), `Some(false)` open (☐),
    /// `None` none. The box is written in front of the item's text.
    pub checked: Option<bool>,
    /// The item's blocks. The first paragraph carries the number or bullet;
    /// later blocks are indented to the item's text.
    pub blocks: Vec<Block>,
}

/// Column alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Not given (written as left).
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// A table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Alignment per column; its length is the column count unless a row is
    /// longer (then the longest row decides).
    pub align: Vec<Align>,
    /// The header row (bold, shaded, repeated on every page), if any.
    pub header: Option<Vec<Cell>>,
    /// The body rows.
    pub rows: Vec<Vec<Cell>>,
    /// Merged cells. Rows are counted with the header row (if any) first.
    /// A span reaching past the table is cut at its edge; one overlapping an
    /// earlier span, or of a single cell, is ignored. Cells a span covers are
    /// not written (their content is ignored).
    pub spans: Vec<Span>,
    /// Cells written from blocks (several paragraphs, aligned paragraphs,
    /// nested tables, pictures) instead of their inline content, numbered as
    /// in [`Table::spans`]. A later entry for the same cell wins.
    pub cells: Vec<BlockCell>,
}

/// A merged cell: its top-left cell and how many rows and columns it covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
}

/// A table cell holding blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockCell {
    pub row: u32,
    pub col: u32,
    pub blocks: Vec<Block>,
}

/// A table cell: inline content.
pub type Cell = Vec<Inline>;

/// Inline content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Text with a style. A `\n` inside starts a new line (like [`Inline::Break`]);
    /// a `\t` is a tab (in code blocks: spaces to the next multiple of 4).
    /// Characters XML 1.0 cannot carry (C0 controls other than tab and line
    /// feed, U+FFFE, U+FFFF) are dropped; `\r` is dropped too.
    Text { text: String, style: Style },
    /// A hard line break inside the paragraph.
    Break,
}

/// Character style of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Inline code: monospace font on a light shade.
    pub code: bool,
    pub superscript: bool,
    pub subscript: bool,
    /// A link target: a Word hyperlink around the text (built-in character
    /// style "Hyperlink"). `#name` links to a bookmark; anything else is an
    /// external address, percent-encoded where a URI may not carry a character.
    pub link: Option<String>,
    /// Font size in hundredths of a point (1000 = 10 pt); 0 keeps the
    /// paragraph's size. Written in Word's half points (rounded, 1..=1638 pt).
    pub size: u32,
    /// Font name for every script; empty keeps the paragraph's font.
    pub font: String,
}

impl Inline {
    /// Plain text run.
    pub fn text(s: &str) -> Inline {
        Inline::Text { text: String::from(s), style: Style::default() }
    }
    /// Text run with a style.
    pub fn styled(s: &str, style: Style) -> Inline {
        Inline::Text { text: String::from(s), style }
    }
}

impl Block {
    /// A paragraph of plain text.
    pub fn para(s: &str) -> Block {
        Block::Paragraph(alloc::vec![Inline::text(s)])
    }
    /// A heading of plain text.
    pub fn heading(level: u8, s: &str) -> Block {
        Block::Heading { level, content: alloc::vec![Inline::text(s)] }
    }
}
