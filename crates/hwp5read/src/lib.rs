//! # hwp5read
//!
//! Reads the text of Hangul word processor `.hwp` files (HWP 5.0, the binary format
//! of 한글 2002 and later) into the same block model as the workspace's `doctext`
//! engine: paragraphs with heading level and list label, tables with merged cells,
//! headers and footers, footnotes and endnotes, text boxes, picture references.
//! Paragraphs also carry runs (bold, italic, underline, strikeout, size, font) and
//! alignment, so a converter can write HWPX or DOCX from them.
//!
//! The input is a lookup from stream path to bytes; a product opens the compound
//! file with `cfbkit` and passes the lookup. [`open_bytes`] does both steps with a
//! small built-in reader ([`cfb`]).
//!
//! ```
//! # fn demo(file: &[u8]) -> Result<(), hwp5read::Error> {
//! let doc = hwp5read::open_bytes(file)?;
//! for w in &doc.warnings {
//!     eprintln!("{}", w.message);
//! }
//! print!("{}", hwp5read::plain(&doc));
//! # Ok(()) }
//! ```
//!
//! Everything comes from the public format description "한글 문서 파일 형식 5.0"
//! (Hancom, revision 1.3). The engine never panics on any input, never allocates
//! more than the [`Options`] limits for decompressed data, and never unlocks
//! documents: password-protected, distribution (배포용) and DRM documents are
//! recognised and refused with a message that says to lift the restriction in 한글.
//!
//! Old Hangul (옛한글) is stored by 한글 as Private Use Area characters. No table with
//! a clear licence is bundled, so they are kept as they are and counted in
//! [`Document::warnings`]; a caller may supply its own table ([`PuaTable`]).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod body;
pub mod cfb;
mod docinfo;
pub mod inflate;
mod json;
mod num;
mod pua;
mod rec;

use alloc::string::String;
use alloc::vec::Vec;

pub use pua::PuaTable;

/// A document: its blocks in reading order, facts about the file, and what was
/// left out or kept as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub info: Info,
    pub blocks: Vec<Block>,
    pub warnings: Vec<Warning>,
    pub stats: Stats,
}

/// Facts from the file header and document properties.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// Format version, e.g. `[5, 0, 1, 7]`.
    pub version: [u8; 4],
    /// Body streams are DEFLATE-compressed.
    pub compressed: bool,
    /// Number of sections read.
    pub sections: usize,
    /// Pictures stored in the file: `(BinData id, stream name such as "BIN0001.jpg")`.
    pub bin_data: Vec<(u16, String)>,
}

/// One block of the document, in reading order.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Para),
    Table(Table),
    Note(Note),
    HeaderFooter(HeaderFooter),
    Image(Image),
}

/// A paragraph (or the part of one between two tables or pictures).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Para {
    /// 0 for body text, 1..=7 for outline levels 개요 1..개요 7 (headings).
    pub style_level: u8,
    /// Number or bullet that 한글 draws before the text ("1.", "가.", "○"); empty if none.
    pub list_label: String,
    /// The text, with `\n` for line breaks and `\t` for tabs.
    pub text: String,
    /// The text split where the character shape changes; the runs' texts join to `text`.
    pub runs: Vec<Run>,
    pub align: Align,
    /// Name of the paragraph style ("바탕글", "본문", "개요 1").
    pub style: String,
}

/// Text with one character shape.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub superscript: bool,
    pub subscript: bool,
    /// Font size in hundredths of a point (1000 = 10 pt); 0 when unknown.
    pub size: u32,
    /// Hangul font name; empty when unknown.
    pub font: String,
}

/// Paragraph alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// 양쪽 정렬 (the 한글 default).
    #[default]
    Justify,
    Left,
    Right,
    Center,
    /// 배분 정렬.
    Distribute,
    /// 나눔 정렬.
    Divide,
}

impl Align {
    /// Lower-case English name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Align::Justify => "justify",
            Align::Left => "left",
            Align::Right => "right",
            Align::Center => "center",
            Align::Distribute => "distribute",
            Align::Divide => "divide",
        }
    }
}

/// A table. `rows` is the grid of cell texts (a merged cell's text sits in its
/// top-left slot, the slots it covers are empty); `cells` keeps the merges and the
/// cells' own blocks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub rows: Vec<Vec<String>>,
    pub cells: Vec<Cell>,
    /// Caption paragraphs ("표 3 …"), empty if none.
    pub caption: Vec<Block>,
    /// Where 한글 draws the caption.
    pub caption_side: Side,
}

