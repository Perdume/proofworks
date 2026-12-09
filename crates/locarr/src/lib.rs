//! locarr: locating arrays as a zero-dependency test generator.
//!
//! A covering array makes sure every `t`-way interaction is tested. A
//! **locating array** goes one step further: the set of failing tests alone
//! names the interaction that caused the failures, because no two interactions
//! (or, for `d = 2`, no two sets of at most two) appear in the same set of tests.
//!
//! * [`anneal::generate`] builds small `(1̄, t)` and `(1, t)` arrays for mixed alphabets;
//! * [`verify::check`] checks any `(d, t)` / `(d̄, t)` array, `d <= 2`, exhaustively;
//! * [`locate::locate`] turns pass/fail results into the interaction(s) to blame;
//! * [`bound`] gives the counting lower bound on the number of tests.
//!
//! The core is `no_std` + `alloc`; the `std` feature adds the CLI and threads.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

extern crate alloc;

pub mod anneal;
pub mod array;
pub mod bound;
pub mod interact;
pub mod locate;
#[cfg(feature = "std")]
pub mod par;
pub mod rng;
pub mod verify;

pub use array::{Array, Factors, Spec};
