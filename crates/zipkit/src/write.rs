//! In-memory ZIP writer: stored or deflated members, sizes known up front (no
//! data descriptors), ZIP64 records only when a size, offset or count needs
//! them. Deterministic: the same calls give the same bytes.

use crate::deflate::deflate;
use crate::{Error, crc32};
use alloc::vec::Vec;

/// How a member's data is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// No compression.
    Stored,
    /// DEFLATE at this level (1..=9).
    Deflate(u8),
    /// DEFLATE, falling back to stored when that is not smaller, and stored
    /// outright for names that are already compressed (`.jpg`, `.zip`, ...).
    Auto(u8),
}

/// Per-member options.
#[derive(Clone, Debug)]
pub struct FileOptions {
    /// Compression.
    pub method: Method,
    /// Set general-purpose bit 11 (the name is UTF-8). Writers should set it
    /// for any non-ASCII UTF-8 name; it is harmless for ASCII.
    pub utf8: bool,
    /// MS-DOS time and date (default 1980-01-01 00:00, for reproducible output).
    pub dos_time: u16,
    /// MS-DOS date.
    pub dos_date: u16,
    /// Unix seconds for an extended-timestamp (0x5455) field, if any.
    pub mtime: Option<u32>,
    /// Unix permission bits (`0o644` by default for files, `0o755` for
    /// directories). Entries are always marked as made on Unix: Info-ZIP
    /// UnZip translates FAT-made names from an OEM code page even when bit 11
    /// says UTF-8 (see `rewrite::RewriteOptions::unix_host`).
    pub unix_mode: Option<u32>,
    /// Entry comment.
    pub comment: Vec<u8>,
}

impl Default for FileOptions {
    fn default() -> Self {
        FileOptions {
            method: Method::Auto(6),
            utf8: true,
            dos_time: 0,
            dos_date: (1 << 5) | 1,
            mtime: None,
            unix_mode: None,
            comment: Vec::new(),
        }
    }
}

/// Convert Unix seconds (UTC) to MS-DOS `(time, date)`; clamps to 1980..=2107.
pub fn dos_datetime(unix: u64) -> (u16, u16) {
    let days = unix / 86400;
    let secs = unix % 86400;
    // civil-from-days (Howard Hinnant)
    let z = days as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    if y < 1980 {
        return (0, (1 << 5) | 1);
    }
    if y > 2107 {
        return ((23 << 11) | (59 << 5) | 29, (127 << 9) | (12 << 5) | 31);
    }
    let time = (((secs / 3600) << 11) | (((secs % 3600) / 60) << 5) | ((secs % 60) / 2)) as u16;
    let date = (((y - 1980) as u16) << 9) | ((m as u16) << 5) | d as u16;
    (time, date)
}

const PRECOMPRESSED: &[&str] = &[
    "zip", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar", "jpg", "jpeg", "png", "gif", "webp",
    "heic", "heif", "avif", "mp3", "m4a", "aac", "ogg", "opus", "flac", "mp4", "m4v", "mov", "avi",
    "mkv", "webm", "docx", "xlsx", "pptx", "hwpx", "odt", "ods", "odp", "jar", "apk", "epub",
    "woff", "woff2",
];

/// Whether a name's extension marks data that deflate will not shrink.
pub fn is_precompressed(name: &[u8]) -> bool {
    let base = name.rsplit(|&b| b == b'/').next().unwrap_or(name);
    let Some(dot) = base.iter().rposition(|&b| b == b'.') else {
        return false;
    };
    let ext = &base[dot + 1..];
    PRECOMPRESSED
        .iter()
        .any(|e| e.as_bytes().eq_ignore_ascii_case(ext))
}

/// A ZIP archive being built in memory.
#[derive(Default)]
pub struct Writer {
    out: Vec<u8>,
    central: Vec<u8>,
    count: u64,
    /// Always write ZIP64 records (for testing readers; off by default).
    pub force_zip64: bool,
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

impl Writer {
    /// An empty archive.
    pub fn new() -> Self {
        Self::default()
    }

    /// Bytes written so far (local headers and data).
    pub fn len(&self) -> u64 {
        self.out.len() as u64
    }

    /// Nothing added yet.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Add a file.
    pub fn add_file(&mut self, name: &[u8], data: &[u8], opt: &FileOptions) -> Result<(), Error> {
        let crc = crc32::crc32(data);
        let (method, level) = match opt.method {
            Method::Stored => (0, 0),
            Method::Deflate(l) => (8, l.clamp(1, 9)),
            Method::Auto(l) if is_precompressed(name) || data.is_empty() => {
                let _ = l;
                (0, 0)
            }
            Method::Auto(l) => (8, l.clamp(1, 9)),
        };
        if method == 8 {
            let z = deflate(data, level);
            if matches!(opt.method, Method::Auto(_)) && z.len() >= data.len() {
                return self.add_raw(name, data, 0, crc, data.len() as u64, opt, false);
            }
            return self.add_raw(name, &z, 8, crc, data.len() as u64, opt, false);
        }
        self.add_raw(name, data, 0, crc, data.len() as u64, opt, false)
    }

    /// Add a directory (the name gets a trailing `/` if it lacks one).
    pub fn add_dir(&mut self, name: &[u8], opt: &FileOptions) -> Result<(), Error> {
        let mut n = name.to_vec();
        if n.last() != Some(&b'/') {
            n.push(b'/');
        }
        self.add_raw(&n, &[], 0, 0, 0, opt, true)
    }

