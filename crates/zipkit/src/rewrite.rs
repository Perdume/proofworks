//! Name-only rewrite: new local headers and central directory around the
//! original data bytes, which are copied untouched (so CRC-32s stay valid
//! and encrypted members keep working).
//!
//! The result is a [`Plan`]: a list of new header bytes and byte ranges to
//! copy from the source. [`Plan::assemble`] builds it in memory; the CLI
//! streams it from a file, so multi-gigabyte ZIP64 archives need no RAM.

use crate::Error;
use crate::read::{Archive, Source, extra_id, extra_without};
use crate::write::end_records;
use alloc::vec::Vec;

/// What to do with one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Keep the entry exactly as it is (headers re-emitted with new offsets).
    Keep,
    /// Leave the entry out.
    Drop,
    /// Give the entry a new name. `utf8` sets general-purpose bit 11 (or
    /// clears it). The stale Info-ZIP Unicode Path field is removed.
    Rename {
        /// New name bytes (written to both headers).
        name: Vec<u8>,
        /// Mark the name as UTF-8.
        utf8: bool,
    },
}

/// One piece of the output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// New bytes.
    Bytes(Vec<u8>),
    /// Copy `len` bytes from `offset` of the source.
    Copy {
        /// Absolute source offset.
        offset: u64,
        /// Length.
        len: u64,
    },
}

/// The rewritten archive, as pieces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// In output order.
    pub pieces: Vec<Piece>,
    /// Total output size.
    pub size: u64,
}

impl Plan {
    fn bytes(&mut self, b: Vec<u8>) {
        self.size += b.len() as u64;
        self.pieces.push(Piece::Bytes(b));
    }
    fn copy(&mut self, offset: u64, len: u64) {
        if len > 0 {
            self.size += len;
            self.pieces.push(Piece::Copy { offset, len });
        }
    }

