//! Write Word documents (`.docx`, WordprocessingML, ECMA-376 / ISO/IEC 29500)
//! without dependencies.
//!
//! [`write`] turns a [`Doc`] (headings, paragraphs with bold / italic /
//! underline / strike / code / links, numbered and bulleted lists nested up to
//! nine levels, tables, quotes, code blocks, rules, page breaks) into the parts
//! of a `.docx` package ("part name → bytes"). Packing is the caller's (any ZIP
//! writer, stored or deflated); [`write_docx`] packs everything stored with
//! [`zip::stored_zip`] for tools and tests.
//!
//! What Word shows:
//! - headings use the built-in styles "heading 1" .. "heading 6" (Korean Word
//!   calls them "제목 1" ..), with outline levels, so they are in the navigation
//!   pane and a generated table of contents; [`Options::report`] numbers them
//!   `1.` `가.` `1)` through a multilevel list linked to those styles;
//! - lists are Word numbering (`numbering.xml`): one numbering per list, so
//!   numbers restart per list and follow edits; task items get ☐ / ☑;
//! - tables use the built-in "Table Grid" style, with the header row bold,
//!   shaded and repeated on every page;
//! - quotes use the built-in "Quote" style, code blocks a "Code" style
//!   (monospace on a shaded box), table cells "No Spacing";
//! - links are Word hyperlinks (built-in "Hyperlink" character style), with
//!   the address in brackets after the text unless [`Options::link_urls`] is off;
//! - every script slot of the body font is 맑은 고딕 by default and the East
//!   Asian language is Korean, so Hangul never falls back to a Latin font.
//!
//! [`check`] verifies package and schema-order rules on written parts;
//! [`readback`] reads the body back into a flat outline that tests compare with
//! [`outline`].
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod demo;
mod document;
pub mod image;
pub mod json;
pub mod model;
pub mod options;
pub mod outline;
mod package;
pub mod readback;
mod styles;
pub mod text;
pub mod xml;
pub mod zip;

pub use model::{Align, Block, BlockCell, Cell, Doc, Image, Inline, List, ListItem, ParaAlign, Span, Style, Table};
pub use options::{Fonts, ListNumbers, Options, Page};
pub use outline::outline;

use alloc::string::String;
use alloc::vec::Vec;

/// One part of the package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Path inside the ZIP (`word/document.xml`).
    pub name: String,
    pub data: Vec<u8>,
    /// May be deflated (always `true` for a `.docx`; kept for the same packing
    /// code as `hwpxwrite`, whose `mimetype` must be stored).
    pub compress: bool,
}

impl Part {
    fn new(name: &str, data: String) -> Part {
        Part { name: String::from(name), data: data.into_bytes(), compress: true }
    }
}

/// Names of the parts [`write`] returns, in order.
pub const PART_NAMES: [&str; 9] = [
    "[Content_Types].xml",
    "_rels/.rels",
    "word/document.xml",
    "word/_rels/document.xml.rels",
    "word/styles.xml",
    "word/numbering.xml",
    "word/settings.xml",
    "docProps/core.xml",
    "docProps/app.xml",
];

/// The parts of the package for `doc`, in [`PART_NAMES`] order, then one
/// `word/media/image<n>.<ext>` per distinct picture. Output is a pure function
/// of `doc` and `opts`.
pub fn write(doc: &Doc, opts: &Options) -> Vec<Part> {
    let (body, lists, links, media) = document::Body::new(opts).finish(&doc.blocks);
    let formats: Vec<image::Format> = media.iter().map(|m| m.format).collect();
    let mut parts = alloc::vec![
        Part::new(PART_NAMES[0], package::content_types(&formats)),
        Part::new(PART_NAMES[1], package::package_rels()),
        Part::new(PART_NAMES[2], body),
        Part::new(PART_NAMES[3], package::document_rels(&links, &formats)),
        Part::new(PART_NAMES[4], styles::styles_xml(opts)),
        Part::new(PART_NAMES[5], styles::numbering_xml(opts, &lists)),
        Part::new(PART_NAMES[6], package::settings()),
        Part::new(PART_NAMES[7], package::core(&doc.title, &opts.creator, &opts.created)),
        Part::new(PART_NAMES[8], package::app()),
    ];
    // pictures last: word/media/image1.png, ...
    for (i, m) in media.into_iter().enumerate() {
        let name = alloc::format!("word/media/image{}.{}", i + 1, m.format.ext());
        parts.push(Part { name, data: m.data, compress: true });
    }
    parts
}

/// [`write`] packed with [`zip::stored_zip`]: a complete `.docx` file.
pub fn write_docx(doc: &Doc, opts: &Options) -> Vec<u8> {
    zip::stored_zip(&write(doc, opts))
}