    /// Add a member whose data is already stored/compressed: `raw` goes in
    /// as is, with the given method, CRC-32 and uncompressed size.
    #[allow(clippy::too_many_arguments)]
    pub fn add_raw(
        &mut self,
        name: &[u8],
        raw: &[u8],
        method: u16,
        crc: u32,
        size: u64,
        opt: &FileOptions,
        dir: bool,
    ) -> Result<(), Error> {
        if name.len() > 0xFFFF || opt.comment.len() > 0xFFFF {
            return Err(Error::Limit("name or comment longer than 65535 bytes"));
        }
        let csize = raw.len() as u64;
        let offset = self.out.len() as u64;
        let big = csize >= 0xFFFF_FFFF || size >= 0xFFFF_FFFF || self.force_zip64;
        let flags: u16 = if opt.utf8 { 0x0800 } else { 0 };
        let needed: u16 = if big || offset >= 0xFFFF_FFFF { 45 } else { 20 };
        let mut ts = Vec::new();
        if let Some(t) = opt.mtime {
            put16(&mut ts, 0x5455);
            put16(&mut ts, 5);
            ts.push(1);
            put32(&mut ts, t);
        }
        // local header
        let o = &mut self.out;
        put32(o, 0x0403_4b50);
        put16(o, needed);
        put16(o, flags);
        put16(o, method);
        put16(o, opt.dos_time);
        put16(o, opt.dos_date);
        put32(o, crc);
        if big {
            put32(o, 0xFFFF_FFFF);
            put32(o, 0xFFFF_FFFF);
        } else {
            put32(o, csize as u32);
            put32(o, size as u32);
        }
        put16(o, name.len() as u16);
        put16(o, (if big { 20 } else { 0 } + ts.len()) as u16);
        o.extend_from_slice(name);
        if big {
            put16(o, 0x0001);
            put16(o, 16);
            put64(o, size);
            put64(o, csize);
        }
        o.extend_from_slice(&ts);
        o.extend_from_slice(raw);
        // central header
        let mut z = Vec::new();
        if size >= 0xFFFF_FFFF || self.force_zip64 {
            put64(&mut z, size);
        }
        if csize >= 0xFFFF_FFFF || self.force_zip64 {
            put64(&mut z, csize);
        }
        if offset >= 0xFFFF_FFFF || self.force_zip64 {
            put64(&mut z, offset);
        }
        let c = &mut self.central;
        put32(c, 0x0201_4b50);
        let made_by: u16 = 0x0300 | 63;
        put16(c, made_by);
        put16(c, needed);
        put16(c, flags);
        put16(c, method);
        put16(c, opt.dos_time);
        put16(c, opt.dos_date);
        put32(c, crc);
        put32(
            c,
            if csize >= 0xFFFF_FFFF || self.force_zip64 {
                0xFFFF_FFFF
            } else {
                csize as u32
            },
        );
        put32(
            c,
            if size >= 0xFFFF_FFFF || self.force_zip64 {
                0xFFFF_FFFF
            } else {
                size as u32
            },
        );
        put16(c, name.len() as u16);
        put16(
            c,
            (if z.is_empty() { 0 } else { 4 + z.len() } + ts.len()) as u16,
        );
        put16(c, opt.comment.len() as u16);
        put16(c, 0);
        put16(c, 0);
        let dos_attr: u32 = if dir { 0x10 } else { 0 };
        let perm = opt.unix_mode.unwrap_or(if dir { 0o755 } else { 0o644 }) & 0o7777;
        let mode = perm | if dir { 0o040000 } else { 0o100000 };
        put32(c, (mode << 16) | dos_attr);
        put32(
            c,
            if offset >= 0xFFFF_FFFF || self.force_zip64 {
                0xFFFF_FFFF
            } else {
                offset as u32
            },
        );
        c.extend_from_slice(name);
        if !z.is_empty() {
            put16(c, 0x0001);
            put16(c, z.len() as u16);
            c.extend_from_slice(&z);
        }
        c.extend_from_slice(&ts);
        c.extend_from_slice(&opt.comment);
        self.count += 1;
        Ok(())
    }

    /// Write the central directory and end records and return the archive.
    pub fn finish(self, comment: &[u8]) -> Vec<u8> {
        let mut out = self.out;
        let cd_off = out.len() as u64;
        out.extend_from_slice(&self.central);
        end_records(
            &mut out,
            0,
            self.count,
            self.central.len() as u64,
            cd_off,
            comment,
            self.force_zip64,
        );
        out
    }
}

/// Append (ZIP64 end record and locator when needed, then) the classic end
/// record. `base` is the absolute position of `out[0]` in the archive.
pub(crate) fn end_records(
    out: &mut Vec<u8>,
    base: u64,
    count: u64,
    cd_size: u64,
    cd_off: u64,
    comment: &[u8],
    force: bool,
) {
    let comment = &comment[..comment.len().min(0xFFFF)];
    let z64 = force || count >= 0xFFFF || cd_size >= 0xFFFF_FFFF || cd_off >= 0xFFFF_FFFF;
    if z64 {
        let zoff = base + out.len() as u64;
        put32(out, 0x0606_4b50);
        put64(out, 44);
        put16(out, 45);
        put16(out, 45);
        put32(out, 0);
        put32(out, 0);
        put64(out, count);
        put64(out, count);
        put64(out, cd_size);
        put64(out, cd_off);
        put32(out, 0x0706_4b50);
        put32(out, 0);
        put64(out, zoff);
        put32(out, 1);
    }
    put32(out, 0x0605_4b50);
    put16(out, 0);
    put16(out, 0);
    let c16 = if z64 { 0xFFFF } else { count as u16 };
    put16(out, c16);
    put16(out, c16);
    put32(out, if z64 { 0xFFFF_FFFF } else { cd_size as u32 });
    put32(out, if z64 { 0xFFFF_FFFF } else { cd_off as u32 });
    put16(out, comment.len() as u16);
    out.extend_from_slice(comment);
}
