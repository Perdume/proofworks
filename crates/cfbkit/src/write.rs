//! Writing a compound file (version 3, 512-byte sectors).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::Error;
use crate::name::{check_component, sort_key};
use crate::read::{Cfb, Kind, MAX_DEPTH, MAXREGSECT, NOSTREAM, SIGNATURE};

const SSZ: usize = 512;
const PER: usize = SSZ / 4;
const CUTOFF: usize = 4096;
const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const FATSECT: u32 = 0xFFFF_FFFD;
const DIFSECT: u32 = 0xFFFF_FFFC;
/// Largest stream a version 3 file may hold (\[MS-CFB\] 2.6.3).
const MAX_STREAM: usize = 0x8000_0000;

/// Metadata kept with the root or a storage: class id, state bits and times
/// (Windows FILETIME). Everything is zero unless set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Meta {
    /// The class id (CLSID), as its 16 stored bytes.
    pub clsid: [u8; 16],
    /// User-defined state bits.
    pub state_bits: u32,
    /// Creation time, 100 ns ticks since 1601 (should stay 0 on the root).
    pub created: u64,
    /// Modification time, 100 ns ticks since 1601.
    pub modified: u64,
}

#[derive(Clone, Copy)]
enum Item<'a> {
    Stream(&'a [u8]),
    Storage,
}

/// Collects streams, storages and their metadata, then writes them as one
/// version 3 compound file with [`Builder::finish`].
///
/// Storages named in a stream's path are created as needed; [`Builder::storage`]
/// is only needed for an empty storage. Paths join names with `/`; each name has
/// 1 to 31 UTF-16 code units and none of `\ : !` or NUL.
#[derive(Clone, Default)]
pub struct Builder<'a> {
    items: Vec<(String, Item<'a>)>,
    metas: Vec<(String, Meta)>,
}

struct Node<'a> {
    units: Vec<u16>,
    kind: Kind,
    data: &'a [u8],
    meta: Meta,
    kids: Vec<usize>,
}

impl<'a> Builder<'a> {
    /// An empty file: just the root storage.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the stream `path` holding `data`.
    pub fn stream(&mut self, path: &str, data: &'a [u8]) -> &mut Self {
        self.items.push((String::from(path), Item::Stream(data)));
        self
    }

    /// Adds the storage `path` (and the storages above it), even if it stays empty.
    pub fn storage(&mut self, path: &str) -> &mut Self {
        self.items.push((String::from(path), Item::Storage));
        self
    }

    /// Sets the metadata of the storage at `path` (`""` is the root).
    pub fn meta(&mut self, path: &str, meta: Meta) -> &mut Self {
        self.metas.push((String::from(path), meta));
        self
    }

