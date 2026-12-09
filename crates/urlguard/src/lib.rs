//! # urlguard
//!
//! A WHATWG URL parser with zero dependencies, and a detector for URLs
//! whose host is read differently by the WHATWG parser (browsers, `fetch`,
//! undici) and by the backend parsers SSRF filters are built on (Go
//! `net/url`, Python `urllib.parse`). `no_std` + `alloc`, no `unsafe`.
//!
//! ```
//! // WHATWG parsing
//! let u = urlguard::Url::parse("https://ＥＸＡＭＰＬＥ。com:443/a/../b?q#f").unwrap();
//! assert_eq!(u.href(), "https://example.com/b?q#f");
//! let r = urlguard::Url::parse_with_base("../x", "http://h/a/b").unwrap();
//! assert_eq!(r.href(), "http://h/x");
//!
//! // who reads which host
//! let a = urlguard::analyze("http://evil.com\\@127.0.0.1/");
//! assert_eq!(a.verdict(), urlguard::Verdict::Divergent);
//! assert_eq!(a.whatwg_reading().unwrap().raw, "evil.com");
//! assert_eq!(a.reading(urlguard::Backend::Python).unwrap().raw, "127.0.0.1");
//!
//! // reject-if-ambiguous
//! let ok = urlguard::check("https://example.com/a?b#c", urlguard::HTTP_SCHEMES).unwrap();
//! assert_eq!((ok.host.to_string().as_str(), ok.port), ("example.com", 443));
//! let bad = urlguard::check("http://2130706433/", urlguard::HTTP_SCHEMES).unwrap_err();
//! assert_eq!(bad.code(), "U10");
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod confusion;
pub mod host;
pub mod idna;
pub mod models;
pub mod percent;
mod punycode;
#[allow(missing_docs)]
mod tables;
mod unicode;
mod url;

pub use check::{check, Checked, Rule, HTTP_SCHEMES};
pub use confusion::{analyze, inet_aton, key_of_resolved, key_of_text, Analysis, Backend, Finding, HostKey, Verdict};
pub use host::{Host, HostError};
pub use url::{default_port, is_special_scheme, ParseError, Url};
