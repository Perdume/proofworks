//! dotenv-canon: a `.env` grammar that six popular loaders read the same way.
//!
//! * [`parse`] / [`check`]: the strict parser for the portable grammar (SPEC.md). A file it
//!   accepts is read as exactly the returned variables by python-dotenv, npm dotenv,
//!   Node's `--env-file`, godotenv, Docker Compose and dotenvy.
//! * [`grammar`]: the same grammar as data, with its LL(1) analysis.
//! * [`Loader`]: models of the six loaders, each matched byte for byte against the real
//!   one on a 91,364-file corpus (tests/corpus.rs replays the record).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod canon;
pub mod dialect;
pub mod format;
pub mod grammar;
pub mod interpolation;
pub mod rules;

pub use canon::{Binding, Document, Quoting, Violation, check, parse};
pub use dialect::{Dialect, Loaded, Loader};
pub use format::{FormatError, Formatted, format, quote};
pub use rules::Rule;
