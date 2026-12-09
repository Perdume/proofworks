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
//! * [`dow`], [`leap`], [`ordinal`]: Joffe's day-of-week (280 functions), leap-year
//!   and ordinal-date algorithms. `Weekday::from_days` and `is_leap_year` run 64-bit
//!   ones proved for every `i64`; [`ordinal::ordinal_from_days`] is proved on
//!   1,381,054,434,006,886 days (`PROOF.md` sections 6-10, `proofs/series64.cert`).
//! * [`batch`]: slice APIs; on x86-64 with AVX2 the RFC 3339 batch formatter runs a
//!   SIMD kernel whose 32-bit arithmetic is verified exhaustively on its whole domain.
//! * [`gotime`]: a step-for-step transcription of the date conversions in Go's `time`
//!   package (go1.24 .. go1.27), proved against the calendar on Go's whole range
//!   (`PROOF.md` part III, `proofs/gotime.cert`; `gotime_proof`, feature `std`).
//! * [`javatime`]: the same for `java.time.LocalDate.ofEpochDay` and `toEpochDay`
//!   (JDK 21 .. 27), proved on `LocalDate`'s whole range
//!   (`PROOF.md` part IV, `proofs/javatime.cert`; `javatime_proof`, feature `std`).
//! * `proof` (feature `std`): the piecewise proof and its independent checker.
//! * `series` (feature `std`): the checks of the range claims in Joffe's article
//!   series (OP-09): residue-class proofs, exhaustive scans, the ordinal pieces.
#![no_std]
#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

#[cfg(feature = "std")]
extern crate std;

pub mod batch;
pub mod civil;
pub mod db;
pub mod dow;
pub mod gotime;
#[cfg(feature = "std")]
pub mod gotime_proof;
pub mod httpdate;
pub mod javatime;
#[cfg(feature = "std")]
pub mod javatime_proof;
pub mod leap;
pub mod ordinal;
#[cfg(feature = "std")]
pub mod proof;
pub mod rfc3339;
#[cfg(feature = "std")]
pub mod series;
pub mod sha256;
pub mod simd;
pub mod timestamp;

pub use civil::{Date, MAX_DAYS, MIN_DAYS, Weekday, civil_from_days, days_from_civil, is_leap_year};
pub use ordinal::{ORD_MAX_DAYS, ORD_MIN_DAYS, month_day_from_ordinal, ordinal_from_days};
pub use timestamp::{DateTime, Offset, Timestamp};
