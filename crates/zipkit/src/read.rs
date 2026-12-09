//! ZIP reader: end record (with comment), ZIP64 locator and record, central
//! directory, local headers, data descriptors, and the extra fields that
//! matter for names and sizes. It never trusts a length it has not bounded
//! against the input, and refuses archives whose entries share bytes.

use crate::inflate::{self, InflateError};
use crate::{Error, crc32, le16, le32, le64};
use alloc::vec;
use alloc::vec::Vec;

/// Random-access bytes: a slice, or (in the CLI) a file read with `pread`.
pub trait Source {
    /// Total length in bytes.
    fn size(&self) -> u64;
    /// Fill `buf` from `offset`; `false` if that range is not all there.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool;
}

impl Source for [u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        let Ok(o) = usize::try_from(offset) else {
            return false;
        };
        match o.checked_add(buf.len()) {
            Some(end) if end <= self.len() => {
                buf.copy_from_slice(&self[o..end]);
                true
            }
            _ => false,
        }
    }
}

impl Source for Vec<u8> {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        self.as_slice().read_at(offset, buf)
    }
}

/// Caps that keep a hostile archive from costing more than its own size.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most entries accepted.
    pub max_entries: usize,
    /// Largest central directory read into memory.
    pub max_central_dir: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_entries: 1 << 20,
            max_central_dir: 256 << 20,
        }
    }
}

/// Extra field ids this crate understands.
pub mod extra_id {
    /// ZIP64 extended information.
    pub const ZIP64: u16 = 0x0001;
    /// Extended timestamp (`UT`).
    pub const TIMESTAMP: u16 = 0x5455;
    /// Info-ZIP Unicode Path (`up`): CRC-32 of the header name + UTF-8 name.
    pub const UNICODE_PATH: u16 = 0x7075;
    /// Info-ZIP Unicode Comment (`uc`).
    pub const UNICODE_COMMENT: u16 = 0x6375;
    /// WinZip AES encryption.
    pub const AES: u16 = 0x9901;
}

/// Iterate `(id, data)` over an extra-field block. A malformed tail ends the
/// iteration (as Info-ZIP and Python do); [`extra_is_well_formed`] tells.
pub fn extra_fields(extra: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut p = 0usize;
    core::iter::from_fn(move || {
        if p + 4 > extra.len() {
            return None;
        }
        let id = le16(extra, p);
        let len = le16(extra, p + 2) as usize;
        if p + 4 + len > extra.len() {
            return None;
        }
        let d = &extra[p + 4..p + 4 + len];
        p += 4 + len;
        Some((id, d))
    })
}

/// Whether an extra block is a clean sequence of `(id, len, data)` fields.
pub fn extra_is_well_formed(extra: &[u8]) -> bool {
    let mut p = 0usize;
    while p + 4 <= extra.len() {
        p += 4 + le16(extra, p + 2) as usize;
    }
    p == extra.len()
}

/// Copy of `extra` without fields whose id is in `drop`.
pub fn extra_without(extra: &[u8], drop: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(extra.len());
    let mut p = 0usize;
    while p + 4 <= extra.len() {
        let id = le16(extra, p);
        let len = le16(extra, p + 2) as usize;
        if p + 4 + len > extra.len() {
            break;
        }
        if !drop.contains(&id) {
            out.extend_from_slice(&extra[p..p + 4 + len]);
        }
        p += 4 + len;
    }
    // keep an unparseable tail as is rather than silently dropping bytes
    if p < extra.len() && !extra_is_well_formed(extra) {
        out.extend_from_slice(&extra[p..]);
    }
    out
}

