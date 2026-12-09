//! Bit-exact models of backend URL parsers that SSRF filters are built on.
//!
//! Each model reimplements the host extraction of one pinned library
//! version, line by line from its source, so that the detector can say
//! which host that library would see without running it. The models are
//! checked against the real libraries by `make verify-full` (and their
//! recorded outputs by `make verify`).

pub mod go;
pub mod python;
pub mod requests;
pub mod urllib3;
#[allow(missing_docs)]
mod idna2008_tables;
#[allow(missing_docs)]
mod py_tables;
