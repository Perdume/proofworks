//! # tarsync: reject-if-ambiguous tar verification
//!
//! Tar readers disagree. GNU tar, CPython `tarfile`, Go `archive/tar`, tar-rs
//! and node-tar read the same bytes as different member lists when headers
//! use the corners of the format: signed checksums, pax records that
//! contradict the header, GNU long names mixed with pax, links with data,
//! zero blocks in the middle, and more. A scanner that reads an upload one
//! way and an extractor that reads it another way is a security bug; tar
//! has had a steady stream of them (CVE-2025-62518, CVE-2026-32766,
//! CVE-2026-33055, CVE-2026-53655).
//!
//! `tarsync` accepts an archive only if it stays inside a canonical subset
//! on which those readers agree, and then gives you that one reading.
//! Every rejection names a [`Rule`] with a stable code.
//!
//! ```
//! let tar = tarsync::testdata::simple();
//! let canon = tarsync::verify(&tar).expect("canonical archive");
//! assert_eq!(canon.members[0].path, "hello.txt");
//! assert_eq!(canon.data(&tar, &canon.members[0]), b"hello\n");
//! ```
//!
//! What "agree" means and how it is checked: every accepted archive is read
//! identically (kind, path, link target, size, permission bits, content
//! hash, uid, gid, device numbers; not mtime) by all six pinned reader
//! builds, without errors. The crate's `make verify` checks this exhaustively
//! over a finite space of 181,382 archives against executable models of the
//! six readers (which must reproduce 185,610 recorded verdicts of the real
//! readers), and replays a recorded differential run of the real readers
//! over generated archives; `make verify-full` re-runs the real readers.
//! See `crates/tarsync/README.md`.
//!
//! `no_std` + `alloc`, no dependencies, no `unsafe`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod header;
mod pax;
mod rules;
mod verify;

pub mod gz;
#[cfg(feature = "std")]
mod reader;
#[doc(hidden)]
pub mod testdata;

pub use header::Format;
pub use rules::{Ambiguity, Field, Rule};
pub use verify::{normalize, Event, Verifier, MAX_META};
#[cfg(feature = "std")]
pub use reader::Reader;

use alloc::string::String;
use alloc::vec::Vec;

/// Size of one tar block.
pub const BLOCK: usize = 512;

/// Member kinds tarsync accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    Hardlink,
    CharDevice,
    BlockDevice,
    Fifo,
}

impl Kind {
    /// One-letter code: `F D S H C B P`.
    pub const fn letter(self) -> char {
        match self {
            Kind::File => 'F',
            Kind::Directory => 'D',
            Kind::Symlink => 'S',
            Kind::Hardlink => 'H',
            Kind::CharDevice => 'C',
            Kind::BlockDevice => 'B',
            Kind::Fifo => 'P',
        }
    }

    /// The `st_mode` file-type bits a writer may put above the permissions.
    pub const fn mode_bits(self) -> u64 {
        match self {
            Kind::File | Kind::Hardlink => 0o100000,
            Kind::Directory => 0o040000,
            Kind::Symlink => 0o120000,
            Kind::CharDevice => 0o020000,
            Kind::BlockDevice => 0o060000,
            Kind::Fifo => 0o010000,
        }
    }
}

/// One member, as every supported reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub kind: Kind,
    /// Path as stored (pax `path`, GNU long name, or `prefix/name`).
    pub path: String,
    /// Link target for hard and symbolic links, else empty.
    pub link: String,
    /// Data size in bytes (0 for everything but files).
    pub size: u64,
    /// Permission bits (`& 0o7777`).
    pub mode: u32,
    pub uid: u64,
    pub gid: u64,
    /// Whole seconds since the epoch: the pax `mtime` if present, else the
    /// header field. Not part of the agreement guarantee: tar-rs ignores pax
    /// `mtime`, and CPython writes the header as the rounded pax value.
    pub mtime: u64,
    pub uname: String,
    pub gname: String,
    pub devmajor: u64,
    pub devminor: u64,
    /// Offset of the member's first header block (its first extension header, if any).
    pub header_offset: u64,
    /// Offset of the member's data.
    pub data_offset: u64,
}

/// Policy checks on top of the ambiguity rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Reject backslashes in paths and link targets (P01).
    pub portable: bool,
    /// Reject two members with the same normalized path (P02).
    pub duplicates: bool,
    /// Reject hard links to anything but an earlier file of the archive, and
    /// members below an earlier symlink (P03, P04).
    pub links: bool,
}

impl Policy {
    /// Ambiguity rules plus all policy rules. The default.
    pub const STRICT: Policy = Policy { portable: true, duplicates: true, links: true };
    /// Only the rules about parser disagreement.
    pub const AMBIGUITY_ONLY: Policy = Policy { portable: false, duplicates: false, links: false };
}

impl Default for Policy {
    fn default() -> Self {
        Policy::STRICT
    }
}

/// The single reading of an accepted archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canonical {
    pub members: Vec<Member>,
    /// Offset of the end-of-archive marker.
    pub end_offset: u64,
}

impl Canonical {
    /// The data of `m` inside the verified archive bytes.
    pub fn data<'a>(&self, archive: &'a [u8], m: &Member) -> &'a [u8] {
        let a = m.data_offset as usize;
        &archive[a..a + m.size as usize]
    }
}

/// Verify an uncompressed tar archive with [`Policy::STRICT`].
pub fn verify(archive: &[u8]) -> Result<Canonical, Ambiguity> {
    verify_with(archive, Policy::STRICT)
}

/// Verify an uncompressed tar archive.
pub fn verify_with(archive: &[u8], policy: Policy) -> Result<Canonical, Ambiguity> {
    let mut v = Verifier::new(policy);
    let mut members = Vec::new();
    let whole = archive.len() / BLOCK * BLOCK;
    let mut end_offset = None;
    while (v.offset() as usize) < whole {
        let i = v.offset() as usize;
        if let Some(left) = v.data_left() {
            let bytes = left.div_ceil(BLOCK as u64) * BLOCK as u64;
            if (i as u64) + bytes > whole as u64 {
                return Err(Ambiguity::at(Rule::TruncatedData, i as u64 - BLOCK as u64));
            }
            v.skip_data();
            continue;
        }
        if v.at_end() {
            for (k, b) in archive[i..whole].chunks_exact(BLOCK).enumerate() {
                let b: &[u8; BLOCK] = b.try_into().expect("whole block");
                if header::looks_like_header(b) {
                    return Err(Ambiguity::at(Rule::DataAfterEnd, (i + k * BLOCK) as u64));
                }
            }
            break;
        }
        let block: &[u8; BLOCK] = archive[i..i + BLOCK].try_into().expect("whole block");
        match v.feed(block)? {
            Event::Member(m) => members.push(m),
            Event::End => end_offset = Some(i as u64 - BLOCK as u64),
            _ => {}
        }
    }
    let tail = &archive[whole..];
    if !v.at_end() {
        v.finish(tail.len(), tail.iter().all(|&c| c == 0))?;
    }
    Ok(Canonical { members, end_offset: end_offset.unwrap_or(0) })
}
