//! floatproof: shortest round-trip float formatting proved over every bit
//! pattern for f16, bf16 and FP8, and certificate checkers for the f64/f32
//! formatters that serde_json ships (zmij 1.0.23) and ssrJSON ships (xjb).
//!
//! * [`small`]: allocation-free shortest digits for f16, bf16, E4M3, E5M2.
//! * [`types`]: `F16`, `BF16`, `E4M3`, `E5M2` wrappers whose `Display`,
//!   `Debug` and `LowerExp` print what std prints for a native float type.
//! * [`reference`]: the specification, by exact big-integer arithmetic.
//! * [`zmij`] and [`cert`]: an integer model of zmij's `to_decimal` and the
//!   per-exponent certificate that it is exact for every finite f64 and f32.
//! * [`xjb`] and [`xjb_cert`]: the same for xjb's `xjb64`/`xjb32`.
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod bigint;
pub mod cert;
pub mod corpus;
pub mod format;
pub mod reference;
pub mod render;
pub mod render_cert;
pub mod small;
pub mod types;
pub mod xjb;
pub mod xjb_cert;
pub mod zmij;

/// The README examples run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
