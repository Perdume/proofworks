#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod dialect;
pub use dialect::{Dialect, Loaded, Loader};
