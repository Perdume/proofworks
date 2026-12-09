//! gitignore matching that gives git's answer for every path.
//!
//! `ignorespec` ports the parts of git that decide whether a path is
//! ignored (`wildmatch.c` and the exclude logic of `dir.c`) and checks
//! itself against git on a conformance suite whose expected values were
//! produced by `git check-ignore -v` (see `SPEC.md` and `spec/cases/`).
//!
//! ```
//! use ignorespec::Ignore;
//! let mut ig = Ignore::new();
//! ig.add_gitignore(b"", b"build/\n!build/keep.txt\n*.o\n!keep.o\n");
//! assert!(ig.is_ignored(b"x.o", false));
//! assert!(!ig.is_ignored(b"keep.o", false));
//! // git never looks inside an excluded directory, so the negation is moot:
//! assert!(ig.is_ignored(b"build/keep.txt", false));
//! let d = ig.decide(b"build/keep.txt", false);
//! let m = d.matched.unwrap();
//! assert_eq!((m.source(), m.line()), (".gitignore", 1));
//! assert_eq!(d.excluded_dir, Some(5)); // decided by "build"
//! ```
//!
//! `no_std` + `alloc`, no dependencies, no `unsafe`. The `std` feature (on
//! by default) adds [`fs`]: loading the rules of a real repository and
//! walking its working tree like `git ls-files -o`.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod case;
#[cfg(feature = "std")]
pub mod fs;
pub mod index;
pub mod pattern;
pub mod stack;
pub mod wildmatch;

pub use pattern::{Dialect, Mode, Pattern, PatternList};
pub use stack::{Decision, Explanation, Ignore, Level, Match};
