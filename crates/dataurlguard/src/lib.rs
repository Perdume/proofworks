//! dataurlguard: decode a `data:` URL exactly as browsers do, and find the
//! `data:` URLs that backend parsers decode to a different type or body.
//!
//! ```
//! // What a browser decodes (WHATWG Fetch "data: URL processor").
//! let d = dataurlguard::parse("data:text/html; BASE64,PGI+").unwrap();
//! assert_eq!(d.mime_type.to_string(), "text/html");
//! assert_eq!(d.body, b"<b>");
//!
//! // Python's urllib does not see the base64 marker and returns the raw text.
//! let report = dataurlguard::check("data:text/html; BASE64,PGI+");
//! assert!(report.findings.iter().any(|f| f.backend.name() == "python-urllib"
//!     && f.kind == dataurlguard::Kind::Body));
//!
//! // The canonical form decodes the same everywhere.
//! assert_eq!(dataurlguard::canonical("data:text/html; BASE64,PGI+").unwrap(),
//!            "data:text/html,%3Cb%3E");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod base64;
pub mod guard;
pub mod mime;
pub mod models;
pub mod percent;
mod process;
pub mod url;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

pub use guard::{Encoding, Finding, Kind, Quirk, Report, Severity, analyze, canonical, canonicalize, check, chromium_quirks};
pub use mime::MimeType;
pub use process::{DataUrl, Error, parse, process};
