//! # fastdate
//!
//! A zero-dependency `no_std` date/time kernel whose core conversion is proved
//! correct over its whole range.
//!
//! * [`civil`]: days <-> (year, month, day) with Ben Joffe's 64-bit algorithm, proved
//!   for all 1,381,054,434,006,886 days of its published range (`PROOF.md`), which
//!   contains every `i64` Unix timestamp.
//! * [`rfc3339`]: RFC 3339 formatting and a strict parser (full §5.6 grammar, §5.7
//!   day-of-month limits, leap-second policy, `-00:00` unknown offset).
//! * [`httpdate`]: RFC 9110 HTTP-date: IMF-fixdate formatting, strict parsing, and
//!   the obsolete RFC 850 / asctime forms that recipients must accept.
//! * [`db`]: what PostgreSQL, SQLite, DuckDB and MariaDB store and print for a date,
//!   with ranges checked against each database's own conversion code on every day.
//! * [`batch`]: slice APIs; on x86-64 with AVX2 the RFC 3339 batch formatter runs a
//!   SIMD kernel whose 32-bit arithmetic is verified exhaustively on its whole domain.
//! * `proof` (feature `std`): the piecewise proof and its independent checker.
#![no_std]
#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

#[cfg(feature = "std")]
extern crate std;

pub mod batch;
pub mod civil;
pub mod db;
pub mod httpdate;
#[cfg(feature = "std")]
pub mod proof;
pub mod rfc3339;
pub mod sha256;
pub mod simd;
pub mod timestamp;

pub use civil::{Date, MAX_DAYS, MIN_DAYS, Weekday, civil_from_days, days_from_civil};
pub use timestamp::{DateTime, Offset, Timestamp};