/// One table cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub row: u16,
    pub col: u16,
    pub row_span: u16,
    pub col_span: u16,
    pub blocks: Vec<Block>,
}

/// Side of a caption.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    #[default]
    Bottom,
}

/// Footnote or endnote, placed right after the paragraph that refers to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub kind: NoteKind,
    /// The note's number as 한글 shows it ("1)").
    pub label: String,
    /// The note's text (its paragraphs joined with `\n`).
    pub text: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Footnote,
    Endnote,
}

/// Header (머리말) or footer (꼬리말), at the place its control sits.
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderFooter {
    pub kind: MarginKind,
    pub pages: Pages,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarginKind {
    Header,
    Footer,
}

/// Which pages a header or footer applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pages {
    Both,
    Even,
    Odd,
}

/// A picture: only its reference, never its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// BinData id (1-based), 0 if the picture names none.
    pub bin_id: u16,
    /// Stream name under `BinData/` ("BIN0001.jpg"), or the linked file's path.
    pub name: String,
    /// The picture links to a file outside the document.
    pub linked: bool,
    /// Size in HWPUNIT (1/7200 inch); 0 when unknown.
    pub width: u32,
    pub height: u32,
    /// 개체 설명문 (alternative text), empty if none.
    pub alt: String,
}

/// Something the reader left out, kept as it is, or found damaged. Each kind is
/// reported once with a count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// Stable code: `pua`, `pua_mapped`, `equation`, `ole`, `chart`, `hidden_comment`,
    /// `unknown_control`, `missing_section`, `damaged`, `deep_nesting`, `big_table`,
    /// `text_art`.
    pub code: &'static str,
    pub count: usize,
    /// Plain Korean sentence for the user.
    pub message: String,
}

/// Counts for a conversion report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub paragraphs: usize,
    pub tables: usize,
    pub images: usize,
    pub notes: usize,
    pub headers_footers: usize,
    pub text_boxes: usize,
    /// Objects left out (equations, OLE objects, charts, text art, hidden comments).
    pub skipped: usize,
}

/// Why a file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a 한글 5.0 document (no `FileHeader` stream or wrong signature).
    NotHwp,
    /// A 한글 3.0 (`HWP Document File V3.00`) file.
    Hwp3,
    /// An HWPX file (a ZIP), which `doctext` reads.
    Hwpx,
    /// Protected with a password.
    Encrypted,
    /// A distribution document (배포용 문서: copy and print restricted).
    Distribution,
    /// DRM-protected.
    Drm,
    /// A required stream is missing.
    Missing(&'static str),
    /// A compressed stream did not decode.
    Inflate { stream: String, why: inflate::InflateError },
    /// Decompressed data would exceed [`Options::max_total`] or [`Options::max_stream`].
    TooLarge,
    /// The compound file container is damaged.
    Cfb(cfb::CfbError),
}

impl Error {
    /// Plain Korean sentence for the user.
    pub fn message(&self) -> String {
        use alloc::format;
        match self {
            Error::NotHwp => "한글(.hwp) 문서가 아닙니다.".into(),
            Error::Hwp3 => {
                "한글 97 이전(HWP 3.0) 형식입니다. 한글에서 열어 새 형식(.hwp 또는 .hwpx)으로 저장해 주세요.".into()
            }
            Error::Hwpx => "HWPX 문서입니다. HWPX 읽기 기능으로 열어 주세요.".into(),
            Error::Encrypted => "암호가 걸린 문서입니다. 한글에서 암호를 푼 뒤 다시 저장해 주세요.".into(),
            Error::Distribution => {
                "배포용 문서(복사·인쇄 제한)입니다. 한글에서 제한을 푼 뒤 다시 저장해 주세요.".into()
            }
            Error::Drm => "보안(DRM)이 걸린 문서입니다. 한글에서 보안을 푼 뒤 다시 저장해 주세요.".into(),
            Error::Missing(s) => format!("문서가 손상되었습니다: {s} 부분이 없습니다."),
            Error::Inflate { stream, why } => format!("문서가 손상되었습니다: {stream} 압축을 풀 수 없습니다 ({why})."),
            Error::TooLarge => "압축을 푼 내용이 너무 큽니다(한도 초과).".into(),
            Error::Cfb(e) => format!("문서가 손상되었습니다: {e}."),
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.message())
    }
}

