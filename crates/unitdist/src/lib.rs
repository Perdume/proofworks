//! # unitdist
//!
//! Check claims about unit-distance graphs in the plane (the Hadwiger-Nelson problem)
//! without trusting the program that made them, and with no third-party code:
//!
//! - [`cyclo`]: exact arithmetic in cyclotomic rings `Z[xi]`, where most record graphs live;
//! - [`graph`]: point sets, exact unit-distance edges, colorings, rotation automorphisms;
//! - [`cnf`]: k-coloring formulas in DIMACS;
//! - [`split`]: symmetry-reduced case splits (rotation + color permutation) and split trees;
//! - [`drup`]: a forward DRUP/DRAT proof checker for the unsatisfiability of each case.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cnf;
pub mod cyclo;
pub mod drup;
pub mod graph;
pub mod split;
