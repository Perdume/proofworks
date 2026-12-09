//! pathguard: what language path APIs do with a user-supplied path, and
//! which "is it inside the base directory?" checks an attacker gets past.
//!
//! ```
//! use pathguard::idiom::{self, Status};
//! use pathguard::land::Os;
//! use pathguard::{node, search};
//!
//! // Go: filepath.Join(base, p), then strings.HasPrefix(full, base).
//! let check = idiom::find("go.join-hasprefix").unwrap();
//! let ctx = idiom::default_ctx(Os::Posix); // base /srv/app
//! assert_eq!(check.verdict(ctx, "../app2/x").status, Status::Escapes);
//!
//! // The shortest inputs that get past it, by bounded exhaustive search.
//! let report = search::search(check, ctx, &search::alphabet(Os::Posix, ctx.base), 4);
//! assert_eq!(report.witnesses[0].input, "../app2");
//!
//! // The language models themselves.
//! assert_eq!(node::win32::join(&["C:\\srv\\app", "..\\..\\x"]), "C:\\x");
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod api;
pub mod decode;
pub mod golang;
pub mod idiom;
pub mod java;
pub mod land;
pub mod node;
pub mod python;
pub mod rust_std;
pub mod search;