    /// Writes the file. The bytes depend only on what was added, not on the
    /// order it was added in.
    pub fn finish(&self) -> Result<Vec<u8>, Error> {
        let mut nodes: Vec<Node<'a>> = vec![Node {
            units: "Root Entry".encode_utf16().collect(),
            kind: Kind::Root,
            data: &[],
            meta: Meta::default(),
            kids: Vec::new(),
        }];
        // (parent, sort key) -> node; iterating it lists every storage's
        // children in the order the format sorts them.
        let mut index: BTreeMap<(usize, (usize, Vec<u16>)), usize> = BTreeMap::new();
        for (path, item) in &self.items {
            let comps: Vec<&str> = path.split('/').collect();
            if comps.len() > MAX_DEPTH {
                return Err(Error::BadName("more than 128 names in one path"));
            }
            let mut cur = 0;
            for (k, comp) in comps.iter().enumerate() {
                let units = check_component(comp)?;
                let last = k + 1 == comps.len();
                let want = match (last, item) {
                    (true, Item::Stream(_)) => Kind::Stream,
                    _ => Kind::Storage,
                };
                let key = (cur, sort_key(&units));
                if let Some(&j) = index.get(&key) {
                    if nodes[j].units != units {
                        return Err(Error::Conflict("two names in one storage differ only in letter case"));
                    }
                    if want == Kind::Stream && nodes[j].kind == Kind::Stream {
                        return Err(Error::Conflict("the same stream path is given twice"));
                    }
                    if want == Kind::Stream || nodes[j].kind == Kind::Stream {
                        return Err(Error::Conflict("a path is both a stream and a storage"));
                    }
                    cur = j;
                } else {
                    let data = match (last, item) {
                        (true, Item::Stream(d)) => *d,
                        _ => &[][..],
                    };
                    nodes.push(Node { units, kind: want, data, meta: Meta::default(), kids: Vec::new() });
                    index.insert(key, nodes.len() - 1);
                    cur = nodes.len() - 1;
                }
            }
        }
        for (path, meta) in &self.metas {
            let mut cur = 0;
            if !path.is_empty() {
                for comp in path.split('/') {
                    let units = check_component(comp)?;
                    cur = *index
                        .get(&(cur, sort_key(&units)))
                        .ok_or(Error::Conflict("metadata for a storage that was not added"))?;
                }
            }
            if nodes[cur].kind == Kind::Stream {
                return Err(Error::Conflict("metadata can only be kept with storages"));
            }
            nodes[cur].meta = *meta;
        }
        for (&(parent, _), &j) in &index {
            nodes[parent].kids.push(j);
        }

        // Directory ids: depth first, children in sorted order.
        let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            order.push(n);
            stack.extend(nodes[n].kids.iter().rev());
        }
        let mut id = vec![0u32; nodes.len()];
        for (i, &n) in order.iter().enumerate() {
            id[n] = i as u32;
        }
        let mut left = vec![NOSTREAM; nodes.len()];
        let mut right = vec![NOSTREAM; nodes.len()];
        let mut child = vec![NOSTREAM; nodes.len()];
        let mut black = vec![true; nodes.len()];
        for n in 0..nodes.len() {
            let kids = &nodes[n].kids;
            if !kids.is_empty() {
                let levels = (usize::BITS - kids.len().leading_zeros()) as usize;
                let mut t = Tree { left: &mut left, right: &mut right, black: &mut black, id: &id, levels };
                child[n] = t.build(kids, 0);
            }
        }

        // Sizes.
        let n_ent = order.len();
        let dir_secs = (n_ent * 128).div_ceil(SSZ);
        let mut mini_count = 0usize;
        let mut big_secs = 0usize;
        for &n in &order {
            let l = nodes[n].data.len();
            if l > MAX_STREAM {
                return Err(Error::TooLarge);
            }
            if l == 0 || nodes[n].kind != Kind::Stream {
                continue;
            }
            if l < CUTOFF {
                mini_count += l.div_ceil(64);
            } else {
                big_secs = big_secs.checked_add(l.div_ceil(SSZ)).ok_or(Error::TooLarge)?;
            }
        }
        let minifat_secs = (mini_count * 4).div_ceil(SSZ);
        let mini_secs = (mini_count * 64).div_ceil(SSZ);
        let content = dir_secs + minifat_secs + mini_secs + big_secs;
        let (mut nfat, mut ndif) = (0usize, 0usize);
        loop {
            let f = (content + nfat + ndif).div_ceil(PER);
            let d = if f > 109 { (f - 109).div_ceil(PER - 1) } else { 0 };
            if (f, d) == (nfat, ndif) {
                break;
            }
            (nfat, ndif) = (f, d);
        }
        let total = content + nfat + ndif;
        if total as u64 >= MAXREGSECT as u64 {
            return Err(Error::TooLarge);
        }
        let file_len = (total + 1).checked_mul(SSZ).ok_or(Error::TooLarge)?;

        // Layout: FAT, DIFAT, directory, mini FAT, mini stream, then the large
        // streams in directory order.
        let dif0 = nfat;
        let dir0 = dif0 + ndif;
        let mf0 = dir0 + dir_secs;
        let ms0 = mf0 + minifat_secs;
        let big0 = ms0 + mini_secs;
        let mut fat = vec![FREESECT; nfat * PER];
        let mut minifat = vec![FREESECT; minifat_secs * PER];
        fat[..nfat].fill(FATSECT);
        fat[dif0..dif0 + ndif].fill(DIFSECT);
        chain(&mut fat, dir0, dir_secs);
        chain(&mut fat, mf0, minifat_secs);
        chain(&mut fat, ms0, mini_secs);
        let mut start = vec![ENDOFCHAIN; nodes.len()];
        let (mut mpos, mut bpos) = (0usize, big0);
        for &n in &order {
            let l = nodes[n].data.len();
            if l == 0 || nodes[n].kind != Kind::Stream {
                continue;
            }
            if l < CUTOFF {
                start[n] = mpos as u32;
                chain(&mut minifat, mpos, l.div_ceil(64));
                mpos += l.div_ceil(64);
            } else {
                start[n] = bpos as u32;
                chain(&mut fat, bpos, l.div_ceil(SSZ));
                bpos += l.div_ceil(SSZ);
            }
        }

        let mut out = vec![0u8; file_len];
        let at = |s: usize| (s + 1) * SSZ;
        // Header.
        out[..8].copy_from_slice(&SIGNATURE);
        put16(&mut out, 24, 0x003E);
        put16(&mut out, 26, 3);
        put16(&mut out, 28, 0xFFFE);
        put16(&mut out, 30, 9);
        put16(&mut out, 32, 6);
        put32(&mut out, 44, nfat as u32);
        put32(&mut out, 48, dir0 as u32);
        put32(&mut out, 56, CUTOFF as u32);
        put32(&mut out, 60, if minifat_secs > 0 { mf0 as u32 } else { ENDOFCHAIN });
        put32(&mut out, 64, minifat_secs as u32);
        put32(&mut out, 68, if ndif > 0 { dif0 as u32 } else { ENDOFCHAIN });
        put32(&mut out, 72, ndif as u32);
        for k in 0..109 {
            put32(&mut out, 76 + 4 * k, if k < nfat { k as u32 } else { FREESECT });
        }
        // DIFAT sectors: FAT sector numbers past the first 109, then the next DIFAT sector.
        for j in 0..ndif {
            let o = at(dif0 + j);
            for k in 0..PER - 1 {
                let f = 109 + j * (PER - 1) + k;
                put32(&mut out, o + 4 * k, if f < nfat { f as u32 } else { FREESECT });
            }
            put32(&mut out, o + SSZ - 4, if j + 1 < ndif { (dif0 + j + 1) as u32 } else { ENDOFCHAIN });
        }
        for (k, v) in fat.iter().enumerate() {
            put32(&mut out, at(k / PER) + 4 * (k % PER), *v);
        }
        for (k, v) in minifat.iter().enumerate() {
            put32(&mut out, at(mf0 + k / PER) + 4 * (k % PER), *v);
        }
        // Directory.
        for slot in 0..dir_secs * (SSZ / 128) {
            let o = at(dir0 + slot / 4) + 128 * (slot % 4);
            let e = &mut out[o..o + 128];
            let Some(&n) = order.get(slot) else {
                put32(e, 68, NOSTREAM);
                put32(e, 72, NOSTREAM);
                put32(e, 76, NOSTREAM);
                continue;
            };
            let node = &nodes[n];
            for (k, u) in node.units.iter().enumerate() {
                put16(e, 2 * k, *u);
            }
            put16(e, 64, ((node.units.len() + 1) * 2) as u16);
            e[66] = match node.kind {
                Kind::Root => 5,
                Kind::Storage => 1,
                Kind::Stream => 2,
            };
            e[67] = black[n] as u8;
            put32(e, 68, left[n]);
            put32(e, 72, right[n]);
            put32(e, 76, child[n]);
            e[80..96].copy_from_slice(&node.meta.clsid);
            put32(e, 96, node.meta.state_bits);
            put64(e, 100, node.meta.created);
            put64(e, 108, node.meta.modified);
            let (s, size) = match node.kind {
                Kind::Root if mini_count > 0 => (ms0 as u32, (mini_count * 64) as u64),
                Kind::Root => (ENDOFCHAIN, 0),
                Kind::Storage => (0, 0),
                Kind::Stream => (start[n], node.data.len() as u64),
            };
            put32(e, 116, s);
            put64(e, 120, size);
        }
        // Data.
        for &n in &order {
            let d = nodes[n].data;
            if d.is_empty() || nodes[n].kind != Kind::Stream {
                continue;
            }
            let o = if d.len() < CUTOFF { at(ms0) + 64 * start[n] as usize } else { at(start[n] as usize) };
            out[o..o + d.len()].copy_from_slice(d);
        }
        Ok(out)
    }
}

