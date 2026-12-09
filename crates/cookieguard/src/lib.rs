//! Cookies as RFC 6265bis defines them, without dependencies.
//!
//! - [`set_cookie`]: the Set-Cookie parsing algorithm a browser runs (§5.6), with
//!   the cookie-date algorithm (§5.1.1) in [`date`].
//! - [`jar`]: the storage model (§5.7) and retrieval model (§5.8), so a
//!   `Set-Cookie` can be checked for exactly what a browser would store, or why
//!   it would drop it, and what `Cookie` header it would send back.
//! - [`request`]: a server-side reader of the `Cookie` header that is the
//!   inverse of the browser's serialization (§5.8.3 step 6). It says for each
//!   piece whether a conforming browser could have sent it, and when a piece is
//!   ambiguous (a nameless cookie whose value holds `=` looks like a named one).
//! - [`prefix`]: the `__Secure-` and `__Host-` rules (§4.1.3, §5.4, §5.7
//!   steps 20 to 22), case-insensitive as browsers apply them.
//! - [`build`]: a `Set-Cookie` writer that only produces the server grammar of
//!   §4.1.1 and refuses prefixed cookies a browser would reject; [`lint`] checks a
//!   header someone else wrote.
//! - [`models`] and [`desync`]: models of how ten server stacks read a `Cookie`
//!   header (Go, Python, Django, Flask, Express, PHP, Rack, Tomcat, Rust), each
//!   checked against the real implementation, and a detector for headers they do
//!   not read the same way.
//!
//! `no_std` + `alloc`. The `std` feature (default) only adds the command line tool.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod build;
pub mod date;
pub mod desync;
pub mod jar;
pub mod lint;
pub mod models;
pub mod prefix;
pub mod request;
pub mod set_cookie;
mod text;

pub use jar::Jar;
pub use set_cookie::SetCookie;
