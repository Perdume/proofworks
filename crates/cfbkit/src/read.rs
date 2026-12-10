//! Reading a compound file.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::name::compare_names;
use crate::{Error, Part};

pub(crate) const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Sector numbers at or above this end a chain (ENDOFCHAIN, FREESECT, FATSECT, DIFSECT).
pub(crate) const MAXREGSECT: u32 = 0xFFFF_FFFA;
pub(crate) const NOSTREAM: u32 = 0xFFFF_FFFF;

/// Most names in a path (storages nested inside storages, then the entry) that
/// the reader follows and the writer writes.
pub const MAX_DEPTH: usize = 128;

// Owners of a sector while chains are checked: a stream's entry index, or one of
// these for the parts every stream needs.
const FREE: u32 = u32::MAX;
const OWN_DIFAT: u32 = 0xFFFF_FF01;
const OWN_FAT: u32 = 0xFFFF_FF02;
const OWN_DIR: u32 = 0xFFFF_FF03;
const OWN_MINIFAT: u32 = 0xFFFF_FF04;
const OWN_MINISTREAM: u32 = 0xFFFF_FF05;
const OWN_STREAM_LIMIT: u32 = 0xFFFF_FF00;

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

fn u64le(b: &[u8], o: usize) -> u64 {
    (u32le(b, o) as u64) | ((u32le(b, o + 4) as u64) << 32)
}

/// What a directory entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The root storage (entry 0, path `""`). Its size is the mini stream's size.
    Root,
    /// A storage: a folder of streams and storages.
    Storage,
    /// A stream: a run of bytes.
    Stream,
}

/// One storage or stream, as listed by [`Cfb::entries`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    name: String,
    parent: usize,
    kind: Kind,
    size: u64,
    start: u32,
    mini: bool,
    clsid: [u8; 16],
    state_bits: u32,
    created: u64,
    modified: u64,
    damage: Option<Error>,
}

impl Entry {
    /// The entry's own name (the last component of its path).
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Index of the storage holding this entry in [`Cfb::entries`] (0 is the root;
    /// the root is its own parent).
    pub fn parent(&self) -> usize {
        self.parent
    }
    /// Root, storage or stream.
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// The stream's size in bytes (for the root: the mini stream's size; 0 for storages).
    pub fn size(&self) -> u64 {
        self.size
    }
    /// The class id stored with a storage (all zero when none).
    pub fn clsid(&self) -> [u8; 16] {
        self.clsid
    }
    /// The user-defined state bits.
    pub fn state_bits(&self) -> u32 {
        self.state_bits
    }
    /// Creation time as a Windows FILETIME (100 ns ticks since 1601), 0 when unset.
    pub fn created(&self) -> u64 {
        self.created
    }
    /// Modification time as a Windows FILETIME, 0 when unset.
    pub fn modified(&self) -> u64 {
        self.modified
    }
    /// For a stream whose sector chain is damaged: why [`Cfb::read`] refuses it.
    pub fn damage(&self) -> Option<Error> {
        self.damage
    }
    /// True when the stream lives in the mini stream (it is under the cutoff,
    /// normally 4096 bytes).
    pub fn in_mini_stream(&self) -> bool {
        self.mini
    }
}

/// An opened compound file. It borrows the file's bytes and copies a stream only
/// when it is read.
#[derive(Clone, Debug)]
pub struct Cfb<'a> {
    data: &'a [u8],
    version: u16,
    shift: u32,
    fat: Vec<u32>,
    minifat: Vec<u32>,
    ministream: Vec<u8>,
    entries: Vec<Entry>,
    names: BTreeMap<(usize, String), usize>,
}

struct Raw {
    name: Vec<u16>,
    name_ok: bool,
    typ: u8,
    left: u32,
    right: u32,
    child: u32,
    clsid: [u8; 16],
    state_bits: u32,
    created: u64,
    modified: u64,
    start: u32,
    size: u64,
}

struct Fail {
    err: Error,
    other: u32,
}

