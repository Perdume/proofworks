//! Email addresses without dependencies.
//!
//! - [`rfc5321`]: the SMTP `Mailbox` (what goes in `RCPT TO:<...>`), with the
//!   length limits and, optionally, SMTPUTF8 (RFC 6531).
//! - [`rfc5322`]: the message-header `addr-spec` and `mailbox`, with comments,
//!   folding white space, quoted strings and the obsolete syntax, and the
//!   semantic value of each part.
//! - [`html`]: the HTML Standard's "valid email address" and what
//!   `<input type=email>` submits.
//! - [`models`]: twelve verified models of real parsers and validators
//!   (Python, email-validator, Django, Go, validator.js, PHP, Jakarta Mail,
//!   Ruby, Chromium), and [`desync`], which runs them all and reports strings
//!   that two of them read as different mailboxes or domains.
//! - [`ip`]: the IP address syntaxes those libraries accept in domain literals.
//! - [`hazards`]: syntax that mail transfer agents are documented to route or
//!   rewrite in surprising ways (percent hack, bang paths, encoded words, ...).
//!
//! ```
//! use emailguard::{desync, hazards, rfc5321, rfc5322};
//!
//! let m = rfc5321::parse_mailbox("\"abc\"@example.com", rfc5321::Options::default()).unwrap();
//! assert_eq!(m.canonical(), "abc@example.com");
//!
//! let a = rfc5322::parse_addr_spec("pete(his account)@silly.test", rfc5322::Options::default()).unwrap();
//! assert_eq!((a.local.as_str(), a.cfws), ("pete", true));
//!
//! let h = hazards::scan("user%evil.example@relay.example");
//! assert!(h.iter().any(|h| h.kind == hazards::HazardKind::PercentHack));
//! assert_eq!(desync::analyze("user@example.com").verdict(), desync::Verdict::Agree);
//! ```
//!
//! `no_std` + `alloc`. The `std` feature (default) only adds the command line tool.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod desync;
pub mod hazards;
pub mod html;
pub mod ip;
pub mod models;
pub mod rfc5321;
pub mod rfc5322;
mod tables;
