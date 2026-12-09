//! # ghaflow
//!
//! GitHub Actions matrix expansion without GitHub: the exact jobs a
//! `strategy.matrix` produces, in GitHub's order, with GitHub's values and
//! check-run names, and the matrices GitHub rejects.
//!
//! ```
//! use ghaflow::{expand, parse_json};
//!
//! let m = parse_json(r#"{"os": ["ubuntu-latest", "windows-latest"], "node": [18, 20],
//!                        "include": [{"os": "windows-latest", "node": 22}]}"#).unwrap();
//! let x = expand(&m).unwrap();
//! assert_eq!(x.jobs.len(), 5); // node 22 is not in the matrix: a new job, not an extension
//! assert_eq!(x.jobs[4].default_name("test"), "test (windows-latest, 22)");
//! ```
//!
//! `#![no_std]` with `alloc`, no dependencies, `#![forbid(unsafe_code)]`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod matrix;
pub mod value;
pub mod workflow;
pub mod yaml;

pub use matrix::{expand, Expansion, Job, MatrixError, Note, Origin, MAX_JOBS};
pub use value::{format_json_number, format_number, parse_json, JsonError, Value};
pub use workflow::{analyze, Inputs, JobReport, Outcome, WorkflowError};
