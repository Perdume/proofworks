//! # zipkit
//!
//! A ZIP toolkit with **zero dependencies**, `#![no_std]` + `alloc`, and
//! `#![forbid(unsafe_code)]`; it builds for `wasm32-unknown-unknown` as is.
//!
//! | module | what |
//! |---|---|
//! | [`read`] | end record (with comment), ZIP64 locator/record, central directory, local headers, data descriptors, extra fields `0x0001` (ZIP64), `0x7075` (Info-ZIP Unicode Path), `0x5455` (timestamps); self-extractor prefixes; refuses overlapping entries |
//! | [`rewrite`] | **name-only rewrite**: new headers around the original data bytes (copied untouched, so CRC-32s and encryption survive), offsets recomputed, ZIP64 when needed |
//! | [`write`] | in-memory writer: stored / deflate / auto, ZIP64 when needed, deterministic |
//! | [`deflate`] | raw DEFLATE encoder, levels 1..=9 (LZ77 + lazy matching, stored/fixed/dynamic blocks) |
//! | [`inflate`] | raw DEFLATE decoder with an output limit; accepts what zlib accepts |
//! | [`crc32`] | CRC-32 (IEEE), equal to `zlib.crc32` |
//! | [`cp437`] | the ZIP default name encoding |
//!
//! Nothing here interprets name bytes beyond the flags: deciding whether a
//! name without bit 11 is UTF-8, CP949 or CP437 is the job of the caller (the
//! `zipfix` product crate does it for Korean names).
//!
//! ```
//! use zipkit::write::{Writer, FileOptions};
//! use zipkit::read::Archive;
//! let mut w = Writer::new();
//! w.add_file("보고서.txt".as_bytes(), b"hello hello hello", &FileOptions::default()).unwrap();
//! let zip = w.finish(b"");
//! let a = Archive::open(&zip[..]).unwrap();
//! assert_eq!(a.entries[0].name, "보고서.txt".as_bytes());
//! assert_eq!(a.extract(&zip[..], &a.entries[0], 1 << 20).unwrap(), b"hello hello hello");
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cp437;
pub mod crc32;
pub mod deflate;
pub mod inflate;
pub mod read;
pub mod rewrite;
pub mod write;

/// Everything that can go wrong reading or writing an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No end-of-central-directory record: not a ZIP archive.
    NotZip,
    /// The input ends before a structure it promises.
    Truncated(&'static str),
    /// A structure is malformed (the text says which).
    Corrupt(&'static str),
    /// Two entries share bytes (zip-bomb shape; readers disagree on such files).
    Overlap,
    /// A feature this crate does not handle (multi-disk, a compression method, encryption).
    Unsupported(&'static str),
    /// A caller limit was reached.
    Limit(&'static str),
    /// Entry data failed to inflate.
    Inflate(inflate::InflateError),
    /// Entry data does not match its CRC-32.
    Crc {
        /// From the header.
        expected: u32,
        /// Of the data.
        got: u32,
    },
    /// The call was used wrongly.
    Usage(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotZip => f.write_str("not a ZIP archive (no end-of-central-directory record)"),
            Error::Truncated(w) => write!(f, "truncated: {w}"),
            Error::Corrupt(w) => write!(f, "corrupt: {w}"),
            Error::Overlap => f.write_str("entries overlap (zip bomb or ambiguous archive)"),
            Error::Unsupported(w) => write!(f, "unsupported: {w}"),
            Error::Limit(w) => write!(f, "limit: {w}"),
            Error::Inflate(e) => write!(f, "{e}"),
            Error::Crc { expected, got } => {
                write!(f, "CRC-32 mismatch: header {expected:08x}, data {got:08x}")
            }
            Error::Usage(w) => write!(f, "usage: {w}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

#[inline]
pub(crate) fn le16(b: &[u8], p: usize) -> u16 {
    u16::from_le_bytes([b[p], b[p + 1]])
}
#[inline]
pub(crate) fn le32(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]])
}
#[inline]
pub(crate) fn le64(b: &[u8], p: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[p..p + 8]);
    u64::from_le_bytes(a)
}
