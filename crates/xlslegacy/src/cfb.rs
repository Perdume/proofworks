//! Minimal Compound File Binary (MS-CFB) reader, for [`crate::open`], the CLI and the tests.
//!
//! Products should open the container with the workspace's `cfbkit` crate and hand
//! [`crate::biff8::open`] the `Workbook` stream; this reader exists so the engine can be
//! used and tested alone (it is `hwp5read`'s, but one visited array serves every chain
//! walk, so that a file of many small streams stays linear: [`Seen`]). It reads
//! version 3 (512-byte sectors) and version 4 (4096-byte sectors) files, follows FAT,
//! DIFAT and mini-FAT chains with loop guards, and names every stream by its storage path
//! joined with `/`. It never panics: every bad offset, loop or size becomes a [`CfbError`].

use alloc::string::String;
use alloc::vec::Vec;

/// Why the container could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CfbError {
    /// The file does not start with the CFB signature.
    NotCfb,
    /// A header field, sector chain or directory entry is out of range or loops.
    Corrupt(&'static str),
}

impl core::fmt::Display for CfbError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CfbError::NotCfb => f.write_str("not a compound file (CFB)"),
            CfbError::Corrupt(why) => write!(f, "damaged compound file: {why}"),
        }
    }
}

const SIG: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const END: u32 = 0xFFFF_FFFA; // MAXREGSECT + 1: every value at or above ends a chain
const NOSTREAM: u32 = 0xFFFF_FFFF;

fn u16le(b: &[u8], o: usize) -> u16 {
    match b.get(o..o + 2) {
        Some(s) => u16::from_le_bytes([s[0], s[1]]),
        None => 0,
    }
}
fn u32le(b: &[u8], o: usize) -> u32 {
    match b.get(o..o + 4) {
        Some(s) => u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        None => 0,
    }
}

/// True when `data` starts with the CFB signature.
pub fn is_cfb(data: &[u8]) -> bool {
    data.len() >= 8 && data[..8] == SIG
}

struct File<'a> {
    data: &'a [u8],
    shift: u32,
}

impl<'a> File<'a> {
    fn sector(&self, i: u32) -> Option<&'a [u8]> {
        let size = 1usize << self.shift;
        let start = (i as usize).checked_add(1)?.checked_mul(size)?;
        // The last sector of a file may be cut short; take what is there.
        if start >= self.data.len() {
            return None;
        }
        let end = core::cmp::min(start + size, self.data.len());
        Some(&self.data[start..end])
    }

    fn sectors(&self) -> usize {
        (self.data.len() >> self.shift) + 1
    }

    /// Follow a FAT chain, concatenating sectors, at most `limit` bytes.
    fn chain(&self, fat: &[u32], seen: &mut Seen, mut i: u32, limit: usize) -> Result<Vec<u8>, CfbError> {
        let mut out = Vec::new();
        seen.start();
        while i < END {
            if !seen.visit(i as usize).ok_or(CfbError::Corrupt("sector number beyond the FAT"))? {
                return Err(CfbError::Corrupt("sector chain loops"));
            }
            let s = self.sector(i).ok_or(CfbError::Corrupt("sector beyond the end of the file"))?;
            out.extend_from_slice(s);
            if out.len() >= limit {
                out.truncate(limit);
                return Ok(out);
            }
            i = *fat.get(i as usize).ok_or(CfbError::Corrupt("sector number beyond the FAT"))?;
        }
        Ok(out)
    }
}

/// Sectors met on the chain being followed. One array serves every chain of the file (a
/// new walk takes a new number), so a file of many small streams costs no more than its
/// size; a fresh array per stream would cost the FAT's length for each.
struct Seen {
    mark: Vec<u32>,
    walk: u32,
}

impl Seen {
    fn new(n: usize) -> Seen {
        Seen { mark: alloc::vec![0; n], walk: 0 }
    }

    fn start(&mut self) {
        self.walk = self.walk.wrapping_add(1);
        if self.walk == 0 {
            self.mark.fill(0);
            self.walk = 1;
        }
    }

    /// `Some(true)` the first time this walk meets `i`, `Some(false)` after, `None` if `i`
    /// is out of range.
    fn visit(&mut self, i: usize) -> Option<bool> {
        let m = self.mark.get_mut(i)?;
        let first = *m != self.walk;
        *m = self.walk;
        Some(first)
    }
}

