//! Content-Security-Policy as Chromium enforces it, without dependencies.
//!
//! - [`policy`]: parse `Content-Security-Policy` header values and `<meta>`
//!   content into policies, with Chromium's console messages for everything it
//!   drops (unknown or repeated directives, invalid source expressions, ...).
//! - [`check`]: the allow/block decision for a request (script, style, image,
//!   font, connect, media, object, frame, worker, `base-uri`, `form-action`),
//!   inline code (`<script>`, `<style>`, event handlers, style attributes,
//!   `javascript:` URLs), `eval`/WebAssembly and `frame-ancestors`, across
//!   several enforced and report-only policies, naming the directive that
//!   decided after fallback (`script-src-elem` → `script-src` →
//!   `default-src`) and why: the matching expression, nonce, hash,
//!   `'strict-dynamic'`, or the reason it was blocked.
//! - [`matching`]: source-expression matching. Chromium runs two different
//!   matchers (Blink for subresources, the network service for frames and
//!   `frame-ancestors`); both are here, checked against Chromium itself.
//! - [`lint`]: expressions that do nothing (`'unsafe-inline'` next to a
//!   nonce, `'strict-dynamic'` outside scripts, eval keywords outside
//!   `script-src`, unquoted keywords read as host names, hashes of the wrong
//!   length, ...).
//! - [`hash`]: SHA-256/384/512 and base64 to build `'sha256-...'` expressions.
//!
//! ```
//! use cspguard::{Page, Request, Destination, Url};
//!
//! let page = Page::new(Url::parse("https://shop.example/").unwrap())
//!     .header("default-src 'self'; script-src 'nonce-r4nd0m' 'strict-dynamic' https://cdn.example");
//! let url = Url::parse("https://cdn.example/app.js").unwrap();
//! let v = page.check_request(&Request::new(Destination::Script, &url));
//! assert!(!v.allowed); // 'strict-dynamic' turns the host-source off
//! assert_eq!(v.policies[0].directive.unwrap().as_str(), "script-src");
//! ```
//!
//! `no_std` + `alloc`. The `std` feature (default) only adds the command line tool.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod directive;
pub mod hash;
pub mod lint;
pub mod matching;
pub mod policy;
pub mod source;
pub mod url;

pub use check::{
    Destination, EvalKind, Inline, InlineKind, Page, PolicyVerdict, Reason, Request, Verdict, is_nonceable,
};
pub use directive::DirectiveName;
pub use policy::{Delivery, Disposition, Policy, parse_header, parse_meta};
pub use url::Url;