/// Reader limits and the optional old-Hangul table.
#[derive(Clone, Debug)]
pub struct Options {
    /// Largest decompressed size of one stream (default 64 MiB).
    pub max_stream: usize,
    /// Largest decompressed size of all streams together (default 256 MiB).
    pub max_total: usize,
    /// Deepest nesting of tables, text boxes and notes followed (default 32, at most 64).
    pub max_depth: usize,
    /// Old-Hangul table supplied by the caller; `None` keeps PUA characters.
    pub pua: Option<PuaTable>,
}

impl Default for Options {
    fn default() -> Self {
        Options { max_stream: 64 << 20, max_total: 256 << 20, max_depth: 32, pua: None }
    }
}

/// Read a document from a stream lookup (`"FileHeader"`, `"DocInfo"`,
/// `"BodyText/Section0"`, …) with default [`Options`].
pub fn open<'a>(streams: &dyn Fn(&str) -> Option<&'a [u8]>) -> Result<Document, Error> {
    open_with(streams, &Options::default())
}

/// [`open`] with explicit limits and an optional old-Hangul table.
pub fn open_with<'a>(streams: &dyn Fn(&str) -> Option<&'a [u8]>, opts: &Options) -> Result<Document, Error> {
    body::read(streams, opts)
}

/// Read a whole `.hwp` file with the built-in compound file reader.
pub fn open_bytes(file: &[u8]) -> Result<Document, Error> {
    open_bytes_with(file, &Options::default())
}

/// [`open_bytes`] with explicit [`Options`].
pub fn open_bytes_with(file: &[u8], opts: &Options) -> Result<Document, Error> {
    if file.starts_with(b"HWP Document File V3") {
        return Err(Error::Hwp3);
    }
    if file.starts_with(b"PK\x03\x04") {
        return Err(Error::Hwpx);
    }
    if !cfb::is_cfb(file) {
        return Err(Error::NotHwp);
    }
    let streams = cfb::read_streams(file).map_err(Error::Cfb)?;
    let lookup = |name: &str| -> Option<&[u8]> {
        streams.binary_search_by(|(n, _)| n.as_str().cmp(name)).ok().map(|i| streams[i].1.as_slice())
    };
    open_with(&lookup, opts)
}

/// The document as plain text: one line per paragraph (list label first), table
/// rows with cells separated by tabs, captions on their side, notes after the
/// paragraph that refers to them, headers and footers where their control sits.
pub fn plain(doc: &Document) -> String {
    let mut out = String::new();
    plain_blocks(&doc.blocks, &mut out);
    out
}

fn plain_blocks(blocks: &[Block], out: &mut String) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                if !p.list_label.is_empty() {
                    out.push_str(&p.list_label);
                    out.push(' ');
                }
                out.push_str(&p.text);
                out.push('\n');
            }
            Block::Table(t) => {
                let before = matches!(t.caption_side, Side::Top | Side::Left);
                if before {
                    plain_blocks(&t.caption, out);
                }
                for row in &t.rows {
                    let mut first = true;
                    for cell in row {
                        if !first {
                            out.push('\t');
                        }
                        first = false;
                        for c in cell.chars() {
                            out.push(if c == '\n' || c == '\t' { ' ' } else { c });
                        }
                    }
                    out.push('\n');
                }
                if !before {
                    plain_blocks(&t.caption, out);
                }
            }
            Block::Note(n) => {
                out.push_str(&n.label);
                out.push(' ');
                out.push_str(&n.text);
                out.push('\n');
            }
            Block::HeaderFooter(h) => plain_blocks(&h.blocks, out),
            Block::Image(_) => {}
        }
    }
}

/// Plain text of some blocks (a cell, a note), paragraphs joined with `\n`.
pub fn blocks_text(blocks: &[Block]) -> String {
    let mut s = String::new();
    plain_blocks(blocks, &mut s);
    while s.ends_with('\n') {
        s.pop();
    }
    s
}

/// The document as JSON (the shape is described in the README).
pub fn to_json(doc: &Document) -> String {
    json::document(doc)
}
