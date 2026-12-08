//! # sortnet
//!
//! Zero-dependency sorting networks, from proof to product:
//!
//! * [`verify`]: exhaustive 0-1 principle verifier (bitsliced, first-layer compressed,
//!   multi-threaded): a 32-channel network is checked against all `2^32` inputs in well under a
//!   second.
//! * [`search`]: prefix output sets, symmetric beam extension and a windowed SAT encoding (DIMACS
//!   out, model in) for finding low-depth networks; this is how the stored record networks were
//!   found.
//! * [`kernels`]: branchless small sorts, transposed batch sorts and top-k selection driven by
//!   the networks.
//!
//! `unsafe` is confined to `arch` (runtime AVX2 dispatch of safe code).
#![deny(unsafe_code)]
#![warn(missing_docs)]

mod arch;
pub mod bench;
pub mod kernels;
pub mod network;
pub mod networks;
pub mod records;
pub mod search;
pub mod selftest;
pub mod verify;

pub use arch::simd_level;
pub use network::{Comparator, Network, NetworkError, batcher_odd_even, bitonic};
pub use verify::{Report, verify, verify_with};
