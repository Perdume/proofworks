//! # cronspec
//!
//! Cron expressions as five real schedulers read them, with no
//! dependencies:
//!
//! | dialect | reference |
//! |---|---|
//! | `cronie` | cronie (Vixie cron) `entry.c` parser and `cron.c` day rule and clock-change loop |
//! | `k8s` | robfig/cron v3.0.1 `ParseStandard` + `Next` (Kubernetes CronJob) |
//! | `quartz` | Quartz 2.5.2 `CronExpression` |
//! | `github` | GitHub Actions `on.schedule` documentation |
//! | `aws` | AWS EventBridge `cron()` documentation |
//!
//! [`parse`] builds a [`Schedule`]; [`Schedule::next_after`] and
//! [`Schedule::prev_before`] compute runs in a [`Zone`] under the
//! dialect's daylight-saving policy ([`DstPolicy`]); [`lint`] explains
//! where dialects disagree about the same text.
//!
//! ```
//! use cronspec::{parse, Dialect, Zone, civil::parse_datetime};
//! let ny = Zone::posix("America/New_York", "EST5EDT,M3.2.0,M11.1.0").unwrap();
//! let t = parse_datetime("2026-03-08T00:00:00Z").unwrap().0;
//! let job = "30 2 * * *";
//! // crond runs a fixed-time job from the skipped hour when the gap ends...
//! let cronie = parse(Dialect::Cronie, job).unwrap().next_after(t, &ny).unwrap();
//! assert_eq!(cronie, parse_datetime("2026-03-08T07:00:00Z").unwrap().0);
//! // ...while a Kubernetes CronJob with timeZone set skips that day.
//! let k8s = parse(Dialect::K8s, job).unwrap().next_after(t, &ny).unwrap();
//! assert_eq!(k8s, parse_datetime("2026-03-09T06:30:00Z").unwrap().0);
//! ```
//!
//! Times are `i64` Unix seconds. `no_std` + `alloc`; the `std` feature adds
//! [`Zone::load`] (reads `/usr/share/zoneinfo`) and the `cronspec` binary.
#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod civil;
pub mod lint;
mod next;
mod parse;
mod robfig;
mod schedule;
pub mod tz;

pub use lint::{Finding, Options as LintOptions, Severity, Witness, lint, lint_with};
pub use next::{DstPolicy, Fold, Gap};
pub use parse::{ErrorKind, Field, ParseError, parse};
pub use schedule::{DayRule, Dialect, Schedule};
pub use tz::{LocalResult, Zone, ZoneError};
