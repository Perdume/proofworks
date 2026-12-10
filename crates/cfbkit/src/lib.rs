//! # cfbkit
//!
//! Reads and writes Microsoft Compound File Binary containers (MS-CFB, also
//! called OLE2 or "structured storage"): the box that holds old Excel `.xls`
//! (BIFF8), old Word `.doc`, PowerPoint `.ppt`, password-protected Office files
//! (an encrypted `.xlsx` is a CFB holding `EncryptionInfo` and
//! `EncryptedPackage`) and Hangul `.hwp` (HWP 5.0).
//!
//! The crate only handles the box: a map from stream path to bytes. What the
//! streams mean is left to the format engines that sit on top of it.
//!
//! ```
//! # fn demo() -> Result<(), cfbkit::Error> {
//! let file = cfbkit::write(&[
//!     ("Workbook", &b"BIFF8 records"[..]),
//!     ("\u{5}SummaryInformation", &b"properties"[..]),
//!     ("Storage/Inner", &b"nested"[..]),
//! ])?;
//! let cfb = cfbkit::Cfb::open(&file)?;
//! for (path, len) in cfb.streams() {
//!     println!("{len:>8} {path}");
//! }
//! assert_eq!(cfb.read("Storage/Inner")?, b"nested");
//! # Ok(()) }
//! ```
//!
//! ## Reading
//!
//! [`Cfb::open`] reads version 3 (512-byte sectors) and version 4 (4096-byte
//! sectors) files, the DIFAT chain of large files, the FAT, the mini FAT and the
//! mini stream that holds streams under 4096 bytes, and the directory tree with
//! storages inside storages. A stream is named by its storage path joined with
//! `/`, such as `\u{6}DataSpaces/DataSpaceMap`.
//!
//! Damage never panics and never makes the reader allocate more than the input
//! holds. A loop in a sector chain, a sector outside the file, two chains that
//! claim the same sector and a declared size the chain cannot hold are all
//! reported as an [`Error`]. Damage to the parts every stream needs (header,
//! FAT, directory) makes [`Cfb::open`] fail; damage to one stream only marks that
//! stream ([`Entry::damage`]) so the rest of the file can still be read.
//!
//! ## Writing
//!
//! [`write`] and [`Builder`] write version 3 files: the directory of each storage
//! is a red-black tree sorted the way the specification compares names (shorter
//! first, then by upper-cased UTF-16), streams under 4096 bytes go into the mini
//! stream, and files over about 6.8 MiB get DIFAT sectors. The output depends
//! only on the streams, storages and metadata given, never on their order or on
//! the clock, so the same input always gives the same bytes.
//!
//! Everything follows the public specification \[MS-CFB\] "Compound File Binary
//! File Format" (Microsoft Open Specifications, version 10.0 and earlier).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod name;
mod read;
mod write;

pub use name::compare_names;
pub use read::{Cfb, Entry, Kind, MAX_DEPTH};
pub use write::{Builder, Meta, rewrite, write};

/// Which part of the file a sector-chain error was found in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The DIFAT chain that lists FAT sectors past the first 109.
    Difat,
    /// The FAT sectors themselves.
    Fat,
    /// The directory (the list of storages and streams).
    Directory,
    /// The mini FAT that chains the 64-byte mini sectors.
    MiniFat,
    /// The mini stream that holds the small streams.
    MiniStream,
    /// One stream's own data.
    Stream,
}

impl Part {
    fn label(self) -> &'static str {
        match self {
            Part::Difat => "DIFAT",
            Part::Fat => "FAT",
            Part::Directory => "directory",
            Part::MiniFat => "mini FAT",
            Part::MiniStream => "mini stream",
            Part::Stream => "stream",
        }
    }
}

/// Why a file could not be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The input does not start with the compound file signature.
    NotCfb,
    /// A header field is impossible (sector size, FAT count, file too short).
    BadHeader(&'static str),
    /// A sector chain comes back to a sector it already used.
    Loop(Part),
    /// A sector chain names a sector beyond the end of the file or the FAT.
    OutOfRange(Part),
    /// A sector already belongs to another chain (overlapping chains).
    Overlap(Part),
    /// A chain, or the file, ends before the size it must hold (a false size).
    Short(Part),
    /// The directory tree is damaged (a loop, a bad name, an impossible entry).
    BadDirectory(&'static str),
    /// No storage or stream has this path.
    NotFound,
    /// The path names a storage, not a stream.
    NotAStream,
    /// Writing: a name is empty, longer than 31 UTF-16 units or holds a
    /// character the format forbids (`/ \ : !` or NUL).
    BadName(&'static str),
    /// Writing: the same path is given twice, is both a stream and a storage,
    /// or differs from another only in letter case.
    Conflict(&'static str),
    /// Writing: a stream over 2 GiB, or a file the format cannot address.
    TooLarge,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotCfb => f.write_str("not a compound file (CFB/OLE2)"),
            Error::BadHeader(why) => write!(f, "damaged compound file header: {why}"),
            Error::Loop(p) => write!(f, "damaged compound file: the {} sector chain loops", p.label()),
            Error::OutOfRange(p) => {
                write!(f, "damaged compound file: the {} sector chain points outside the file", p.label())
            }
            Error::Overlap(p) => {
                write!(f, "damaged compound file: the {} sector chain shares a sector with another chain", p.label())
            }
            Error::Short(p) => {
                write!(f, "damaged compound file: the {} is shorter than its declared size", p.label())
            }
            Error::BadDirectory(why) => write!(f, "damaged compound file directory: {why}"),
            Error::NotFound => f.write_str("no such stream or storage"),
            Error::NotAStream => f.write_str("the path names a storage, not a stream"),
            Error::BadName(why) => write!(f, "invalid name: {why}"),
            Error::Conflict(why) => write!(f, "conflicting paths: {why}"),
            Error::TooLarge => f.write_str("too large for a version 3 compound file"),
        }
    }
}

#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Reads every stream of a compound file as `(path, bytes)` pairs, in directory
/// order. Fails if the file or any stream is damaged.
pub fn read_all(data: &[u8]) -> Result<alloc::vec::Vec<(alloc::string::String, alloc::vec::Vec<u8>)>, Error> {
    let cfb = Cfb::open(data)?;
    let mut out = alloc::vec::Vec::new();
    for i in 0..cfb.entries().len() {
        if cfb.entries()[i].kind() == Kind::Stream {
            out.push((cfb.path(i), cfb.read_entry(i)?));
        }
    }
    Ok(out)
}

/// True when `data` starts with the compound file signature.
pub fn is_cfb(data: &[u8]) -> bool {
    data.len() >= 8 && data[..8] == read::SIGNATURE
}
