//! # simdoc
//!
//! Find the passages that documents share: every pair of documents in a corpus, with the
//! shared passages mapped back to the original text. Built for checking whether students
//! copied from one another (the engine of the 과제 서로 베낀 곳 찾기 app), with the method
//! of MOSS: winnowing fingerprints (Schleimer, Wilkerson, Aiken, "Winnowing: Local
//! Algorithms for Document Fingerprinting", SIGMOD 2003).
//!
//! **The guarantee.** Text is normalized first (below). Every passage of at least
//! `t = w + k - 1` normalized characters (19 with the defaults `k = 12`, `w = 8`) that two
//! documents share makes them share a fingerprint, so [`Corpus::pairs`]`(1)` reports the pair
//! and the passage. Spacing and punctuation do not matter: a copied sentence with its spaces
//! removed or its commas changed is still the same normalized text. A shorter shared passage
//! may or may not be found.
//!
//! **Normalization.** Full-width ASCII to ASCII, lowercase (both optional), Unicode NFC, then
//! only letters and digits are kept (Python's `str.isalnum`, Unicode 15.1). Each normalized
//! character keeps the byte range of the original text it came from.
//!
//! **Excluded text.** The assignment, a reading passage, a form everyone fills in:
//! [`Corpus::exclude`] removes every k-gram of it from the fingerprints (removing only its
//! own fingerprints lets neighbouring windows pick other k-grams of it, and every student
//! matches every other). Shared passages are cut where excluded text begins.
//!
//! **Hashing.** `fmix64(FNV-1a 64(UTF-8 of the k-gram))`: the same input gives the same
//! fingerprints on every platform.
//!
//! ```
//! use simdoc::{Corpus, Options};
//! let mut c = Corpus::new(Options::default());
//! c.add("a", "인공지능은 인간의 일자리를 빼앗는 것이 아니라 새로운 일자리를 만든다고 생각한다.");
//! c.add("b", "나는 인공지능은 인간의 일자리를 빼앗는 것이 아니라, 새로운 일자리를 만든다고 본다.");
//! c.add("c", "인공지능 때문에 사라질 직업이 많다.");
//! let pairs = c.pairs(2);
//! assert_eq!(pairs.len(), 1);
//! assert_eq!((pairs[0].a, pairs[0].b), (0, 1));
//! assert_eq!(&c.text(1)[pairs[0].spans[0].b.clone()], "인공지능은 인간의 일자리를 빼앗는 것이 아니라, 새로운 일자리를 만든다고");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod corpus;
pub mod json;
mod norm;
#[rustfmt::skip]
mod tables;
mod winnow;

pub use corpus::{Corpus, Options, Pair, Span};
pub use tables::UNICODE_VERSION;
pub use winnow::hash_text;

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

/// The normalized text of `text` (what is compared) and the original byte range of each of
/// its characters.
///
/// ```
/// let (n, src) = simdoc::normalize("Ａ가, 나! (e\u{301})", &simdoc::Options::default());
/// assert_eq!(n, "a가나é");
/// assert_eq!(src, [0..3, 3..6, 8..11, 14..17]);
/// ```
pub fn normalize(text: &str, opts: &Options) -> (String, Vec<Range<usize>>) {
    let n = norm::normalize(text, opts.fold_case, opts.fold_width);
    (n.chars.iter().collect(), n.src.iter().map(|&(s, e)| s as usize..e as usize).collect())
}

/// Unicode NFC (15.1) of `s`; the composition step of [`normalize`], exposed for tests.
pub fn nfc(s: &str) -> String {
    norm::nfc(s)
}
