//! File name rules, checks and rename plans, without dependencies: `no_std`,
//! `forbid(unsafe_code)`, builds for wasm32.
//!
//! The engine never renames anything. It makes a **plan** (old name → new name, and the steps
//! to get there) and checks it:
//!
//! - [`check`]: what Windows, macOS, Linux or OneDrive refuses in a name, from a rule table
//!   with sources ([`os::TABLE`], [`os::SOURCES`]): `CON.txt`, `a.`, `보고서:최종`, 256-character
//!   names, `~$`, `_vti_`, decomposed Hangul from a Mac.
//! - [`plan`]: rule lines ([`Rule`]: find and replace with `*`/`?`, prefix and suffix,
//!   numbers, date tags, extension case, spaces and underscores, copy marks such as
//!   `- 복사본` and ` (1)`, trimming, roster templates such as `{학번}_{이름}_{과제}`, an
//!   explicit mapping) applied to every name, then made valid for the target, kept apart
//!   (`_2`, `_3`), and put in an order that never lands on a name in use (cycles go through a
//!   temporary name).
//! - [`Plan::undo`]: the exact inverse.
//! - [`match_roster`]: which person on a class list a file belongs to, longest match first,
//!   with word-edge checks and "확인 필요" when two people fit.
//!
//! ```
//! use fname::{plan, FileIn, Os, Rule, Rules, simulate};
//!
//! let files: Vec<FileIn> = ["보고서 최종(1).hwp", "보고서 최종.hwp", "CON.txt"]
//!     .iter().map(|n| FileIn::new(n)).collect();
//! let p = plan(&files, &Rules::new(vec![Rule::StripCopy]), Os::Windows);
//! let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
//! assert_eq!(new, ["보고서 최종_2.hwp", "보고서 최종.hwp", "CON_.txt"]);
//!
//! // Run it on a model folder, then undo it.
//! let old: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
//! let after = simulate(&old, &[], &p.steps, p.order_key).unwrap();
//! let back = simulate(&after, &[], &p.undo().steps, p.order_key).unwrap();
//! assert_eq!(back, old);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod api;
pub mod json;
mod ko;
pub mod norm;
pub mod os;
pub mod plan;
pub mod roster;
pub mod rules;
#[rustfmt::skip]
mod tables;

pub use norm::{is_nfc, nfc, nfd};
pub use os::{Code, Issue, Level, Os, check, check_in, is_valid, key, make_valid, split_ext};
pub use plan::{Plan, Rename, SimError, Step, plan, simulate};
pub use roster::{Field, Hit, Kind, Match, Person, Roster, match_roster};
pub use rules::{At, Case, DateFrom, DateTime, FileIn, Meta, Part, Rule, Rules, SortBy};