/// Walks a sector chain through `table` from `start`, marking each sector in
/// `owner` as `me`. With `need`, exactly that many sectors are taken and an
/// earlier end is a short chain; without, the chain runs to its end marker.
fn walk(
    table: &[u32],
    owner: &mut [u32],
    start: u32,
    me: u32,
    need: Option<u64>,
    part: Part,
) -> Result<Vec<u32>, Fail> {
    let fail = |err| Fail { err, other: FREE };
    let mut out = Vec::new();
    let mut s = start;
    loop {
        if let Some(n) = need {
            if out.len() as u64 == n {
                return Ok(out);
            }
        }
        if s >= MAXREGSECT {
            return match need {
                None => Ok(out),
                Some(_) => Err(fail(Error::Short(part))),
            };
        }
        let i = s as usize;
        if i >= owner.len() || i >= table.len() {
            return Err(fail(Error::OutOfRange(part)));
        }
        match owner[i] {
            FREE => owner[i] = me,
            o if o == me => return Err(fail(Error::Loop(part))),
            o => return Err(Fail { err: Error::Overlap(part), other: o }),
        }
        out.push(s);
        s = table[i];
    }
}

impl<'a> Cfb<'a> {
    /// Opens a compound file. Fails when the header, the FAT or the directory is
    /// damaged; a damaged stream only gets an [`Entry::damage`].
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        if !crate::is_cfb(data) {
            return Err(Error::NotCfb);
        }
        if data.len() < 512 {
            return Err(Error::BadHeader("shorter than the 512-byte header"));
        }
        let version = u16le(data, 26);
        let shift = u16le(data, 30) as u32;
        if shift != 9 && shift != 12 {
            return Err(Error::BadHeader("the sector size is neither 512 nor 4096 bytes"));
        }
        if u16le(data, 32) != 6 {
            return Err(Error::BadHeader("the mini sector size is not 64 bytes"));
        }
        let ssz = 1usize << shift;
        if data.len() < ssz {
            return Err(Error::BadHeader("shorter than its header sector"));
        }
        let len = data.len() as u64;
        // Sectors that start inside the file; only the last may be cut short.
        let nsec = (data.len() - ssz).div_ceil(ssz);
        let off = |s: u32| ((s as u64) + 1) << shift;
        let full = |s: u32| off(s) + ssz as u64 <= len;
        let nfat = u32le(data, 44) as usize;
        let dir0 = u32le(data, 48);
        let cutoff = u32le(data, 56) as u64;
        let minifat0 = u32le(data, 60);
        let difat0 = u32le(data, 68);
        if nfat > nsec {
            return Err(Error::BadHeader("more FAT sectors than the file holds"));
        }
        let per = ssz / 4;
        let mut owner = vec![FREE; nsec];

        // FAT sector numbers: 109 in the header, the rest along the DIFAT chain.
        // Each is claimed as it is found, so a DIFAT sector that is also a FAT
        // sector (or the other way round) is caught.
        let mut fat_secs: Vec<u32> = Vec::with_capacity(nfat);
        let claim_fat = |f: u32, owner: &mut [u32], fat_secs: &mut Vec<u32>| {
            if f as usize >= nsec || !full(f) {
                return Err(Error::OutOfRange(Part::Fat));
            }
            if owner[f as usize] != FREE {
                return Err(Error::Overlap(Part::Fat));
            }
            owner[f as usize] = OWN_FAT;
            fat_secs.push(f);
            Ok(())
        };
        for k in 0..nfat.min(109) {
            claim_fat(u32le(data, 76 + 4 * k), &mut owner, &mut fat_secs)?;
        }
        let mut d = difat0;
        while fat_secs.len() < nfat {
            if d >= MAXREGSECT {
                return Err(Error::Short(Part::Difat));
            }
            if d as usize >= nsec || !full(d) {
                return Err(Error::OutOfRange(Part::Difat));
            }
            match owner[d as usize] {
                FREE => owner[d as usize] = OWN_DIFAT,
                OWN_DIFAT => return Err(Error::Loop(Part::Difat)),
                _ => return Err(Error::Overlap(Part::Difat)),
            }
            let o = off(d) as usize;
            for k in 0..per - 1 {
                if fat_secs.len() < nfat {
                    claim_fat(u32le(data, o + 4 * k), &mut owner, &mut fat_secs)?;
                }
            }
            d = u32le(data, o + ssz - 4);
        }
        let mut fat: Vec<u32> = Vec::with_capacity(nfat * per);
        for &f in &fat_secs {
            let o = off(f) as usize;
            fat.extend((0..per).map(|k| u32le(data, o + 4 * k)));
        }

