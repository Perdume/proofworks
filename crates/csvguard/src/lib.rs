//! csvguard: read CSV without losing a byte, and know how every popular reader will read it.
//!
//! * [`reader`]: an RFC 4180 reader that keeps every byte of its input ([`parse`]): a
//!   field's value is exactly what is between its quotes, line breaks included, and
//!   [`Document::to_bytes`] gives the input back.
//! * [`writer`]: the matching writer ([`write`]): any table of byte strings, written and
//!   read back, is the same table.
//! * [`Dialect`]: models of eight CSV readers (Python `csv`, pandas, Go `encoding/csv`,
//!   Rust `csv`, papaparse, csv-parse, Ruby `CSV`, PHP `fgetcsv`), each matched against the
//!   real one on a generated corpus (tests/corpus.rs replays the record).
//! * [`portable`]: the rules a document must keep for all eight to read it as the RFC 4180
//!   table ([`check`]).
//! * [`lint`]: what each reader makes of a document, and where it first differs
//!   ([`lint_summary`]: the differences alone, in a fraction of the memory).
//! * [`format`]: a writer whose output passes [`check`], so every reader reads the table back.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod dialect;
pub mod format;
pub mod lint;
pub mod portable;
pub mod reader;
pub mod writer;

pub use dialect::{Dialect, Reading};
pub use format::{FormatError, FormatOptions, format};
pub use lint::{Difference, Report, Summary, lint, lint_summary};
pub use portable::{Profile, Rule, Violation, check, is_portable};
pub use reader::{Document, Field, Issue, LineBreak, Problem, Record, parse, parse_strict};
pub use writer::{WriteError, WriteOptions, write};
