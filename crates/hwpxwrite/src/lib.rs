//! Write Hangul word processor documents (`.hwpx`, OWPML, KS X 6101) without
//! dependencies.
//!
//! [`write`] turns a [`Doc`] (headings, paragraphs with bold / italic /
//! underline / strike / code / links, numbered and bulleted lists, tables,
//! quotes, code blocks, rules, page breaks) into the parts of an HWPX package,
//! in the order Hangul writes them. Packing is the caller's: the `mimetype`
//! part must be the **first** ZIP entry and **stored**, every other part may be
//! deflated ([`Part::compress`]). [`zip::stored_zip`] packs everything stored
//! for tools and tests.
//!
//! What Hangul shows:
//! - headings use the built-in outline styles "개요 1" .. "개요 6", so they are in
//!   the outline pane and a generated table of contents; [`Options::report`]
//!   numbers them `1.` `가.` `1)` through the outline numbering;
//! - lists are Hangul paragraph numbering and bullets (one numbering per list,
//!   so numbers restart per list and follow edits), task items get ☐ / ☑;
//! - tables flow across pages with the header row repeated;
//! - quotes and code blocks have their own styles ("인용", "코드");
//! - links are Hangul hyperlink fields, with the address in brackets after the
//!   text unless [`Options::link_urls`] is off;
//! - for converters: aligned paragraphs, run sizes and fonts, merged cells,
//!   cells holding blocks (nested tables too) and pictures (`BinData/`).
//!
//! [`check`] verifies the package rules on written parts; [`readback`] reads
//! the body back into a flat outline that tests compare with [`outline`].
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod demo;
mod header;
pub mod image;
pub mod json;
pub mod model;
pub mod options;
pub mod outline;
mod package;
pub mod readback;
mod section;
pub mod xml;
pub mod zip;

pub use model::{Align, Block, BlockCell, Cell, Doc, Image, Inline, List, ListItem, ParaAlign, Span, Style, Table};
pub use options::{Fonts, ListNumbers, Options, Page};
pub use outline::outline;
pub use package::MIMETYPE;

use alloc::string::String;
use alloc::vec::Vec;

/// One part of the package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// Path inside the ZIP (`Contents/section0.xml`).
    pub name: String,
    pub data: Vec<u8>,
    /// May be deflated. `false` for `mimetype`, which must be stored, and for
    /// pictures (`BinData/`), which Hangul stores as they are.
    pub compress: bool,
}

impl Part {
    fn new(name: &str, data: Vec<u8>) -> Part {
        Part { compress: name != "mimetype" && !name.starts_with("BinData/"), name: String::from(name), data }
    }
}

/// The parts of the package for `doc`, in Hangul's order: `mimetype`,
/// `version.xml`, `Contents/header.xml`, the pictures `BinData/image<n>.<ext>`
/// (if any), `Contents/section0.xml`,
/// `Preview/PrvText.txt`, `settings.xml`, `META-INF/container.rdf`,
/// `Contents/content.hpf`, `META-INF/container.xml`, `META-INF/manifest.xml`.
pub fn write(doc: &Doc, opts: &Options) -> Vec<Part> {
    let body = section::Body::new(opts);
    let (section, defs, preview, refs, media) = body.finish(&doc.blocks);
    let header = defs.xml(opts, &refs);
    let mut prv = String::new();
    // cut at a character boundary under the cap
    for c in preview.chars() {
        if prv.len() + c.len_utf8() > 1024 {
            break;
        }
        prv.push(c);
    }
    let formats: Vec<image::Format> = media.iter().map(|m| m.format).collect();
    let mut parts = alloc::vec![
        Part::new("mimetype", MIMETYPE.as_bytes().to_vec()),
        Part::new("version.xml", package::VERSION_XML.as_bytes().to_vec()),
        Part::new("Contents/header.xml", header.into_bytes()),
    ];
    for (i, m) in media.into_iter().enumerate() {
        parts.push(Part::new(&alloc::format!("BinData/image{}.{}", i + 1, m.format.ext()), m.data));
    }
    parts.extend([
        Part::new("Contents/section0.xml", section.into_bytes()),
        Part::new("Preview/PrvText.txt", prv.into_bytes()),
        Part::new("settings.xml", package::SETTINGS_XML.as_bytes().to_vec()),
        Part::new("META-INF/container.rdf", package::CONTAINER_RDF.as_bytes().to_vec()),
        Part::new("Contents/content.hpf", package::content_hpf(&doc.title, opts, &formats).into_bytes()),
        Part::new("META-INF/container.xml", package::CONTAINER_XML.as_bytes().to_vec()),
        Part::new("META-INF/manifest.xml", package::MANIFEST_XML.as_bytes().to_vec()),
    ]);
    parts
}

/// [`write`] packed with [`zip::stored_zip`]: a complete `.hwpx` file.
pub fn write_hwpx(doc: &Doc, opts: &Options) -> Vec<u8> {
    zip::stored_zip(&write(doc, opts))
}
