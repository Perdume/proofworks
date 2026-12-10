//! # proofkit
//!
//! Finds input that different programs read differently, and gives the one
//! spelling every reader agrees on.
//!
//! A URL that a browser sends to one host while the server-side check reads
//! another; a base64 token that two services decode to different bytes; the
//! text `010`, which is ten in one layer and eight in the next. Each of these
//! is ordinary, valid-looking input, and each is how filters get bypassed.
//!
//! proofkit bundles the workspace's engines (every one checked against the
//! real parsers it models) behind one small API, used by the command line,
//! by the MCP server and by anything that links the library:
//!
//! - [`check::check`]: who reads a value how, as a [`report::Report`];
//! - [`canon::canonicalize`]: the canonical spelling of a value;
//! - [`codec::encode`] / [`codec::decode`]: strict, reference-exact codecs;
//! - [`hash::hash`]: CRC, Adler and FNV checksums;
//! - [`shell`]: POSIX shell word splitting and quoting;
//! - [`scan`]: whole files (Dockerfile, `.env`, Terraform, TOML, JSON, CSV,
//!   git config), with findings by line; [`walk`] finds them as git does;
//! - [`secrets`]: credentials in a text, told from documentation examples
//!   by their checksums, and the text with them masked;
//! - [`mcp`]: the same checks as tools of a Model Context Protocol server,
//!   together with the devfacts tools;
//! - [`tools`]: the workspace's developer tools (`globdiff`, `lockdiff`,
//!   `cronspec`, ...) as subcommands, `proofkit globdiff ARGS`;
//! - [`rules`]: what every finding means.
//!
//! ```
//! use proofkit::report::Verdict;
//!
//! // A browser connects to 127.0.0.1; Python's urllib reads example.com.
//! let report = proofkit::check::check("url", b"http://127.0.0.1:80\\@example.com/").unwrap();
//! assert_eq!(report.verdict, Verdict::Divergent);
//! assert_eq!(report.findings[0].rule, "url/host-mismatch");
//!
//! // The same number in every parser.
//! assert_eq!(proofkit::check::check("int", b"42").unwrap().verdict, Verdict::Consistent);
//! ```
//!
//! No third-party code: every dependency is a crate of this workspace.

#![forbid(unsafe_code)]

pub mod canon;
pub mod check;
pub mod cli;
pub mod codec;
mod guards;
pub mod hash;
pub mod json;
pub mod mcp;
pub mod report;
pub mod rules;
pub mod scan;
pub mod secrets;
pub mod shell;
pub mod tools;
pub mod walk;

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// An engine's name for an error (`OddLength`) as words (`odd length`).
pub(crate) fn words<E: core::fmt::Debug>(error: &E) -> String {
    rules::name_of(&format!("{error:?}")).replace('-', " ")
}