        // Directory.
        let dir_secs = walk(&fat, &mut owner, dir0, OWN_DIR, None, Part::Directory).map_err(|f| f.err)?;
        if dir_secs.is_empty() {
            return Err(Error::BadDirectory("the file has no directory"));
        }
        if !dir_secs.iter().all(|&s| full(s)) {
            return Err(Error::Short(Part::Directory));
        }
        let mut raws: Vec<Raw> = Vec::with_capacity(dir_secs.len() * ssz / 128);
        for &s in &dir_secs {
            for k in 0..ssz / 128 {
                raws.push(parse_raw(&data[off(s) as usize + 128 * k..][..128], shift));
            }
        }
        if raws[0].typ != 5 {
            return Err(Error::BadDirectory("the first directory entry is not the root"));
        }

        // Mini FAT and mini stream. Damage here only spoils the small streams.
        let mut mini_err: Option<Error> = None;
        let mut minifat: Vec<u32> = Vec::new();
        if minifat0 < MAXREGSECT {
            match walk(&fat, &mut owner, minifat0, OWN_MINIFAT, None, Part::MiniFat) {
                Ok(secs) if secs.iter().all(|&s| full(s)) => {
                    for s in secs {
                        let o = off(s) as usize;
                        minifat.extend((0..per).map(|k| u32le(data, o + 4 * k)));
                    }
                }
                Ok(_) => mini_err = Some(Error::Short(Part::MiniFat)),
                Err(f) => mini_err = Some(f.err),
            }
        }
        let root_size = raws[0].size;
        let mut ministream: Vec<u8> = Vec::new();
        if root_size > 0 {
            let need = root_size.div_ceil(ssz as u64);
            match walk(&fat, &mut owner, raws[0].start, OWN_MINISTREAM, Some(need), Part::MiniStream) {
                Ok(secs) => match gather(data, shift, &secs, root_size, Part::MiniStream) {
                    Ok(v) => ministream = v,
                    Err(e) => mini_err = mini_err.or(Some(e)),
                },
                Err(f) => mini_err = mini_err.or(Some(f.err)),
            }
        }

        let mut entries = tree(&raws)?;

