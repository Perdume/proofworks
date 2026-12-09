//! Choice allocation without dependencies: `no_std`, `forbid(unsafe_code)`, builds for wasm32.
//!
//! People choose places (clubs, electives, course sessions, interview times, reviewers);
//! places have capacities. The engine finds the **best assignment for a stated policy** and
//! a **certificate** that it is the best, which anyone can check without the solver.
//!
//! - [`prefs`]: ranked choices (1st, 2nd, 3rd ...). Policies [`prefs::Policy::MinUnassigned`]
//!   (fewest people left without a place, then most 1st choices, ...) and
//!   [`prefs::Policy::RankMaximal`] (most 1st choices, ...); priority groups, fixed and
//!   forbidden pairs, a lottery tie-break or a strict draw order; the usual school methods
//!   [`prefs::boston`] and [`prefs::serial_dictatorship`] for comparison.
//! - [`pairs`]: a score per (person, place) pair and several places per person (r reviewers
//!   per applicant), excluded pairs, even loads.
//! - [`flow`]: the network both compile to (demand, capacity, pair costs, cost of unmet
//!   demand, convex load cost), solved as a minimum-cost flow with exact `i128` costs.
//! - [`check::verify`]: the certificate checker, written apart from the solver: the
//!   assignment keeps every limit and every residual arc has a non-negative reduced cost.
//! - [`cert`]: certificates as JSON, carried next to a result file.
//!
//! ```
//! use choicealloc::prefs::{self, Instance, Policy};
//!
//! // Three students, two clubs with one seat each.
//! let inst = Instance {
//!     cap: vec![1, 1],
//!     prefs: vec![vec![0, 1], vec![0], vec![0, 1]],
//!     lottery: vec![2, 0, 1], // student 1 is drawn first
//!     policy: Policy::MinUnassigned,
//!     ..Instance::default()
//! };
//! let out = prefs::solve(&inst).unwrap();
//! // Fewest unassigned first: student 1 can only take club 0, so it gets it, and the
//! // earlier draw of the other two (student 2) gets club 1.
//! assert_eq!(out.assign, vec![vec![], vec![0], vec![1]]);
//! assert_eq!(out.summary.unassigned, 1);
//! // Anyone can check the answer with the certificate, without solving again.
//! prefs::verify(&inst, &out.assign, &out.potentials, Some(out.cost)).unwrap();
//! // A changed answer is refused.
//! assert!(prefs::verify(&inst, &vec![vec![1], vec![0], vec![]], &out.potentials, None).is_err());
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cert;
pub mod check;
pub mod flow;
pub mod json;
pub mod pairs;
pub mod prefs;