/// One archive member, as the central directory and its local header say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Name bytes from the central directory (encoding depends on flags and extras).
    pub name: Vec<u8>,
    /// Name bytes from the local header (normally equal to `name`).
    pub local_name: Vec<u8>,
    /// Central-directory extra block.
    pub extra: Vec<u8>,
    /// Local-header extra block.
    pub local_extra: Vec<u8>,
    /// Entry comment.
    pub comment: Vec<u8>,
    /// "Version made by" (high byte: host system; 3 = Unix, 0 = DOS, 19 = macOS).
    pub version_made_by: u16,
    /// "Version needed to extract".
    pub version_needed: u16,
    /// Central-directory general-purpose flags (bit 0 encrypted, 3 data descriptor, 11 UTF-8).
    pub flags: u16,
    /// Local-header flags.
    pub local_flags: u16,
    /// Compression method (0 stored, 8 deflate, 99 AES, ...).
    pub method: u16,
    /// MS-DOS time and date.
    pub dos_time: u16,
    /// MS-DOS date.
    pub dos_date: u16,
    /// CRC-32 of the uncompressed data.
    pub crc32: u32,
    /// Bytes of (compressed) data in the archive.
    pub compressed_size: u64,
    /// Bytes after decompression.
    pub uncompressed_size: u64,
    /// Internal attributes.
    pub internal_attr: u16,
    /// External attributes (DOS bits low, Unix mode in the high 16 bits).
    pub external_attr: u32,
    /// Absolute offset of the local header in the source.
    pub header_offset: u64,
    /// Absolute offset of the entry's data.
    pub data_offset: u64,
    /// Bytes of data descriptor after the data (0 when absent).
    pub descriptor_len: u64,
    /// The 30-byte fixed part of the local header.
    pub local_header: [u8; 30],
}

impl Entry {
    /// Name ends with `/` (or `\`, as some Windows tools write).
    pub fn is_dir(&self) -> bool {
        matches!(self.name.last(), Some(b'/') | Some(b'\\'))
    }
    /// Encrypted (traditional PKWARE or AES).
    pub fn is_encrypted(&self) -> bool {
        self.flags & 1 != 0
    }
    /// General-purpose bit 11: the name and comment are UTF-8.
    pub fn utf8_flag(&self) -> bool {
        self.flags & 0x0800 != 0
    }
    /// Data descriptor follows the data (local bit 3).
    pub fn has_descriptor(&self) -> bool {
        self.local_flags & 0x0008 != 0
    }
    /// Host system from "version made by" (0 DOS, 3 Unix, 10 NTFS, 19 OS X).
    pub fn host(&self) -> u8 {
        (self.version_made_by >> 8) as u8
    }
    /// The Info-ZIP Unicode Path (0x7075) UTF-8 name, when present, version 1,
    /// and its CRC-32 matches the header name it was written for (the rule
    /// that makes a stale field after a rename harmless).
    pub fn unicode_path(&self) -> Option<&[u8]> {
        for extra in [&self.extra, &self.local_extra] {
            for (id, d) in extra_fields(extra) {
                if id == extra_id::UNICODE_PATH
                    && d.len() >= 5
                    && d[0] == 1
                    && le32(d, 1) == crc32::crc32(&self.name)
                {
                    return Some(&d[5..]);
                }
            }
        }
        None
    }
    /// Modification time from the extended timestamp field (Unix seconds).
    pub fn mtime_unix(&self) -> Option<u32> {
        for extra in [&self.local_extra, &self.extra] {
            for (id, d) in extra_fields(extra) {
                if id == extra_id::TIMESTAMP && d.len() >= 5 && d[0] & 1 != 0 {
                    return Some(le32(d, 1));
                }
            }
        }
        None
    }
    /// Unix permission bits, when the entry was made on a Unix-like host.
    pub fn unix_mode(&self) -> Option<u32> {
        let m = self.external_attr >> 16;
        if matches!(self.host(), 3 | 19) && m != 0 {
            Some(m)
        } else {
            None
        }
    }
    /// Absolute end of the entry's bytes (data plus descriptor).
    pub fn end(&self) -> u64 {
        self.data_offset + self.compressed_size + self.descriptor_len
    }
}

/// A parsed archive. Entries keep owned copies of their headers; data stays
/// in the [`Source`] and is read on demand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    /// Members in central-directory order.
    pub entries: Vec<Entry>,
    /// Archive comment.
    pub comment: Vec<u8>,
    /// A ZIP64 end record was present and used.
    pub zip64: bool,
    /// Bytes before the archive proper (a self-extractor stub, say).
    pub prefix: u64,
    /// Absolute offset of the central directory.
    pub cd_offset: u64,
    /// Size of the central directory.
    pub cd_size: u64,
    /// Absolute offset of the classic end record.
    pub eocd_offset: u64,
    /// Bytes after the end record and its comment.
    pub trailing: u64,
}

