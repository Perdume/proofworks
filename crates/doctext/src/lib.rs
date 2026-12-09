//! # doctext
//!
//! Body text **with its structure** from word-processor files, for comparing and
//! converting documents: paragraphs with heading levels and the list numbers a
//! reader sees (`1.`, `가.`, `1)`), tables as rows of cells, footnotes and
//! endnotes, headers and footers kept apart from the body, tracked changes
//! (the accepted reading, the rejected reading, or both with marks) and hidden
//! text marked.
//!
//! | format | parts read |
//! |---|---|
//! | Word `.docx` (WordprocessingML, transitional and strict) | `word/document.xml` (found through `_rels/.rels`), styles, numbering, footnotes, endnotes, headers, footers, settings |
//! | Hangul `.hwpx` (OWPML, KS X 6101) | `Contents/content.hpf` spine, `Contents/section*.xml`, `Contents/header.xml` (outline, numbering, bullets) |
//! | OpenDocument `.odt` | `content.xml`, `styles.xml` (outline and list styles, page headers and footers) |
//! | `.txt` | UTF-8 lines (the caller decodes other encodings first) |
//!
//! Old binary `.hwp` and `.doc` files are recognised by [`sniff`] and refused
//! with a message asking to save as HWPX or DOCX.
//!
//! The crate does not unzip: the input is a map of part names to bytes
//! ([`Parts`]), filled from any ZIP reader. XML is read by the crate's own
//! parser ([`xml`]) with depth and size limits and no entity expansion.
//!
//! Zero dependencies, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`; builds
//! for `wasm32-unknown-unknown`.
//!
//! ```
//! use doctext::{extract, plain, Block, Kind, Parts};
//! let mut parts = Parts::new();
//! let xml = r#"<office:document-content
//!   xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
//!   xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text>
//!   <text:h text:outline-level="1">계약 조건</text:h><text:p>기간은 30일로 한다.</text:p>
//!   </office:text></office:body></office:document-content>"#;
//! parts.insert("content.xml", xml.as_bytes());
//! let doc = extract(&parts, Kind::Odt).unwrap();
//! match &doc.blocks[0] {
//!     Block::Para(p) => assert_eq!((p.style_level, p.text.as_str()), (1, "계약 조건")),
//!     _ => unreachable!(),
//! }
//! assert_eq!(plain(&doc), "계약 조건\n기간은 30일로 한다.\n");
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod build;
mod docx;
mod hwpx;
pub mod json;
mod numfmt;
mod odt;
mod parts;
mod plain;
mod sniff;
pub mod xml;

use alloc::string::String;
use alloc::vec::Vec;

pub use parts::Parts;
pub use plain::plain;
pub use sniff::{Sniff, sniff};

/// The file format of the parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Word `.docx`.
    Docx,
    /// Hangul `.hwpx`.
    Hwpx,
    /// OpenDocument text `.odt`.
    Odt,
    /// Plain text: the single part's bytes are UTF-8 (a BOM is dropped).
    Txt,
}

impl Kind {
    /// Lower-case name: `docx`, `hwpx`, `odt`, `txt`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Docx => "docx",
            Kind::Hwpx => "hwpx",
            Kind::Odt => "odt",
            Kind::Txt => "txt",
        }
    }

    /// The kind with that name (case-insensitive), as [`Kind::name`] writes it.
    pub fn from_name(s: &str) -> Option<Kind> {
        [Kind::Docx, Kind::Hwpx, Kind::Odt, Kind::Txt].into_iter().find(|k| k.name().eq_ignore_ascii_case(s))
    }
}

/// Which reading of tracked changes to return.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Revisions {
    /// Every change accepted: inserted text kept, deleted text gone.
    #[default]
    Accept,
    /// Every change rejected: inserted text gone, deleted text back.
    Reject,
    /// Both: inserted and deleted text kept, marked [`MarkKind::Inserted`] and [`MarkKind::Deleted`].
    Show,
}

/// What to do with text the document hides (Word's hidden font, ODF `text:display="none"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hidden {
    /// Keep it, marked [`MarkKind::Hidden`].
    #[default]
    Keep,
    /// Leave it out.
    Drop,
}

/// Extraction options. The default accepts every tracked change, keeps hidden
/// text (marked) and includes notes, headers and footers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Reading of tracked changes.
    pub revisions: Revisions,
    /// Hidden text.
    pub hidden: Hidden,
    /// Footnotes and endnotes as [`Block::Note`] (their reference labels stay in the text).
    pub notes: bool,
    /// Headers and footers as [`Block::Note`].
    pub headers: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { revisions: Revisions::Accept, hidden: Hidden::Keep, notes: true, headers: true }
    }
}

/// The extracted document.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Doc {
    /// Blocks in reading order. Headers and footers of a section come first in
    /// that section; a note comes right after the block that refers to it (after
    /// the whole table when the reference is in a cell); text boxes come after
    /// the paragraph that anchors them.
    pub blocks: Vec<Block>,
    /// The file has tracked changes (whatever [`Options::revisions`] chose).
    pub has_revisions: bool,
    /// The file has hidden text (whatever [`Options::hidden`] chose).
    pub has_hidden: bool,
}

