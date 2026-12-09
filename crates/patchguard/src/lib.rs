//! # patchguard: unified diffs that cannot land in the wrong place
//!
//! A unified diff hunk says "these lines, around line N". When the file has
//! changed since the patch was made, `git apply`, GNU `patch`, jsdiff and
//! diffy look for the hunk's lines near N and take the nearest match. If the
//! same lines occur more than once (repeated blocks, tests, configs,
//! boilerplate), the nearest match can be the wrong copy, and the patch
//! applies "successfully" to code it was never meant for. On a benchmark of
//! drifted files with repeated blocks those tools do this silently in 18% to
//! 36% of cases (see `bench/BENCH.md`).
//!
//! `patchguard` fixes both ends:
//!
//! * [`apply_hunks`] finds **every** place a hunk matches, using git's own
//!   matching rules, and applies it only if there is exactly one. Otherwise
//!   it refuses and lists the candidates. Whenever it accepts, `git apply`
//!   would accept with byte-identical output (it is a refinement of git).
//! * [`unified_diff`] writes standard unified diffs in which every hunk's
//!   context matches exactly one place in the original file, by widening
//!   context symmetrically only where needed. Such a patch never lands on
//!   the wrong copy under any drift that only inserts new lines, and in
//!   general it applies only where its whole anchor survived (see
//!   `THEOREMS.md`). The output stays plain unified diff: git and GNU patch
//!   apply it too.
//!
//! ```
//! use patchguard::{apply_hunks, parse, unified_diff, ApplyOptions, DiffOptions, HunkError};
//!
//! let block = "    x = load()\n    y = x + 1\n    return y\n";
//! let old = format!("def a():\n{block}\ndef b():\n{block}");
//! let new = old.replacen("x + 1", "x + 2", 1); // fix a() only
//!
//! // A plain 3-line-context patch: its context also matches b().
//! let plain = unified_diff(old.as_bytes(), new.as_bytes(), b"a/f.py", b"b/f.py",
//!                          &DiffOptions { context: 1, unique: false });
//! let p = parse(&plain).unwrap();
//! let err = apply_hunks(old.as_bytes(), &p.files[0].hunks, &ApplyOptions::default()).unwrap_err();
//! assert!(matches!(err.kind, HunkError::Ambiguous { .. }));
//!
//! // The patchguard patch widens context to `def a():`, so it is unique.
//! let safe = unified_diff(old.as_bytes(), new.as_bytes(), b"a/f.py", b"b/f.py", &DiffOptions::default());
//! let p = parse(&safe).unwrap();
//! let out = apply_hunks(old.as_bytes(), &p.files[0].hunks, &ApplyOptions::default()).unwrap();
//! assert_eq!(out.content, new.as_bytes());
//! ```
//!
//! `no_std` + `alloc`, no dependencies, `forbid(unsafe_code)`. The `std` feature (on by
//! default) only adds the `patchguard` command-line tool.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod apply;
mod generate;
mod lines;
mod myers;
mod patch;

pub use apply::{Applied, ApplyError, ApplyOptions, HunkError, Selection, apply_file, apply_hunks, check_hunks};
pub use generate::{DiffOptions, GenHunk, diff_hunks, match_counts, unified_diff, write_hunks};
pub use patch::{FilePatch, Hunk, LineKind, Name, ParseError, Patch, parse};