    /// Build the whole output in memory.
    pub fn assemble<S: Source + ?Sized>(&self, src: &S) -> Result<Vec<u8>, Error> {
        let n =
            usize::try_from(self.size).map_err(|_| Error::Limit("output larger than memory"))?;
        let mut out = Vec::with_capacity(n);
        for p in &self.pieces {
            match p {
                Piece::Bytes(b) => out.extend_from_slice(b),
                Piece::Copy { offset, len } => {
                    let start = out.len();
                    out.resize(start + *len as usize, 0);
                    if !src.read_at(*offset, &mut out[start..]) {
                        return Err(Error::Truncated("read past end of input"));
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Options for [`rewrite`].
#[derive(Clone, Debug, Default)]
pub struct RewriteOptions {
    /// Replace the archive comment (`None` keeps it).
    pub comment: Option<Vec<u8>>,
    /// Always write ZIP64 end records.
    pub force_zip64: bool,
    /// Re-label the host system recorded in "version made by".
    pub host: Host,
}

/// Which host system an entry claims to come from. Readers decide from it how
/// to decode a name without the UTF-8 flag and how to read the attributes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Host {
    /// Leave it.
    #[default]
    Keep,
    /// Entries made on FAT, HPFS, NTFS or VFAT become Unix-made, with the
    /// equivalent mode (`0o644`/`0o755`, read-only bit kept) in the high
    /// attribute bits. Use it for UTF-8 names: Info-ZIP UnZip applies its OEM
    /// code-page translation to FAT-made names even when bit 11 says UTF-8 on
    /// some builds (Debian's 6.0 lists Java's `보고서/` as `ы│┤ъ│аьДЬ/` and
    /// extracts files under that name), and leaves Unix-made names alone.
    Unix,
    /// Every entry becomes FAT-made (DOS directory and read-only bits filled
    /// in from a Unix mode). Use it for names in a DOS code page such as CP949,
    /// so that `unzip -O cp949` and other OEM-aware readers decode them.
    Dos,
}

/// `(version made by, external attributes)` of an entry re-labelled as made
/// on Unix (see [`Host::Unix`]); entries from other hosts are returned as is.
pub fn unix_host(made_by: u16, external: u32, is_dir: bool) -> (u16, u32) {
    let host = (made_by >> 8) as u8;
    if !matches!(host, 0 | 6 | 10 | 14) {
        return (made_by, external);
    }
    let mut ext = external;
    if ext >> 16 == 0 {
        let dir = is_dir || ext & 0x10 != 0;
        let ro = ext & 0x01 != 0;
        let mode: u32 = match (dir, ro) {
            (true, false) => 0o040755,
            (true, true) => 0o040555,
            (false, false) => 0o100644,
            (false, true) => 0o100444,
        };
        ext |= mode << 16;
    }
    ((3 << 8) | (made_by & 0xff), ext)
}

/// `(version made by, external attributes)` of an entry re-labelled as made
/// on FAT (see [`Host::Dos`]).
pub fn dos_host(made_by: u16, external: u32, is_dir: bool) -> (u16, u32) {
    let mut ext = external;
    let mode = ext >> 16;
    if matches!((made_by >> 8) as u8, 3 | 19) && mode != 0 {
        if mode & 0o170000 == 0o040000 {
            ext |= 0x10;
        }
        if mode & 0o200 == 0 {
            ext |= 0x01;
        }
    }
    if is_dir {
        ext |= 0x10;
    }
    (made_by & 0xff, ext)
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Plan a rewrite of `archive` with one [`Edit`] per entry. Bytes before the
/// archive (a self-extractor stub) and after its end record are not kept.
pub fn rewrite(archive: &Archive, edits: &[Edit], opt: &RewriteOptions) -> Result<Plan, Error> {
    if edits.len() != archive.entries.len() {
        return Err(Error::Usage("one edit per entry"));
    }
    let mut plan = Plan::default();
    let mut central = Vec::new();
    let mut count = 0u64;
    for (en, ed) in archive.entries.iter().zip(edits) {
        let (name, local_name, flags, local_flags, renamed) = match ed {
            Edit::Drop => continue,
            Edit::Keep => (
                en.name.clone(),
                en.local_name.clone(),
                en.flags,
                en.local_flags,
                false,
            ),
            Edit::Rename { name, utf8 } => {
                let set = |f: u16| if *utf8 { f | 0x0800 } else { f & !0x0800 };
                (
                    name.clone(),
                    name.clone(),
                    set(en.flags),
                    set(en.local_flags),
                    true,
                )
            }
        };
        if name.len() > 0xFFFF {
            return Err(Error::Limit("name longer than 65535 bytes"));
        }
        let offset = plan.size;
        // local header: the original fixed part, new flags and name, extras
        // minus a stale Unicode Path
        let lextra = if renamed {
            extra_without(&en.local_extra, &[extra_id::UNICODE_PATH])
        } else {
            en.local_extra.clone()
        };
        if lextra.len() > 0xFFFF {
            return Err(Error::Limit("extra field too long"));
        }
        let mut lh = Vec::with_capacity(30 + local_name.len() + lextra.len());
        lh.extend_from_slice(&en.local_header[..6]);
        put16(&mut lh, local_flags);
        lh.extend_from_slice(&en.local_header[8..26]);
        put16(&mut lh, local_name.len() as u16);
        put16(&mut lh, lextra.len() as u16);
        lh.extend_from_slice(&local_name);
        lh.extend_from_slice(&lextra);
        plan.bytes(lh);
        plan.copy(en.data_offset, en.compressed_size);
        if en.has_descriptor() {
            // regenerate from the central directory's (authoritative) values,
            // in the width the local header implies
            let z64 = crate::read::extra_fields(&en.local_extra)
                .any(|(id, _)| id == extra_id::ZIP64)
                || en.compressed_size >= 0xFFFF_FFFF
                || en.uncompressed_size >= 0xFFFF_FFFF;
            let mut d = Vec::with_capacity(24);
            put32(&mut d, 0x0807_4b50);
            put32(&mut d, en.crc32);
            if z64 {
                put64(&mut d, en.compressed_size);
                put64(&mut d, en.uncompressed_size);
            } else {
                put32(&mut d, en.compressed_size as u32);
                put32(&mut d, en.uncompressed_size as u32);
            }
            plan.bytes(d);
        }
        // central header
        let mut z = Vec::new();
        let big_u = en.uncompressed_size >= 0xFFFF_FFFF;
        let big_c = en.compressed_size >= 0xFFFF_FFFF;
        let big_o = offset >= 0xFFFF_FFFF;
        if big_u {
            put64(&mut z, en.uncompressed_size);
        }
        if big_c {
            put64(&mut z, en.compressed_size);
        }
        if big_o {
            put64(&mut z, offset);
        }
        let mut drop: Vec<u16> = Vec::from([extra_id::ZIP64]);
        if renamed {
            drop.push(extra_id::UNICODE_PATH);
        }
        let mut cextra = Vec::new();
        if !z.is_empty() {
            put16(&mut cextra, 0x0001);
            put16(&mut cextra, z.len() as u16);
            cextra.extend_from_slice(&z);
        }
        cextra.extend_from_slice(&extra_without(&en.extra, &drop));
        if cextra.len() > 0xFFFF {
            return Err(Error::Limit("extra field too long"));
        }
        let needed = if z.is_empty() {
            en.version_needed
        } else {
            en.version_needed.max(45)
        };
        let dir = name.last() == Some(&b'/');
        let (made_by, external) = match opt.host {
            Host::Keep => (en.version_made_by, en.external_attr),
            Host::Unix => unix_host(en.version_made_by, en.external_attr, dir),
            Host::Dos => dos_host(en.version_made_by, en.external_attr, dir),
        };
        let c = &mut central;
        put32(c, 0x0201_4b50);
        put16(c, made_by);
        put16(c, needed);
        put16(c, flags);
        put16(c, en.method);
        put16(c, en.dos_time);
        put16(c, en.dos_date);
        put32(c, en.crc32);
        put32(
            c,
            if big_c {
                0xFFFF_FFFF
            } else {
                en.compressed_size as u32
            },
        );
        put32(
            c,
            if big_u {
                0xFFFF_FFFF
            } else {
                en.uncompressed_size as u32
            },
        );
        put16(c, name.len() as u16);
        put16(c, cextra.len() as u16);
        put16(c, en.comment.len() as u16);
        put16(c, 0);
        put16(c, en.internal_attr);
        put32(c, external);
        put32(c, if big_o { 0xFFFF_FFFF } else { offset as u32 });
        c.extend_from_slice(&name);
        c.extend_from_slice(&cextra);
        c.extend_from_slice(&en.comment);
        count += 1;
    }
    let cd_off = plan.size;
    let cd_size = central.len() as u64;
    let mut tail = central;
    let comment = opt.comment.as_deref().unwrap_or(&archive.comment);
    let mut endbuf = Vec::new();
    end_records(
        &mut endbuf,
        cd_off + cd_size,
        count,
        cd_size,
        cd_off,
        comment,
        opt.force_zip64,
    );
    tail.extend_from_slice(&endbuf);
    plan.bytes(tail);
    Ok(plan)
}
