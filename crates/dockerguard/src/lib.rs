//! dockerguard: a Dockerfile parser that agrees with moby/buildkit (the
//! parser behind `docker build`) on every input, and a linter for the
//! Dockerfiles other parsers and scanners read differently.
//!
//! ```
//! let df = dockerguard::parse(b"FROM alpine\nRUN <<END\nUSER 1000\nEND\n").unwrap();
//! assert_eq!(df.children.len(), 2);            // FROM, RUN: `USER 1000` is heredoc text
//! assert_eq!(df.children[1].heredocs[0].content, b"USER 1000\n");
//! ```
//!
//! `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod gojson;
mod gostr;
mod shlex;
mod tables;

pub mod dump;
pub mod lint;
pub mod model;
pub mod parser;

pub use lint::{Finding, Report, Severity, lint};
pub use parser::{Arg, Dockerfile, Heredoc, Node, ParseError, Warning, parse, resolve_command};
