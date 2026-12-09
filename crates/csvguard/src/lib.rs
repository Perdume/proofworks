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
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod dialect;
pub mod reader;
pub mod writer;

pub use dialect::{Dialect, Reading};
pub use reader::{Document, Field, Issue, LineBreak, Problem, Record, parse, parse_strict};
pub use writer::{WriteError, WriteOptions, write};
