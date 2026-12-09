//! Zero-dependency toolkit for small Ramsey numbers.
//!
//! * [`graph`]: graphs on at most 64 vertices as bit masks, graph6 I/O,
//!   clique search, the `(s,t)`-graph test.
//! * [`extend`]: exact enumeration of one-vertex extensions, with RUP
//!   refutations when there are none.
//! * [`swap`]: re-extension of vertex-deleted subgraphs (the `k`-swap
//!   neighbourhood of a set of Ramsey graphs).
//! * [`iso`]: canonical labelling for graphs with small automorphism groups.
//! * [`cnf`]: DIMACS I/O and the Ramsey formula restricted to graphs with a
//!   prescribed automorphism of prime order.
//! * [`drat`]: a streaming DRAT proof checker.
//! * [`cube`]: cube-and-conquer certificates (one DRAT refutation per cube of a
//!   complete decision tree).
#![forbid(unsafe_code)]

pub mod cnf;
pub mod cube;
pub mod drat;
pub mod extend;
pub mod graph;
pub mod iso;
pub mod swap;

pub use graph::Graph;