/// Read every stream of a compound file as `(path, bytes)`, paths joined with `/`.
pub fn read_streams(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, CfbError> {
    if !is_cfb(data) {
        return Err(CfbError::NotCfb);
    }
    if data.len() < 512 {
        return Err(CfbError::Corrupt("header shorter than 512 bytes"));
    }
    let shift = u16le(data, 30) as u32;
    if shift != 9 && shift != 12 {
        return Err(CfbError::Corrupt("sector size is neither 512 nor 4096"));
    }
    let mini_shift = u16le(data, 32) as u32;
    if mini_shift != 6 {
        return Err(CfbError::Corrupt("mini sector size is not 64"));
    }
    let f = File { data, shift };
    let n_fat = u32le(data, 44) as usize;
    let dir0 = u32le(data, 48);
    let cutoff = u32le(data, 56) as u64;
    let minifat0 = u32le(data, 60);
    let mut difat0 = u32le(data, 68);

    // DIFAT: 109 entries in the header, then a chain of DIFAT sectors.
    let per = (1usize << shift) / 4;
    let mut difat: Vec<u32> = Vec::new();
    for k in 0..109 {
        difat.push(u32le(data, 76 + 4 * k));
    }
    let mut guard = 0usize;
    while difat0 < END && difat.len() < n_fat {
        guard += 1;
        if guard > f.sectors() {
            return Err(CfbError::Corrupt("DIFAT chain loops"));
        }
        let s = f.sector(difat0).ok_or(CfbError::Corrupt("DIFAT sector beyond the end of the file"))?;
        for k in 0..per - 1 {
            difat.push(u32le(s, 4 * k));
        }
        difat0 = u32le(s, 4 * (per - 1));
    }
    if n_fat > f.sectors() {
        return Err(CfbError::Corrupt("more FAT sectors than the file holds"));
    }
    let mut fat: Vec<u32> = Vec::new();
    for &fs in difat.iter().take(n_fat) {
        if fs >= END {
            continue;
        }
        let s = f.sector(fs).ok_or(CfbError::Corrupt("FAT sector beyond the end of the file"))?;
        for k in 0..s.len() / 4 {
            fat.push(u32le(s, 4 * k));
        }
    }

    let mut seen_fat = Seen::new(fat.len());
    let dirs = f.chain(&fat, &mut seen_fat, dir0, data.len())?;
    let n_ent = dirs.len() / 128;
    if n_ent == 0 {
        return Err(CfbError::Corrupt("no directory entries"));
    }
    let ent = |i: usize| &dirs[i * 128..i * 128 + 128];
    let root = ent(0);
    if root[66] != 5 {
        return Err(CfbError::Corrupt("first directory entry is not the root"));
    }
    let mini_stream = f.chain(&fat, &mut seen_fat, u32le(root, 116), data.len())?;
    let minifat_bytes = if minifat0 < END { f.chain(&fat, &mut seen_fat, minifat0, data.len())? } else { Vec::new() };
    let minifat: Vec<u32> = (0..minifat_bytes.len() / 4).map(|k| u32le(&minifat_bytes, 4 * k)).collect();
    let mut seen_mini = Seen::new(minifat.len());

    let read_mini = |seen: &mut Seen, mut i: u32, size: usize| -> Result<Vec<u8>, CfbError> {
        let mut out = Vec::new();
        seen.start();
        while i < END && out.len() < size {
            if !seen.visit(i as usize).ok_or(CfbError::Corrupt("mini sector number beyond the mini FAT"))? {
                return Err(CfbError::Corrupt("mini sector chain loops"));
            }
            let start = (i as usize) << mini_shift;
            let end = start + 64;
            let s = mini_stream.get(start..end).ok_or(CfbError::Corrupt("mini sector beyond the mini stream"))?;
            out.extend_from_slice(s);
            i = *minifat.get(i as usize).ok_or(CfbError::Corrupt("mini sector number beyond the mini FAT"))?;
        }
        if out.len() < size {
            return Err(CfbError::Corrupt("stream shorter than its size"));
        }
        out.truncate(size);
        Ok(out)
    };

    // Walk the red-black trees: child of a storage, left and right siblings.
    let mut out = Vec::new();
    // A valid file stores each sector in one stream, so the streams together are no
    // larger than the file; entries that share sectors could otherwise multiply it.
    let budget = data.len().saturating_mul(2).saturating_add(4096);
    let mut total = 0usize;
    let mut seen = alloc::vec![false; n_ent];
    seen[0] = true;
    let mut stack: Vec<(u32, String)> = Vec::new();
    let first = u32le(root, 76);
    if first != NOSTREAM {
        stack.push((first, String::new()));
    }
    while let Some((id, prefix)) = stack.pop() {
        let i = id as usize;
        if i >= n_ent {
            return Err(CfbError::Corrupt("directory entry number out of range"));
        }
        if seen[i] {
            return Err(CfbError::Corrupt("directory tree loops"));
        }
        seen[i] = true;
        let e = ent(i);
        let name_len = (u16le(e, 64) as usize).min(64);
        let units: Vec<u16> = (0..name_len.saturating_sub(2) / 2).map(|k| u16le(e, 2 * k)).collect();
        let name: String = char::decode_utf16(units.iter().copied()).map(|r| r.unwrap_or('\u{FFFD}')).collect();
        for side in [68usize, 72] {
            let s = u32le(e, side);
            if s != NOSTREAM {
                stack.push((s, prefix.clone()));
            }
        }
        let path = if prefix.is_empty() { name } else { alloc::format!("{prefix}/{name}") };
        match e[66] {
            1 => {
                // Storages deeper than 8 are not followed, so path lengths stay small.
                let c = u32le(e, 76);
                if c != NOSTREAM && path.matches('/').count() < 8 {
                    stack.push((c, path));
                }
            }
            2 => {
                let mut size = u32le(e, 120) as u64 | ((u32le(e, 124) as u64) << 32);
                if shift == 9 {
                    size &= 0xFFFF_FFFF; // version 3: the high half may hold garbage
                }
                if size > data.len() as u64 {
                    return Err(CfbError::Corrupt("stream larger than the file"));
                }
                let size = size as usize;
                let start = u32le(e, 116);
                let bytes = if (size as u64) < cutoff {
                    read_mini(&mut seen_mini, start, size)?
                } else {
                    let b = f.chain(&fat, &mut seen_fat, start, size)?;
                    if b.len() < size {
                        return Err(CfbError::Corrupt("stream shorter than its size"));
                    }
                    b
                };
                total = total.saturating_add(bytes.len());
                if total > budget {
                    return Err(CfbError::Corrupt("streams overlap (together larger than the file)"));
                }
                out.push((path, bytes));
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}