        // Check every stream's chain once, so overlapping chains are caught.
        let mut mini_owner = vec![FREE; ministream.len().div_ceil(64)];
        let mut hurt: Vec<(usize, Error)> = Vec::new();
        for (i, e) in entries.iter_mut().enumerate() {
            if e.kind != Kind::Stream || e.size == 0 {
                continue;
            }
            e.mini = e.size < cutoff;
            let me = i as u32;
            let res = if e.mini {
                match mini_err {
                    Some(err) => Err(Fail { err, other: FREE }),
                    None => walk(&minifat, &mut mini_owner, e.start, me, Some(e.size.div_ceil(64)), Part::Stream)
                        .and_then(|secs| present(&secs, e.size, 6, ministream.len() as u64, |m| (m as u64) << 6)),
                }
            } else {
                walk(&fat, &mut owner, e.start, me, Some(e.size.div_ceil(ssz as u64)), Part::Stream)
                    .and_then(|secs| present(&secs, e.size, shift, len, off))
            };
            if let Err(f) = res {
                e.damage = Some(f.err);
                if f.other < OWN_STREAM_LIMIT {
                    hurt.push((f.other as usize, f.err));
                }
            }
        }
        for (i, err) in hurt {
            if let Some(e) = entries.get_mut(i) {
                e.damage.get_or_insert(err);
            }
        }
        let names = entries.iter().enumerate().skip(1).map(|(i, e)| ((e.parent, e.name.clone()), i)).collect();
        Ok(Cfb { data, version, shift, fat, minifat, ministream, entries, names })
    }

    /// The header's major version: 3 (512-byte sectors) or 4 (4096-byte sectors).
    pub fn version(&self) -> u16 {
        self.version
    }

    /// The sector size in bytes, 512 or 4096.
    pub fn sector_size(&self) -> usize {
        1 << self.shift
    }

    /// Every storage and stream, root first, then each storage's children in
    /// directory order, a storage's contents right after it.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The path of entry `index`: names from the root joined with `/` (`""` for
    /// the root).
    pub fn path(&self, index: usize) -> String {
        let mut names: Vec<&str> = Vec::new();
        let mut j = index;
        while j != 0 {
            let Some(e) = self.entries.get(j) else { break };
            names.push(&e.name);
            j = e.parent;
        }
        let mut out = String::new();
        for (k, n) in names.iter().rev().enumerate() {
            if k > 0 {
                out.push('/');
            }
            out.push_str(n);
        }
        out
    }

    /// Every stream as `(path, size)`, in [`Cfb::entries`] order.
    pub fn streams(&self) -> impl Iterator<Item = (String, u64)> + '_ {
        self.entries.iter().enumerate().filter(|(_, e)| e.kind == Kind::Stream).map(|(i, e)| (self.path(i), e.size))
    }

    /// The index in [`Cfb::entries`] of the entry at `path`. Each component is
    /// matched exactly first, then ignoring letter case as the format does.
    pub fn find(&self, path: &str) -> Option<usize> {
        if path.is_empty() {
            return Some(0);
        }
        let mut cur = 0;
        for comp in path.split('/') {
            if self.entries[cur].kind == Kind::Stream {
                return None; // a stream holds nothing
            }
            cur = match self.names.get(&(cur, String::from(comp))) {
                Some(&i) => i,
                None => self
                    .entries
                    .iter()
                    .enumerate()
                    .skip(1)
                    .find(|(_, e)| e.parent == cur && compare_names(&e.name, comp) == Ordering::Equal)
                    .map(|(i, _)| i)?,
            };
        }
        Some(cur)
    }

    /// The bytes of the stream at `path`.
    pub fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        let i = self.find(path).ok_or(Error::NotFound)?;
        self.read_entry(i)
    }

    /// The bytes of the stream at `index` in [`Cfb::entries`].
    pub fn read_entry(&self, index: usize) -> Result<Vec<u8>, Error> {
        let e = self.entries.get(index).ok_or(Error::NotFound)?;
        if e.kind != Kind::Stream {
            return Err(Error::NotAStream);
        }
        if let Some(d) = e.damage {
            return Err(d);
        }
        let size = e.size;
        let short = Error::Short(Part::Stream);
        let mut out = Vec::with_capacity(size as usize);
        let mut s = e.start;
        if e.mini {
            for _ in 0..size.div_ceil(64) {
                let o = (s as usize) << 6;
                let want = (size - out.len() as u64).min(64) as usize;
                out.extend_from_slice(self.ministream.get(o..o + want).ok_or(short)?);
                s = *self.minifat.get(s as usize).ok_or(short)?;
            }
        } else {
            let ssz = 1usize << self.shift;
            for _ in 0..size.div_ceil(ssz as u64) {
                let o = (s as usize + 1) << self.shift;
                let want = (size - out.len() as u64).min(ssz as u64) as usize;
                out.extend_from_slice(self.data.get(o..o + want).ok_or(short)?);
                s = *self.fat.get(s as usize).ok_or(short)?;
            }
        }
        Ok(out)
    }
}

/// Checks that the bytes a chain must hold are inside the file (only the file's
/// last sector may be cut short).
fn present(secs: &[u32], size: u64, shift: u32, len: u64, off: impl Fn(u32) -> u64) -> Result<(), Fail> {
    let ssz = 1u64 << shift;
    for (k, &s) in secs.iter().enumerate() {
        let want = (size - k as u64 * ssz).min(ssz);
        if off(s) + want > len {
            return Err(Fail { err: Error::Short(Part::Stream), other: FREE });
        }
    }
    Ok(())
}

/// Copies `size` bytes along a checked chain of regular sectors.
fn gather(data: &[u8], shift: u32, secs: &[u32], size: u64, part: Part) -> Result<Vec<u8>, Error> {
    let ssz = 1u64 << shift;
    let mut out = Vec::with_capacity(size as usize);
    for (k, &s) in secs.iter().enumerate() {
        let o = ((s as u64 + 1) << shift) as usize;
        let want = (size - k as u64 * ssz).min(ssz) as usize;
        out.extend_from_slice(data.get(o..o + want).ok_or(Error::Short(part))?);
    }
    Ok(out)
}

