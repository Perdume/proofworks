//! # maskcheck
//!
//! "I covered it before sending it. Is it really covered?" A checker for
//! masked photos and PDFs, with **zero dependencies**, `#![no_std]` +
//! `alloc`, `#![forbid(unsafe_code)]`, and a WebAssembly build.
//!
//! It is **not a recovery tool**. For a photo it only says how a box was
//! covered; for a PDF it says where text or pixels were left behind and how
//! many glyphs, never what they say. No function returns hidden text.
//!
//! - **Photos** ([`box_verdict`], [`find_boxes`], [`thumb_leak`]): a box is
//!   [`BoxKind::Opaque`] only when its inside (2 px border left out) is as
//!   flat as JPEG noise allows (standard deviation ≤ 1.3 by default). Every
//!   other box is named by how it was covered: mosaic (flat blocks with
//!   steps on a grid), blur (no sharp detail left), semi-transparent (the
//!   whole box tinted, edges still sharp) or not masked. The P32 probe
//!   recovered 96-100 % of hidden digits from every one of those. A JPEG's
//!   EXIF thumbnail made before masking is found by comparing it with the
//!   photo shrunk to its size.
//! - **PDF** ([`pdf_page`]): the caller gives each page's paint log
//!   (glyph boxes, filled paths, images, in paint order) and annotations;
//!   the engine finds text under a later opaque or semi-transparent cover,
//!   rectangles over image pixels that are still there, invisible OCR
//!   glyphs over pixels that were masked, and Redact annotations never
//!   applied. [`revision_diff`] finds what an incremental save removed.
//!
//! The decoding (JPEG, PNG, PDF objects, text) is the caller's: the bundle
//! that uses this crate passes grey pixels and paint logs, so the engine
//! depends on nothing.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod image;
mod json;
mod math;
mod pdf;
mod revision;

pub use image::{
    BoxKind, BoxReport, Gray, GrayBuf, NoiseFloor, Rect, box_report, box_verdict, find_boxes,
    thumb_leak,
};
pub use json::{JsonError, PaintDoc, PaintPage, TileImages, paint_doc_from_json};
pub use pdf::{
    Annot, AnnotKind, BBox, Fill, Finding, FindingKind, Glyph, GlyphMode, ImageId, ImageOp, Op,
    PaintLog, SubPath, Tier, fills_from_path, pdf_page,
};
pub use revision::{OpTag, Opcode, char_opcodes, old_revision_finding, revision_diff};
