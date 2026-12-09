//! protocanon: is this protobuf byte string the one canonical encoding of
//! its message, and do the major parsers all read it the same way?
//!
//! Given a schema (a `FileDescriptorSet`) and a message type,
//! [`check`](check::check) sorts any byte string into one of four verdicts:
//!
//! - **canonical**: the one encoding of its message (ascending fields, no
//!   duplicates, no unknown fields, implicit defaults omitted, shortest
//!   varints with int32 sign-extended, packed where the schema packs, map
//!   entries sorted by key). For every message value there is exactly one
//!   canonical byte string, and every parser of the differential
//!   (`FINDINGS.md`) reads it as that value;
//! - **non-canonical**: a message every parser of the differential reads the
//!   same way, written in another form (signing or hashing these bytes would
//!   be malleable);
//! - **ambiguous**: bytes the parsers are known to read differently;
//! - **invalid**: not a message of this type.
//!
//! [`canonicalize`](check::canonicalize) rewrites a non-canonical message
//! into its canonical form. `no_std` + `alloc`, no dependencies, no `unsafe`.
//!
//! ```
//! use protocanon::{Limits, Verdict};
//! # let set = include_bytes!("../tests/data/torture.pb");
//! let schema = protocanon::parse_descriptor_set(set).unwrap();
//! let tiny = schema.message_index("pc3.Tiny").unwrap();
//! // field 1 (int32) = 150
//! let r = protocanon::check(&schema, tiny, &[0x08, 0x96, 0x01], Limits::default());
//! assert_eq!(r.verdict, Verdict::Canonical);
//! // the same value with a varint one byte too long
//! let r = protocanon::check(&schema, tiny, &[0x08, 0x96, 0x81, 0x00], Limits::default());
//! assert_eq!(r.verdict.name(), "non-canonical");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod decode;
pub mod descriptor;
pub mod dump;
pub mod encode;
pub mod rules;
pub mod schema;
pub mod value;
pub mod wire;

pub use check::{CanonicalizeError, Report, Scan, Verdict, canonicalize, check, scan};
pub use decode::{Limits, decode};
pub use descriptor::{DescriptorError, parse_descriptor_set};
pub use dump::dump;
pub use encode::encode;
pub use rules::{Class, Finding, Rule};
pub use schema::Schema;
