//! # hclguard
//!
//! An HCL native-syntax parser that accepts exactly what Terraform accepts
//! (hashicorp/hcl v2.25.0, go-cty v1.19.0 values), and a linter for the
//! Terraform files other HCL parsers (IaC scanners) cannot read. See the
//! crate README for the guarantees and how they are tested.
//!
//! - [`parser::parse`]: syntax tree, or the first error hcl would report
//! - [`eval::eval_body_attrs`], [`eval::eval_expr`]: constant values
//! - [`lint::lint`], [`lint::fix`]: scanner-safety findings and rewrites
//! - [`canon`]: the canonical dump compared against the Go oracle
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod ast;
pub mod canon;
pub mod eval;
pub mod lexer;
pub mod lint;
pub mod nfc;
pub mod num;
pub mod parser;
#[rustfmt::skip]
mod tables_grapheme;
#[rustfmt::skip]
mod tables_ident_rl;
#[rustfmt::skip]
mod tables_nfc;
mod unicode;
