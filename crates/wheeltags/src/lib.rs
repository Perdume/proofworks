//! Python wheel compatibility, exactly as pip 26.3 decides it.
//!
//! - [`parse_wheel_name`]: a wheel file name, read like
//!   `packaging.utils.parse_wheel_filename` (PEP 440 version, build tag,
//!   compressed tag sets).
//! - [`Environment`]: pip running on a machine (CPython/PyPy/… version,
//!   debug and free-threaded builds; Linux glibc or musl version and
//!   architecture, macOS version and architecture, Windows, iOS, Android).
//!   [`Environment::supported_tags`] is the list pip ranks wheels by.
//! - [`PipTarget`]: `pip download/install --platform --python-version
//!   --implementation --abi`, which pip turns into a different, usually
//!   much shorter list: it does not widen `manylinux_2_28_x86_64` to older
//!   glibc versions the way a real glibc 2.28 machine does.
//! - [`Checker::check`]: does a wheel install there, with which tag and
//!   priority, and if not, why not (glibc too old, arm64 Python on an x86_64
//!   wheel, abi3 on free-threaded CPython, pip's literal `--platform`, …).
//! - [`select`]: which of several wheels pip installs.
//!
//! Every list and verdict is checked against packaging 26.3 and pip 26.3
//! (research/wheeltags/gen.py, tests/oracle.rs).
//!
//! ```
//! use wheeltags::{parse_wheel_name, Checker, Environment, Machine, Python, Target, Verdict};
//!
//! let wheel = parse_wheel_name("numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl").unwrap();
//! let centos7 = Environment {
//!     python: Python::parse("3.12", "cp").unwrap(),
//!     abis: None,
//!     machine: Machine::from_tag("manylinux2014_x86_64"), // glibc 2.17
//! };
//! match Checker::new(Target::Machine(centos7)).check(&wheel) {
//!     Verdict::NotInstallable { reasons } => assert_eq!(reasons[0].code, "glibc_too_old"),
//!     Verdict::Installable { .. } => unreachable!(),
//! }
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod check;
pub mod env;
pub mod filename;
pub mod platform;
mod pystr;
pub mod select;
pub mod tag;
#[rustfmt::skip]
mod unicode;
pub mod version;

pub use check::{Checker, Reason, Target, Verdict};
pub use env::{Environment, Host, Machine, PipTags, PipTarget, Python};
pub use filename::{Build, FilenameError, WheelName, parse_wheel_name};
pub use platform::Libc;
pub use select::{Selection, select};
pub use tag::{Tag, TagError, parse_tag};
pub use version::Version;
