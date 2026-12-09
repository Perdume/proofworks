//! YAML 1.2 parser: events, a node tree with anchors and aliases, and JSON
//! under the 1.2 core schema. Checked against every case of the official
//! yaml-test-suite (`data-2022-01-17`). No dependencies, `no_std` + `alloc`.
//!
//! [`readers`] models what 13 widely used YAML readers (PyYAML, Psych,
//! SnakeYAML, go-yaml, kubectl, Docker Compose, js-yaml, GitHub Actions, ...)
//! make of a stream, and where they disagree.
//!
//! ```
//! use yamlguard::{parse_events, to_test_events};
//!
//! let events = parse_events("a: [1, &x b]\nc: *x\n").unwrap();
//! assert_eq!(to_test_events(&events), "\
//! +STR\n+DOC\n+MAP\n=VAL :a\n+SEQ []\n=VAL :1\n=VAL &x :b\n-SEQ\n=VAL :c\n=ALI *x\n-MAP\n-DOC\n-STR\n");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod error;
pub mod event;
pub mod input;
mod parser;
mod scanner;

use alloc::vec::Vec;

pub use error::{Error, ErrorKind, Mark, Result};
pub use event::{Event, EventKind, ScalarStyle, to_test_events};
pub use parser::Parser;

/// Resource limits. The defaults accept every document of the yaml-test-suite
/// and any realistic configuration file while keeping hostile input bounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Deepest nesting of collections (block and flow). Default 512.
    pub max_depth: usize,
    /// Most nodes an alias-expanded tree may have when it is converted (to
    /// JSON or by [`Document::expanded_size`]). This is what stops the
    /// "billion laughs" pattern: ten lines of anchors and aliases that expand
    /// to 10^9 nodes. Default 1,000,000.
    pub max_alias_expansion: u64,
    /// Read as go-yaml v4 (libyaml's scanner) does where it departs from YAML
    /// 1.2: flow content and continuation lines of quoted scalars may be indented
    /// no deeper than the enclosing block; an implicit key stays pending across
    /// lines (a `:` on a later line cannot use it, and a required one is
    /// reported where it is dropped); a flow `:` no deeper than the block is an
    /// error; only `%YAML` and `%TAG` directives exist. Off by default; tools
    /// that must read files exactly as go-yaml does turn it on.
    pub libyaml_indentation: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { max_depth: 512, max_alias_expansion: 1_000_000, libyaml_indentation: false }
    }
}

/// Every event of a stream, or the first error.
pub fn parse_events(text: &str) -> Result<Vec<Event>> {
    Parser::new(text)?.collect()
}

/// Like [`parse_events`] for raw bytes in any encoding YAML allows
/// (UTF-8, UTF-16, UTF-32, detected as YAML 1.2 §5.2 says).
pub fn parse_events_bytes(bytes: &[u8]) -> Result<Vec<Event>> {
    let text = input::decode(bytes)?;
    parse_events(&text)
}

mod compose;
pub mod json;
pub mod readers;

pub use compose::{Document, Node, NodeId, NodeKind, load, load_with_limits};
pub use json::{CoreValue, resolve_scalar};

/// Load a stream and convert each document to JSON (core schema), one string
/// per document. See [`json::to_json`] for what cannot be converted.
pub fn to_json(text: &str, indent: usize, limits: &Limits) -> Result<Vec<alloc::string::String>> {
    let docs = load_with_limits(text, limits)?;
    docs.iter().map(|d| json::to_json(d, indent, limits)).collect()
}
