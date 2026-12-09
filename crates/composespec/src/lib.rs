#![no_std]
#![forbid(unsafe_code)]
//! composespec: the Compose Spec loader of `docker compose config`, without Docker.

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod goyaml;
pub mod gostd;
pub mod path;
pub mod value;
