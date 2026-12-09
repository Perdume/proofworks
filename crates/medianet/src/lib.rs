//! # medianet
//!
//! Median filters (3x3, 5x5, 7x7) for 8/16-bit integer and floating-point images, built
//! from min/max kernels that are machine-checked by the 0-1 principle.
//!
//! * **Zero dependencies**, `no_std` + `alloc`. With the default `std` feature the
//!   filters pick AVX2 or AVX-512BW code paths at run time.
//! * **Verified kernels.** Every kernel ships as a `.mm` text program
//!   ([`program::Program`]) that [`verify::verify`] checks exhaustively on all admissible
//!   0-1 inputs. The SIMD code is generated from those same files by `build.rs`.
//! * **Cost model.** Kernels are ranked by *live* min/max operations, the quantity a SIMD
//!   implementation actually executes.
//!
//! ```
//! use medianet::{median_filter, KernelSize};
//! let (w, h) = (64, 48);
//! let src: Vec<u8> = (0..w * h).map(|i| (i * 37 % 251) as u8).collect();
//! let mut dst = vec![0u8; w * h];
//! median_filter(&src, &mut dst, w, h, KernelSize::K5).unwrap();
//! ```
#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_code)]
#![warn(missing_debug_implementations)]

extern crate alloc;

pub mod compose;
mod dispatch;
mod filter;
pub mod kernels;
mod pixel;
pub mod program;
pub mod reference;
pub mod verify;
#[cfg(all(feature = "std", target_arch = "x86_64"))]
mod x86;

pub use dispatch::selected_isa;
#[cfg(feature = "std")]
pub use filter::median_filter_threads;
pub use filter::{Error, KernelSize, Method, median_filter, median_filter_on, median_filter_strided};
pub use pixel::Pixel;
