//! b64strict: base64 that has exactly one spelling for every byte string, and a map of how
//! everyone else reads it.
//!
//! * [`Codec`] ([`STANDARD`], [`STANDARD_NO_PAD`], [`URL_SAFE`], [`URL_SAFE_NO_PAD`]): RFC 4648
//!   base64 whose decoder accepts a string only if the encoder produces it (RFC 4648 §3.5
//!   canonical encoding). Decode and encode are inverse bijections; `tests/bijection.rs`
//!   proves it by exhausting every input class. Errors name the rule and the offset.
//! * Constant-time paths ([`Codec::decode_ct_slice`], [`Codec::encode_ct_slice`]) for secrets.
//! * [`model`] (feature `alloc`): executable models of the base64 decoders people actually call
//!   (Python, Go, Node.js, browsers' `atob`, Java, Ruby, PHP, Perl), each matched against the
//!   real runtime on a recorded corpus.
//! * [`lint`] (feature `alloc`): how each of those decoders reads a string, what is
//!   non-canonical about it, and how many one-character edits of it each decoder still reads as
//!   the same bytes (malleability).
//!
//! `no_std`, no dependencies, `#![forbid(unsafe_code)]`; the slice APIs need no allocator.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod codec;
mod ct;
#[cfg(feature = "alloc")]
pub mod lint;
#[cfg(feature = "alloc")]
pub mod model;

pub use codec::{
    ALL, Alphabet, Codec, DecodeError, EncodeError, ErrorKind, Padding, STANDARD, STANDARD_NO_PAD, URL_SAFE,
    URL_SAFE_NO_PAD,
};

#[doc(hidden)]
pub mod internals {
    //! Pieces exposed for the exhaustive tests; not a stable API.
    pub use crate::ct::{ct_symbol, ct_value};
}
