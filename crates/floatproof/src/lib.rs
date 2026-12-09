//! floatproof: shortest round-trip float formatting proved over every bit
//! pattern for f16, bf16 and FP8, and a certificate checker for two f64/f32
//! formatters: the one serde_json ships (zmij 1.0.23) and yyjson's (the yy
//! algorithm, yyjson 0.13.0, plus its reference form yy_double.c).
//!
//! * [`small`]: allocation-free shortest digits for f16, bf16, E4M3, E5M2.
//! * [`types`]: `F16`, `BF16`, `E4M3`, `E5M2` wrappers whose `Display`,
//!   `Debug` and `LowerExp` print what std prints for a native float type.
//! * [`reference`]: the specification, by exact big-integer arithmetic.
//! * [`zmij`] and [`cert`]: an integer model of zmij's `to_decimal` and the
//!   per-exponent certificate that it is exact for every finite f64 and f32.
//! * [`yy`] and [`yycert`]: integer models of yyjson's `f64_bin_to_dec` /
//!   `f32_bin_to_dec` and of yy_double.c, and their certificates.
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
pub mod yy;
pub mod yycert;
pub mod zmij;

/// The README examples run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;
