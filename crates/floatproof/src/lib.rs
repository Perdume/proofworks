//! floatproof: shortest round-trip float formatting proved over every bit
//! pattern for f16, bf16 and FP8, and certificate checkers for the f64/f32
//! formatters that serde_json ships (zmij 1.0.23), ssrJSON ships (xjb) and
//! yyjson ships (the yy algorithm, yyjson 0.13.0, plus its reference form
//! yy_double.c), and for Go 1.27's `strconv` printing and parsing.
//!
//! * [`small`]: allocation-free shortest digits for f16, bf16, E4M3, E5M2.
//! * [`types`]: `F16`, `BF16`, `E4M3`, `E5M2` wrappers whose `Display`,
//!   `Debug` and `LowerExp` print what std prints for a native float type.
//! * [`reference`]: the specification, by exact big-integer arithmetic.
//! * [`zmij`] and [`cert`]: an integer model of zmij's `to_decimal` and the
//!   per-exponent certificate that it is exact for every finite f64 and f32.
//! * [`xjb`] and [`xjb_cert`]: the same for xjb's `xjb64`/`xjb32`.
//! * [`gouscale`] and [`gouscale_cert`]: an integer model of Go 1.27's
//!   `strconv` printing and parsing (fast unrounded scaling) and the
//!   certificates that both are exact (GOUSCALE.md).
//! * [`sqlite`] and [`sqlite_cert`]: an integer model of SQLite 3.55's
//!   REAL <-> TEXT conversions and the certificate that the default
//!   `CAST(CAST(x AS TEXT) AS REAL)` returns every finite double (SQLITE.md).
//! * [`yy`] and [`yycert`]: integer models of yyjson's `f64_bin_to_dec` /
//!   `f32_bin_to_dec` and of yy_double.c, and their certificates.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod bigint;
pub mod cert;
pub mod conv;
#[cfg(feature = "std")]
pub mod conv_cert;
pub mod corpus;
pub mod format;
pub mod gouscale;
pub mod gouscale_cert;
pub mod reference;
pub mod render;
pub mod render_cert;
pub mod small;
pub mod sqlite;
pub mod sqlite_cert;
pub mod swiftdtoa;
pub mod swiftdtoa_cert;
pub mod swiftdtoa_tables;
pub mod types;
pub mod xjb;
pub mod xjb_cert;
pub mod yy;
pub mod yycert;
pub mod zmij;

/// The README examples run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