/// A block of the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A paragraph or heading.
    Para(Para),
    /// A table.
    Table(Table),
    /// A footnote, endnote, header or footer.
    Note(Note),
}

/// A paragraph.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Para {
    /// Heading level 1..=10 (1 is the top), 0 for a body paragraph.
    pub style_level: u8,
    /// List nesting depth, 1 for a top-level item, 0 when not in a list.
    /// Numbered headings have `list_level` 0 and a label.
    pub list_level: u8,
    /// The number or bullet a reader sees before the text (`1.`, `가)`, `1.2.`, `•`), or empty.
    pub list_label: String,
    /// The text. Tabs are `\t`, line breaks inside the paragraph `\n`.
    pub text: String,
    /// Marked ranges of `text`, sorted by start.
    pub marks: Vec<Mark>,
}

/// A marked range of [`Para::text`], in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Start byte offset.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
    /// What the range is.
    pub kind: MarkKind,
}

/// Kind of a [`Mark`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
    /// A tracked insertion (only with [`Revisions::Show`]).
    Inserted,
    /// A tracked deletion (only with [`Revisions::Show`]).
    Deleted,
    /// Hidden text (with [`Hidden::Keep`]).
    Hidden,
    /// A footnote or endnote reference: the label the reader sees, such as `1`.
    NoteRef,
}

impl MarkKind {
    /// Lower-case name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            MarkKind::Inserted => "inserted",
            MarkKind::Deleted => "deleted",
            MarkKind::Hidden => "hidden",
            MarkKind::NoteRef => "note-ref",
        }
    }
}

/// A table: rows of cells. Merged cells keep the grid rectangular: the text is
/// in the top-left cell of a merged range and the cells it covers are empty.
/// A cell's paragraphs are joined with `\n` (a numbered paragraph keeps its
/// label, `label text`); a table nested in a cell becomes lines of
/// tab-separated cells.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Table {
    /// Rows, each a list of cell texts.
    pub rows: Vec<Vec<String>>,
}

/// A footnote, endnote, header or footer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Which.
    pub kind: NoteKind,
    /// For notes the reference label (`1`, `i`, `1)`); for headers and footers
    /// which pages they are for: empty (every page, or odd pages when even pages
    /// differ), `first` or `even`.
    pub label: String,
    /// The content.
    pub blocks: Vec<Block>,
}

/// Kind of a [`Note`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    /// Footnote.
    Footnote,
    /// Endnote.
    Endnote,
    /// Page header (머리말).
    Header,
    /// Page footer (꼬리말).
    Footer,
}

impl NoteKind {
    /// Lower-case name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            NoteKind::Footnote => "footnote",
            NoteKind::Endnote => "endnote",
            NoteKind::Header => "header",
            NoteKind::Footer => "footer",
        }
    }
}

/// Why extraction failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A part the format needs is missing (its name).
    Missing(String),
    /// A part is not well-formed XML.
    Xml {
        /// The part.
        part: String,
        /// Where and why.
        err: xml::XmlError,
    },
    /// A part is not UTF-8 or UTF-16 text.
    Encoding(String),
    /// An old binary format (`.hwp`, `.doc`) or another format this crate does not read.
    Unsupported(Sniff),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Missing(p) => write!(f, "missing part {p}"),
            Error::Xml { part, err } => write!(f, "{part}: not well-formed XML at byte {}: {}", err.offset, err.msg),
            Error::Encoding(p) => write!(f, "{p}: not UTF-8 or UTF-16 text"),
            Error::Unsupported(s) => f.write_str(s.message()),
        }
    }
}

/// Extracts the document with the default [`Options`].
pub fn extract(parts: &Parts, kind: Kind) -> Result<Doc, Error> {
    extract_with(parts, kind, &Options::default())
}

/// Extracts the document.
pub fn extract_with(parts: &Parts, kind: Kind, opts: &Options) -> Result<Doc, Error> {
    match kind {
        Kind::Docx => docx::extract(parts, opts),
        Kind::Hwpx => hwpx::extract(parts, opts),
        Kind::Odt => odt::extract(parts, opts),
        Kind::Txt => Ok(txt(parts)),
    }
}

/// The format of an unpacked package, from its part names (and the ODF `mimetype`).
pub fn detect(parts: &Parts) -> Option<Kind> {
    if parts.get("word/document.xml").is_some() || docx::main_part(parts).is_some() {
        return Some(Kind::Docx);
    }
    if parts.get("Contents/content.hpf").is_some() || parts.get("Contents/section0.xml").is_some() {
        return Some(Kind::Hwpx);
    }
    if parts.get("content.xml").is_some() {
        return Some(Kind::Odt);
    }
    if parts.len() == 1 {
        return Some(Kind::Txt);
    }
    None
}

fn txt(parts: &Parts) -> Doc {
    let mut doc = Doc::default();
    let Some((_, bytes)) = parts.iter().next() else { return doc };
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    if text.is_empty() {
        return doc;
    }
    let text = text.strip_suffix('\n').map(|t| t.strip_suffix('\r').unwrap_or(t)).unwrap_or(&text);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        for l in line.split('\r') {
            doc.blocks.push(Block::Para(Para { text: l.into(), ..Para::default() }));
        }
    }
    doc
}
