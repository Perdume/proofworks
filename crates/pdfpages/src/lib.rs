//! # pdfpages
//!
//! A PDF page engine with **zero dependencies**, `#![no_std]` + `alloc`,
//! `#![forbid(unsafe_code)]`, and a WebAssembly build. It never draws a page:
//! it works on the objects, so text stays text, fonts and pictures are copied
//! byte for byte, and a 200-page file is merged in milliseconds.
//!
//! - **Pages**: [`Doc::open`] reads classic cross-reference tables,
//!   cross-reference streams, object streams, hybrid files, incremental
//!   updates, and damaged files (by scanning); [`assemble`] writes any pick
//!   of pages from any number of documents, in any order, each turned by a
//!   multiple of 90°: merging, splitting, extracting, deleting, reordering
//!   and turning are all one call.
//! - **Photos**: [`images_to_pdf`] puts JPEG files on pages as they are
//!   (DCTDecode) and PNG files as their compressed data (Flate, PNG
//!   predictors), on A4, Letter, custom or the photo's own size.
//! - **Reading**: the object model ([`Obj`], [`Doc::resolve`],
//!   [`Doc::page_dict`], [`Doc::page_contents`], [`Doc::stream_decoded`]) for
//!   tools that read text or tables from a PDF.
//! - **Pictures**: [`Doc::images`] lists the pictures of each page and the
//!   size they are drawn at; [`Doc::assemble_with_replacements`] writes the
//!   file with some of them replaced (a smaller JPEG, say).
//! - **Encryption hooks**: [`Doc::open_with`] and [`assemble_with`] take the
//!   caller's decrypt/encrypt function; the engine itself computes no keys.
//!
//! What a merged or split file keeps and drops: each page keeps its content,
//! resources, annotations and links (a link to a page that is not in the new
//! file is made inert; a named destination is turned into the page it
//! names). Document-level parts (bookmarks, the name tree, the form
//! dictionary, the structure tree, document metadata) are not carried over,
//! because they describe the old document as a whole.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod content;
mod doc;
pub mod filters;
mod image;
mod obj;
mod parse;
mod write;
mod xref;

pub use content::{ImageInfo, Placed};
pub use doc::{Doc, EncryptDict, Hook, Kind, MAX_DECODED, PageInfo, encryption};
pub use image::{
    Color, Facts, Fit, Image, ImageError, ImageOpts, MAX_PAGE_PT, Orient, PT_PER_MM, Paper,
    Refusal, image_stream, images_to_pdf, placement, probe, swaps,
};
pub use obj::{Dict, Obj};
pub use write::{Replacement, assemble, assemble_with};
pub use xref::{Revision, XrefKind, revisions};

/// Why a file could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// No `%PDF-` header near the start: not a PDF at all.
    NotPdf,
    /// The file is encrypted (has an `/Encrypt` dictionary); open it with its
    /// password and save a copy without one, or use [`Doc::open_with`].
    Encrypted,
    /// A PDF whose catalog or pages could not be found even by scanning.
    Damaged(&'static str),
    /// Over a size limit (object count, decoded stream size, nesting).
    TooLarge(&'static str),
    /// A stream filter this engine does not decode.
    Unsupported(&'static str),
    /// The call was used wrongly (page index out of range, a turn that is
    /// not a multiple of 90, no pages).
    Usage(&'static str),
}

impl Error {
    /// A stable short id for programs: `not-pdf`, `encrypted`, `damaged`,
    /// `too-large`, `unsupported`, `usage`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotPdf => "not-pdf",
            Error::Encrypted => "encrypted",
            Error::Damaged(_) => "damaged",
            Error::TooLarge(_) => "too-large",
            Error::Unsupported(_) => "unsupported",
            Error::Usage(_) => "usage",
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotPdf => f.write_str("not a PDF file (no %PDF- header)"),
            Error::Encrypted => f.write_str(
                "the PDF is encrypted; open it with its password and save a copy without one",
            ),
            Error::Damaged(w) => write!(f, "damaged PDF: {w}"),
            Error::TooLarge(w) => write!(f, "over a size limit: {w}"),
            Error::Unsupported(w) => write!(f, "unsupported: {w}"),
            Error::Usage(w) => f.write_str(w),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

pub(crate) type R<T> = Result<T, Error>;