fn read<S: Source + ?Sized>(src: &S, off: u64, len: usize) -> Result<Vec<u8>, Error> {
    let mut v = vec![0u8; len];
    if src.read_at(off, &mut v) {
        Ok(v)
    } else {
        Err(Error::Truncated("read past end of input"))
    }
}

impl Archive {
    /// Parse with default [`Limits`].
    pub fn open<S: Source + ?Sized>(src: &S) -> Result<Archive, Error> {
        Self::open_with(src, &Limits::default())
    }

    /// Parse the archive in `src`.
    pub fn open_with<S: Source + ?Sized>(src: &S, lim: &Limits) -> Result<Archive, Error> {
        let len = src.size();
        if len < 22 {
            return Err(Error::NotZip);
        }
        let tail_len = len.min(22 + 65535) as usize;
        let tail_off = len - tail_len as u64;
        let tail = read(src, tail_off, tail_len)?;
        // the last end-record signature wins (Info-ZIP and Python both do this)
        let mut at = None;
        let mut i = tail_len - 22;
        loop {
            if &tail[i..i + 4] == b"PK\x05\x06" {
                at = Some(i);
                break;
            }
            if i == 0 {
                break;
            }
            i -= 1;
        }
        let Some(e) = at else {
            return Err(Error::NotZip);
        };
        let eocd_offset = tail_off + e as u64;
        let disk = le16(&tail, e + 4);
        let cd_disk = le16(&tail, e + 6);
        let mut count = le16(&tail, e + 10) as u64;
        let mut cd_size = le32(&tail, e + 12) as u64;
        let mut cd_off = le32(&tail, e + 16) as u64;
        let clen = le16(&tail, e + 20) as usize;
        let cend = (e + 22 + clen).min(tail_len);
        let comment = tail[e + 22..cend].to_vec();
        let trailing = (tail_len - cend) as u64;
        // ZIP64 locator right before the end record
        let mut zip64 = false;
        let mut end_of_cd = eocd_offset;
        if eocd_offset >= 20 {
            let loc = read(src, eocd_offset - 20, 20)?;
            if &loc[..4] == b"PK\x06\x07" {
                let z_disk = le32(&loc, 4);
                let mut z_off = le64(&loc, 8);
                if z_disk != 0 {
                    return Err(Error::Unsupported("multi-disk archive"));
                }
                // the record normally sits right before the locator; with a
                // prefix its recorded offset is short by the prefix length
                let ok_at = |o: u64| -> bool {
                    let mut s = [0u8; 4];
                    src.read_at(o, &mut s) && &s == b"PK\x06\x06"
                };
                if !ok_at(z_off) {
                    let guess = (eocd_offset - 20).checked_sub(56);
                    match guess {
                        Some(g) if ok_at(g) => z_off = g,
                        _ => return Err(Error::Corrupt("ZIP64 end record not found")),
                    }
                }
                let z = read(src, z_off, 56)?;
                if le32(&z, 16) != 0 || le32(&z, 20) != 0 {
                    return Err(Error::Unsupported("multi-disk archive"));
                }
                count = le64(&z, 32);
                cd_size = le64(&z, 40);
                cd_off = le64(&z, 48);
                zip64 = true;
                end_of_cd = z_off;
            }
        }
        if !zip64 && (disk != 0 || cd_disk != 0) {
            return Err(Error::Unsupported("multi-disk archive"));
        }
        // locate the central directory; a positive gap is a prefix (Info-ZIP's
        // "extra bytes at beginning or within zipfile")
        let declared_end = cd_off
            .checked_add(cd_size)
            .ok_or(Error::Corrupt("central directory size overflows"))?;
        if declared_end > end_of_cd {
            return Err(Error::Corrupt("central directory runs past the end record"));
        }
        let mut prefix = end_of_cd - declared_end;
        if cd_size > 0 && prefix > 0 {
            let mut s = [0u8; 4];
            let at_prefixed = src.read_at(cd_off + prefix, &mut s) && &s == b"PK\x01\x02";
            if !at_prefixed {
                let at_plain = src.read_at(cd_off, &mut s) && &s == b"PK\x01\x02";
                if at_plain {
                    prefix = 0;
                } else {
                    return Err(Error::Corrupt("central directory not found"));
                }
            }
        }
        let cd_abs = cd_off + prefix;
        if cd_size > lim.max_central_dir {
            return Err(Error::Limit("central directory larger than the limit"));
        }
        if count as u128 * 46 > cd_size as u128 {
            return Err(Error::Corrupt(
                "more entries than the central directory can hold",
            ));
        }
        let cd = read(src, cd_abs, cd_size as usize)?;
        let mut entries = Vec::new();
        let mut p = 0usize;
        while p < cd.len() {
            if p + 46 > cd.len() || &cd[p..p + 4] != b"PK\x01\x02" {
                return Err(Error::Corrupt("bad central directory header"));
            }
            if entries.len() >= lim.max_entries {
                return Err(Error::Limit("more entries than the limit"));
            }
            let nl = le16(&cd, p + 28) as usize;
            let el = le16(&cd, p + 30) as usize;
            let cl = le16(&cd, p + 32) as usize;
            if p + 46 + nl + el + cl > cd.len() {
                return Err(Error::Corrupt("central directory header runs past its end"));
            }
            let h = &cd[p..p + 46];
            let name = cd[p + 46..p + 46 + nl].to_vec();
            let extra = cd[p + 46 + nl..p + 46 + nl + el].to_vec();
            let ecomment = cd[p + 46 + nl + el..p + 46 + nl + el + cl].to_vec();
            let mut csize = le32(h, 20) as u64;
            let mut usize_ = le32(h, 24) as u64;
            let mut disk_start = le16(h, 34) as u32;
            let mut off = le32(h, 42) as u64;
            if usize_ == 0xFFFF_FFFF
                || csize == 0xFFFF_FFFF
                || off == 0xFFFF_FFFF
                || disk_start == 0xFFFF
            {
                let z = extra_fields(&extra)
                    .find(|(id, _)| *id == extra_id::ZIP64)
                    .map(|(_, d)| d);
                let mut zp = 0usize;
                let mut take8 = |want: bool, v: &mut u64| -> Result<(), Error> {
                    if want {
                        let d = z.ok_or(Error::Corrupt("ZIP64 extra field missing"))?;
                        if zp + 8 > d.len() {
                            return Err(Error::Corrupt("ZIP64 extra field too short"));
                        }
                        *v = le64(d, zp);
                        zp += 8;
                    }
                    Ok(())
                };
                take8(usize_ == 0xFFFF_FFFF, &mut usize_)?;
                take8(csize == 0xFFFF_FFFF, &mut csize)?;
                take8(off == 0xFFFF_FFFF, &mut off)?;
                if disk_start == 0xFFFF {
                    let d = z.ok_or(Error::Corrupt("ZIP64 extra field missing"))?;
                    if zp + 4 > d.len() {
                        return Err(Error::Corrupt("ZIP64 extra field too short"));
                    }
                    disk_start = le32(d, zp);
                }
            }
            if disk_start != 0 {
                return Err(Error::Unsupported("multi-disk archive"));
            }
            let header_offset = off
                .checked_add(prefix)
                .ok_or(Error::Corrupt("offset overflows"))?;
            entries.push(Entry {
                name,
                local_name: Vec::new(),
                extra,
                local_extra: Vec::new(),
                comment: ecomment,
                version_made_by: le16(h, 4),
                version_needed: le16(h, 6),
                flags: le16(h, 8),
                local_flags: 0,
                method: le16(h, 10),
                dos_time: le16(h, 12),
                dos_date: le16(h, 14),
                crc32: le32(h, 16),
                compressed_size: csize,
                uncompressed_size: usize_,
                internal_attr: le16(h, 36),
                external_attr: le32(h, 38),
                header_offset,
                data_offset: 0,
                descriptor_len: 0,
                local_header: [0; 30],
            });
            p += 46 + nl + el + cl;
        }
        let declared_ok = if zip64 {
            entries.len() as u64 == count
        } else {
            entries.len() as u64 & 0xFFFF == count
        };
        if !declared_ok {
            return Err(Error::Corrupt("entry count disagrees with the end record"));
        }
        // local headers
        for en in entries.iter_mut() {
            let lh = read(src, en.header_offset, 30)?;
            if &lh[..4] != b"PK\x03\x04" {
                return Err(Error::Corrupt("local header missing"));
            }
            let nl = le16(&lh, 26) as usize;
            let el = le16(&lh, 28) as usize;
            let ne = read(src, en.header_offset + 30, nl + el)?;
            en.local_name = ne[..nl].to_vec();
            en.local_extra = ne[nl..].to_vec();
            en.local_flags = le16(&lh, 6);
            en.local_header.copy_from_slice(&lh);
            en.data_offset = en.header_offset + 30 + (nl + el) as u64;
            let data_end = en
                .data_offset
                .checked_add(en.compressed_size)
                .ok_or(Error::Corrupt("size overflows"))?;
            if data_end > cd_abs {
                return Err(Error::Truncated(
                    "entry data runs into the central directory",
                ));
            }
            if en.local_flags & 8 != 0 {
                let z64 = extra_fields(&en.local_extra).any(|(id, _)| id == extra_id::ZIP64)
                    || en.compressed_size >= 0xFFFF_FFFF
                    || en.uncompressed_size >= 0xFFFF_FFFF;
                let mut sig = [0u8; 4];
                let has_sig = src.read_at(data_end, &mut sig) && &sig == b"PK\x07\x08";
                let want = if has_sig { 4 } else { 0 } + 4 + if z64 { 16 } else { 8 };
                en.descriptor_len = want.min(cd_abs - data_end);
            }
        }
        // no two entries may share bytes (overlapping entries are the shape of
        // non-recursive zip bombs, and of archives two readers see differently)
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_unstable_by_key(|&i| entries[i].header_offset);
        for w in order.windows(2) {
            if entries[w[0]].end() > entries[w[1]].header_offset {
                return Err(Error::Overlap);
            }
        }
        Ok(Archive {
            entries,
            comment,
            zip64,
            prefix,
            cd_offset: cd_abs,
            cd_size,
            eocd_offset,
            trailing,
        })
    }

