//! NEIS byte counting and the writing guide's forbidden items for Korean school records
//! (학교생활기록부), without dependencies: `no_std` + `alloc`, `forbid(unsafe_code)`, builds
//! for wasm32.
//!
//! - [`count`] counts a text the way NEIS (교육정보시스템) does: Hangul 3 bytes, ASCII 1,
//!   Enter 1, as every edition of the guide states ([`ByteRules`] lets a caller match a
//!   calculator that counts Enter as 2).
//! - [`trim_to`] suggests where to cut a text so it fits a limit, after the last whole
//!   sentence if one fits.
//! - [`RuleSet`] holds one school year's rules for one school level: the maximum length of
//!   each area ([`Limit`]) and the patterns of what the guide forbids. The rules live in data
//!   files (`rules/<year>.toml`), one per year, read by the engine itself.
//! - [`check`] and [`check_area`] find forbidden items: language test scores, outside
//!   contests and awards, mock exam scores, papers, books, patents, overseas activities,
//!   parents' jobs, scholarships, university, institution, company and lecturer names, the
//!   school's own name, and in-school contests and licences outside their sections.
//!
//! ```
//! use neiscount::{ByteRules, Level, RuleSet, check, count};
//! let text = "토익 900점을 받았으며 서울대 진학을 희망함.";
//! assert_eq!(count(text, &ByteRules::OFFICIAL).bytes, 60);
//! let rules = RuleSet::builtin(2026, Level::High).unwrap();
//! assert_eq!(rules.limit("subject_note").unwrap().bytes(), Some(1500));
//! let found: Vec<&str> = check(text, &rules).iter().map(|f| f.category).collect();
//! assert_eq!(found, ["lang-test", "university"]);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod bytes;
pub mod check;
pub mod json;
mod matcher;
pub mod rules;
pub mod toml;

pub use bytes::{Boundary, ByteRules, Count, Trim, count, trim_to};
pub use check::{Finding, check, check_area};
pub use rules::{BUILTIN, Level, Limit, NameBefore, Rule, RuleError, RuleSet};

/// The README's Rust example runs as a doc test.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
