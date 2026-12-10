//! covarr: covering arrays as a zero-dependency t-wise test generator.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![allow(clippy::needless_range_loop)]

extern crate alloc;

pub mod anneal;
pub mod array;
pub mod constraint;
pub mod construct;
pub mod coset;
pub mod cphf;
pub mod cyclic;
pub mod engine;
pub mod extend;
pub mod gf;
pub mod greedy;
pub mod model;
#[cfg(feature = "std")]
pub mod par;
pub mod rng;
pub mod seeds;
pub mod shrink;
pub mod space;
pub mod verify;