    /// The stored (possibly compressed, possibly encrypted) bytes of `entry`.
    pub fn raw<S: Source + ?Sized>(&self, src: &S, entry: &Entry) -> Result<Vec<u8>, Error> {
        let n = usize::try_from(entry.compressed_size)
            .map_err(|_| Error::Limit("entry larger than memory"))?;
        read(src, entry.data_offset, n)
    }

    /// Decompress `entry` (stored or deflate), checking size and CRC-32. The
    /// result may not exceed `max_out` bytes, whatever the header claims.
    pub fn extract<S: Source + ?Sized>(
        &self,
        src: &S,
        entry: &Entry,
        max_out: usize,
    ) -> Result<Vec<u8>, Error> {
        if entry.is_encrypted() {
            return Err(Error::Unsupported("encrypted entry"));
        }
        if entry.uncompressed_size > max_out as u64 {
            return Err(Error::Limit("entry larger than the limit"));
        }
        let raw = self.raw(src, entry)?;
        let data = match entry.method {
            0 => raw,
            8 => inflate::inflate(&raw, max_out).map_err(|e| match e {
                InflateError::TooLarge => Error::Limit("entry larger than the limit"),
                e => Error::Inflate(e),
            })?,
            _ => return Err(Error::Unsupported("compression method")),
        };
        if data.len() as u64 != entry.uncompressed_size {
            return Err(Error::Corrupt("size differs from the header"));
        }
        let got = crc32::crc32(&data);
        if got != entry.crc32 {
            return Err(Error::Crc {
                expected: entry.crc32,
                got,
            });
        }
        Ok(data)
    }

    /// Index of the first entry whose central-directory name is `name`.
    pub fn find(&self, name: &[u8]) -> Option<usize> {
        self.entries.iter().position(|e| e.name == name)
    }
}
