//! SAT and MaxSAT without dependencies: `no_std`, `forbid(unsafe_code)`, builds for wasm32.
//!
//! - [`Solver`]: CDCL SAT solver with assumptions, incremental clauses, failed assumptions
//!   (UNSAT cores) and DRAT proofs.
//! - [`check_drat`], [`check_model`]: anyone can confirm an answer. A model is checked clause
//!   by clause; an UNSAT answer by replaying its DRAT proof (or with `drat-trim`).
//! - [`encode`]: at-most / at-least / exactly k (sequential counter, totalizer) and
//!   pseudo-Boolean constraints for building models.
//! - [`maxsat`]: weighted partial MaxSAT (core-guided OLL and linear SAT-UNSAT search) that
//!   returns the best assignment found so far when time runs out, with the violated soft
//!   clauses and a lower bound.
//! - [`dimacs`]: DIMACS CNF and WCNF (old and 2022 formats) in and out.
//!
//! ```
//! use satkit::{Solver, Status, lits};
//!
//! let mut s = Solver::new();
//! s.add_clause(&lits(&[1, 2]));
//! s.add_clause(&lits(&[-1, 2]));
//! s.add_clause(&lits(&[-2, 3]));
//! assert_eq!(s.solve(), Status::Sat);
//! assert_eq!(s.model_dimacs()[2], 3);
//!
//! // Assumptions: 3 is forced, so assuming -3 fails, and -3 alone is the reason.
//! assert_eq!(s.solve_with(&lits(&[-3, 1])), Status::Unsat);
//! assert_eq!(s.failed_assumptions(), &lits(&[-3])[..]);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod check;
pub mod cnf;
pub mod dimacs;
pub mod encode;
mod heap;
pub mod lit;
pub mod maxsat;
pub mod proof;
pub mod solver;

pub use check::{DratCheck, DratError, check_drat, check_model};
pub use cnf::{ClauseSink, Cnf, Wcnf};
pub use lit::{Lit, MAX_VAR, Var, lits};
pub use proof::{DratBuffer, DratFormat, ProofSink};
pub use solver::{Config, Limits, Restarts, Solver, Stats, Status};
