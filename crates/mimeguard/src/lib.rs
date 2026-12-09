//! # mimeguard
//!
//! A `Content-Type` parser that reads values exactly as browsers do, and a
//! guard for values that browsers and backend parsers read differently.
//!
//! - [`parse`] / [`parse_bytes`]: WHATWG MIME Sniffing "parse a MIME type"
//!   (100% of the web-platform-tests `mime-types` suite), with
//!   [`MimeType`] serialization, essence and `charset`.
//! - [`fetch`]: Fetch "extract a MIME type" over one or more `Content-Type`
//!   headers (comma lists, `*/*` skipping, charset carry-over), and
//!   "legacy extract an encoding".
//! - [`encoding`]: Encoding Standard "get an encoding" (all 228 labels).
//! - [`groups`]: MIME type groups (JavaScript, JSON, XML, HTML, scriptable, ...).
//! - [`go`], [`python`]: models of Go `mime.ParseMediaType` and Python
//!   `email.message`, checked against the real runtimes.
//! - [`guard`]: [`guard::analyze`] reports every disagreement in acceptance,
//!   essence and charset; [`guard::strict`] accepts only a grammar on which
//!   all of them agree and returns the canonical form; [`guard::repair`]
//!   rewrites the browser's reading into that grammar.
//!
//! `no_std` + `alloc`, no dependencies, `forbid(unsafe_code)`.
//!
//! ```
//! let m = mimeguard::parse_bytes(b"text/html;test;charset=gbk").unwrap();
//! assert_eq!(m.essence(), "text/html");
//! assert_eq!(m.charset(), Some("gbk"));
//!
//! // Go fails on the bare `test` parameter, so a Go filter never sees `gbk`.
//! let r = mimeguard::guard::analyze(b"text/html;test;charset=gbk");
//! assert!(!r.is_consistent());
//!
//! assert_eq!(mimeguard::guard::canonicalize(b"Text/HTML; Charset=\"utf-8\"").unwrap(), b"text/html;charset=utf-8");
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod encoding;
pub mod fetch;
pub mod go;
pub mod groups;
pub mod guard;
pub mod python;
mod whatwg;

pub use encoding::Encoding;

/// The README's examples run as doc tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
pub use whatwg::{BuildError, MimeType, is_token, is_token_byte, parse, parse_bytes};