fn parse_raw(b: &[u8], shift: u32) -> Raw {
    let nl = u16le(b, 64) as usize;
    let name_ok = (2..=64).contains(&nl) && nl % 2 == 0;
    let name = if name_ok { (0..nl / 2 - 1).map(|k| u16le(b, 2 * k)).collect() } else { Vec::new() };
    let mut clsid = [0u8; 16];
    clsid.copy_from_slice(&b[80..96]);
    let mut size = u64le(b, 120);
    if shift == 9 {
        // Version 3 sizes fit in 32 bits; old writers left junk in the high half.
        size &= 0xFFFF_FFFF;
    }
    Raw {
        name,
        name_ok,
        typ: b[66],
        left: u32le(b, 68),
        right: u32le(b, 72),
        child: u32le(b, 76),
        clsid,
        state_bits: u32le(b, 96),
        created: u64le(b, 100),
        modified: u64le(b, 108),
        start: u32le(b, 116),
        size,
    }
}

/// The ids of a storage's children in tree order (left, self, right), without
/// recursion; each entry may be reached once in the whole directory.
fn inorder(start: u32, raws: &[Raw], seen: &mut [bool]) -> Result<Vec<u32>, Error> {
    let mut out = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut cur = start;
    loop {
        while cur != NOSTREAM {
            let i = cur as usize;
            if i >= raws.len() {
                return Err(Error::BadDirectory("a sibling or child id points past the directory"));
            }
            if seen[i] {
                return Err(Error::BadDirectory("the directory tree loops or reaches an entry twice"));
            }
            seen[i] = true;
            stack.push(cur);
            cur = raws[i].left;
        }
        match stack.pop() {
            None => return Ok(out),
            Some(x) => {
                out.push(x);
                cur = raws[x as usize].right;
            }
        }
    }
}

fn entry(r: &Raw, name: String, parent: usize, kind: Kind) -> Entry {
    Entry {
        name,
        parent,
        kind,
        size: if kind == Kind::Storage { 0 } else { r.size },
        start: r.start,
        mini: false,
        clsid: r.clsid,
        state_bits: r.state_bits,
        created: r.created,
        modified: r.modified,
        damage: None,
    }
}

/// Lists the directory tree depth first, each storage's children in tree order.
fn tree(raws: &[Raw]) -> Result<Vec<Entry>, Error> {
    struct Frame {
        kids: Vec<u32>,
        pos: usize,
        parent: usize,
        depth: usize,
    }
    let mut seen = vec![false; raws.len()];
    seen[0] = true;
    let mut entries = vec![entry(&raws[0], String::from("Root Entry"), 0, Kind::Root)];
    let mut frames = vec![Frame { kids: inorder(raws[0].child, raws, &mut seen)?, pos: 0, parent: 0, depth: 1 }];
    while let Some(f) = frames.last_mut() {
        if f.pos == f.kids.len() {
            frames.pop();
            continue;
        }
        let id = f.kids[f.pos] as usize;
        f.pos += 1;
        let (parent, depth) = (f.parent, f.depth);
        let r = &raws[id];
        let kind = match r.typ {
            1 => Kind::Storage,
            2 => Kind::Stream,
            5 => return Err(Error::BadDirectory("a second root entry inside the tree")),
            _ => continue, // unallocated or obsolete entry types hold nothing to read
        };
        if !r.name_ok {
            return Err(Error::BadDirectory("an entry name has an impossible length"));
        }
        if r.name.is_empty() {
            return Err(Error::BadDirectory("an entry has an empty name"));
        }
        let name: String = char::decode_utf16(r.name.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')).collect();
        if name.contains('/') {
            return Err(Error::BadDirectory("an entry name contains '/'"));
        }
        if depth > MAX_DEPTH {
            return Err(Error::BadDirectory("storages are nested more than 128 deep"));
        }
        entries.push(entry(r, name, parent, kind));
        if kind == Kind::Storage {
            let kids = inorder(r.child, raws, &mut seen)?;
            frames.push(Frame { kids, pos: 0, parent: entries.len() - 1, depth: depth + 1 });
        }
    }
    let mut order: Vec<usize> = (1..entries.len()).collect();
    order.sort_by(|&a, &b| {
        entries[a].parent.cmp(&entries[b].parent).then_with(|| entries[a].name.cmp(&entries[b].name))
    });
    for w in order.windows(2) {
        let (a, b) = (&entries[w[0]], &entries[w[1]]);
        if a.parent == b.parent && a.name == b.name {
            return Err(Error::BadDirectory("two entries in one storage have the same name"));
        }
    }
    Ok(entries)
}
