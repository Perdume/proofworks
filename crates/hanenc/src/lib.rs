//! Korean text encodings without dependencies.
//!
//! - [`detect()`]: which encoding a byte string is in (UTF-8, UTF-16 LE/BE, CP949, plain ASCII,
//!   or UTF-8 and CP949 mixed line by line), with a [`Reason`] and a [`Confidence`].
//! - [`cp949`]: the code page Windows uses for Korean (Microsoft CP949, "Unified Hangul Code"),
//!   exactly as browsers implement it (WHATWG `euc-kr`). The encoder reports every character
//!   CP949 cannot hold and lets the caller choose a [`cp949::Fallback`].
//! - [`utf8`], [`utf16`], [`cp437`]: the other codecs Korean files and ZIP names turn up in.
//! - [`normalize`]: Unicode 17.0 NFC, NFD, NFKC and NFKD (macOS file names arrive as NFD).
//! - [`winname`]: what Windows refuses in a file name, and a safe rewrite.
//!
//! The CP949 tables are generated from the WHATWG index, the normalization tables from the
//! Unicode 17.0 character database (`research/hanenc/gen_tables.py`). The gate checks all
//! 32,256 two-byte sequences and every Unicode scalar value against digests of the
//! references (see the crate README).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cp437;
pub mod cp949;
pub mod detect;
pub mod normalize;
#[rustfmt::skip]
mod tables;
pub mod utf16;
pub mod utf8;
pub mod winname;

pub use detect::{Confidence, Detection, Encoding, Reason, decode_as, detect};
pub use normalize::{UNICODE_VERSION, is_nfc, is_nfd, nfc, nfd, nfkc, nfkd};

use alloc::string::String;

/// Text decoded from bytes, with the number of malformed sequences replaced by U+FFFD.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Decoded {
    /// The text. Every malformed sequence became one U+FFFD.
    pub text: String,
    /// How many U+FFFD replacements were made.
    pub errors: usize,
    /// Byte offset of the first malformed sequence.
    pub first_error: Option<usize>,
}

impl Decoded {
    pub(crate) fn error_at(&mut self, offset: usize) {
        self.text.push('\u{FFFD}');
        self.errors += 1;
        if self.first_error.is_none() {
            self.first_error = Some(offset);
        }
    }
}