struct Tree<'t> {
    left: &'t mut [u32],
    right: &'t mut [u32],
    black: &'t mut [bool],
    id: &'t [u32],
    levels: usize,
}

impl Tree<'_> {
    /// A balanced tree over sorted siblings: the middle one is the root. Every
    /// path to a leaf has `levels - 1` or `levels` nodes, so colouring the last
    /// level red and the rest black meets every red-black rule.
    fn build(&mut self, kids: &[usize], depth: usize) -> u32 {
        let mid = kids.len() / 2;
        let me = kids[mid];
        self.black[me] = !(self.levels > 1 && depth + 1 == self.levels);
        self.left[me] = if mid > 0 { self.build(&kids[..mid], depth + 1) } else { NOSTREAM };
        self.right[me] = if mid + 1 < kids.len() { self.build(&kids[mid + 1..], depth + 1) } else { NOSTREAM };
        self.id[me]
    }
}

fn chain(table: &mut [u32], first: usize, n: usize) {
    for k in 0..n {
        table[first + k] = if k + 1 < n { (first + k + 1) as u32 } else { ENDOFCHAIN };
    }
}

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn put64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

/// Writes the streams `(path, bytes)` as a version 3 compound file. Storages in
/// the paths are created as needed.
pub fn write<P: AsRef<str>, B: AsRef<[u8]>>(streams: &[(P, B)]) -> Result<Vec<u8>, Error> {
    let mut b = Builder::new();
    for (p, d) in streams {
        b.stream(p.as_ref(), d.as_ref());
    }
    b.finish()
}

/// Reads a compound file and writes it again: every stream, every storage (empty
/// ones too) and the root's and storages' class ids, state bits and times. The
/// result is a clean version 3 file laid out the way [`Builder`] lays it out.
pub fn rewrite(data: &[u8]) -> Result<Vec<u8>, Error> {
    let cfb = Cfb::open(data)?;
    let mut items: Vec<(String, Option<Vec<u8>>, Meta)> = Vec::new();
    for (i, e) in cfb.entries().iter().enumerate() {
        let meta = Meta { clsid: e.clsid(), state_bits: e.state_bits(), created: e.created(), modified: e.modified() };
        let body = if e.kind() == Kind::Stream { Some(cfb.read_entry(i)?) } else { None };
        items.push((cfb.path(i), body, meta));
    }
    let mut b = Builder::new();
    for (path, body, meta) in &items {
        match body {
            Some(d) => {
                b.stream(path, d);
            }
            None => {
                if !path.is_empty() {
                    b.storage(path);
                }
                b.meta(path, *meta);
            }
        }
    }
    b.finish()
}
