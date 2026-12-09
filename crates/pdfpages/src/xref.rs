//! Cross-reference reading (ISO 32000-1 §7.5.4, §7.5.6, §7.5.8): classic
//! tables, cross-reference streams, hybrid files (`/XRefStm`), the `/Prev`
//! chain of incremental updates; and the recovery scan for files whose
//! table is missing or wrong.

use crate::filters::{self, Filter};
use crate::obj::{Dict, Obj};
use crate::parse::{self, Lexer, find, is_regular, is_ws, rfind};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

/// Where an object lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Loc {
    /// Deleted or never used.
    Free,
    /// `n g obj` at this byte offset, with this generation.
    At(usize, u16),
    /// Object number `.0`'s object stream, at index `.1`.
    In(u32, u32),
}

pub(crate) struct Table {
    pub map: BTreeMap<u32, Loc>,
    pub trailer: Dict,
}

/// Largest cross-reference stream accepted, decoded.
const MAX_XREF_STREAM: usize = 64 << 20;
/// Most sections followed through `/Prev`.
const MAX_SECTIONS: usize = 1024;

/// Reads the cross-reference data from `startxref`. `None` when it is
/// missing, unreadable or points at the wrong bytes: the caller then scans.
pub(crate) fn read(s: &[u8]) -> Option<Table> {
    let sx = rfind(s, b"startxref", s.len())?;
    if s.len() - sx > (1 << 20) {
        return None;
    }
    let mut lx = Lexer::new(s, sx + 9);
    let mut off = lx.uint()? as usize;
    let mut map: BTreeMap<u32, Loc> = BTreeMap::new();
    let mut trailers: Vec<Dict> = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..MAX_SECTIONS {
        if !seen.insert(off) || off >= s.len() {
            return None;
        }
        let mut lx = Lexer::new(s, off);
        let (local, trailer) = if lx.eat(b"xref") {
            let (mut local, trailer) = classic(&mut lx)?;
            if let Some(xs) = trailer.get(b"XRefStm").and_then(Obj::as_int) {
                // hybrid file: the stream fills in what the table leaves free
                if xs >= 0 && (xs as usize) < s.len() {
                    if let Some((more, _)) = stream_section(s, xs as usize) {
                        for (k, v) in more {
                            match local.get(&k) {
                                None | Some(Loc::Free) => {
                                    local.insert(k, v);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            (local, trailer)
        } else {
            stream_section(s, off)?
        };
        for (k, v) in local {
            map.entry(k).or_insert(v);
        }
        let prev = trailer.get(b"Prev").and_then(Obj::as_int);
        trailers.push(trailer);
        match prev {
            Some(p) if p >= 0 => off = p as usize,
            _ => break,
        }
    }
    let mut trailer = trailers.first()?.clone();
    for t in trailers.iter().skip(1) {
        for k in [&b"Root"[..], b"Info", b"Encrypt", b"ID"] {
            if !trailer.contains_key(k) {
                if let Some(v) = t.get(k) {
                    trailer.insert(k, v.clone());
                }
            }
        }
    }
    trailer.remove(b"Prev");
    trailer.remove(b"XRefStm");
    // every in-use entry must point at its own `n g obj`
    for (&n, loc) in &map {
        if let Loc::At(o, _) = *loc {
            if !header_at(s, o, n) {
                return None;
            }
        }
    }
    Some(Table { map, trailer })
}

/// True when `n g obj` starts at `o` (whitespace before it is allowed).
fn header_at(s: &[u8], o: usize, n: u32) -> bool {
    if o >= s.len() {
        return false;
    }
    let mut lx = Lexer::new(s, o);
    lx.uint() == Some(n as u64) && lx.uint().is_some() && lx.eat(b"obj")
}

/// A classic table after the `xref` keyword, and its trailer.
fn classic(lx: &mut Lexer) -> Option<(BTreeMap<u32, Loc>, Dict)> {
    let mut local = BTreeMap::new();
    loop {
        if lx.eat(b"trailer") {
            let d = match lx.obj(0) {
                Ok(Obj::Dict(d)) => d,
                _ => return None,
            };
            return Some((local, d));
        }
        let start = lx.uint()?;
        let count = lx.uint()?;
        // every entry takes at least 6 bytes ("0 0 n ")
        if count as usize > (lx.s.len() - lx.i.min(lx.s.len())) / 6 + 1 {
            return None;
        }
        for k in 0..count {
            let off = lx.uint()?;
            let generation = lx.uint()?;
            let kind = lx.word();
            let n = start.checked_add(k)?;
            if n > u32::MAX as u64 {
                return None;
            }
            let loc = match kind {
                b"n" if off > 0 && generation <= u16::MAX as u64 => {
                    Loc::At(off as usize, generation as u16)
                }
                b"n" | b"f" => Loc::Free,
                _ => return None,
            };
            // within one table the first entry for a number counts
            local.entry(n as u32).or_insert(loc);
        }
    }
}

/// A cross-reference stream object at `off`: its entries and its dictionary.
fn stream_section(s: &[u8], off: usize) -> Option<(BTreeMap<u32, Loc>, Dict)> {
    let ind = parse::indirect(s, off)?;
    let (Obj::Stream(d), Some(start)) = (&ind.obj, ind.data) else {
        return None;
    };
    if !(d.get(b"Type").is_some_and(|t| t.is_name(b"XRef")) || d.contains_key(b"W")) {
        return None;
    }
    let len = extent(s, start, d.get(b"Length").and_then(Obj::as_int));
    let raw = &s[start..start + len];
    let data = decode_direct(d, raw, MAX_XREF_STREAM)?;
    let w: Vec<usize> = d
        .get(b"W")?
        .as_array()?
        .iter()
        .map(|x| {
            x.as_int()
                .filter(|&v| (0..=8).contains(&v))
                .map(|v| v as usize)
        })
        .collect::<Option<Vec<_>>>()?;
    if w.len() != 3 {
        return None;
    }
    let row: usize = w.iter().sum();
    if row == 0 {
        return None;
    }
    let size = d.get(b"Size").and_then(Obj::as_int).unwrap_or(0).max(0);
    let index: Vec<i64> = match d.get(b"Index").and_then(Obj::as_array) {
        Some(a) => a.iter().filter_map(Obj::as_int).collect(),
        None => alloc::vec![0, size],
    };
    let mut local = BTreeMap::new();
    let mut p = 0usize;
    for pair in index.chunks(2) {
        let [first, count] = *pair else { break };
        if first < 0 || count < 0 {
            return None;
        }
        for k in 0..count {
            if p + row > data.len() {
                break;
            }
            let field = |i: usize, p: usize| -> u64 {
                let st = p + w[..i].iter().sum::<usize>();
                data[st..st + w[i]]
                    .iter()
                    .fold(0u64, |a, &b| (a << 8) | b as u64)
            };
            let t = if w[0] == 0 { 1 } else { field(0, p) };
            let (f1, f2) = (field(1, p), field(2, p));
            p += row;
            let n = first + k;
            if n > u32::MAX as i64 {
                return None;
            }
            let loc = match t {
                0 => Loc::Free,
                1 if f1 > 0 && f2 <= u16::MAX as u64 => Loc::At(f1 as usize, f2 as u16),
                2 if f1 <= u32::MAX as u64 && f2 <= u32::MAX as u64 => {
                    Loc::In(f1 as u32, f2 as u32)
                }
                _ => Loc::Free,
            };
            local.entry(n as u32).or_insert(loc);
        }
    }
    Some((local, d.clone()))
}

/// Decodes a stream whose filter parameters are direct (cross-reference
/// streams before any object can be looked up).
fn decode_direct(d: &Dict, raw: &[u8], max: usize) -> Option<Vec<u8>> {
    let filters: Vec<&[u8]> = match d.get(b"Filter") {
        None => Vec::new(),
        Some(Obj::Name(n)) => alloc::vec![n.as_slice()],
        Some(Obj::Array(a)) => a.iter().filter_map(Obj::as_name).collect(),
        _ => return None,
    };
    let parms: Vec<Option<&Dict>> = match d.get(b"DecodeParms") {
        Some(Obj::Dict(p)) => alloc::vec![Some(p)],
        Some(Obj::Array(a)) => a.iter().map(|x| x.as_dict()).collect(),
        _ => Vec::new(),
    };
    let mut data = raw.to_vec();
    for (i, f) in filters.iter().enumerate() {
        let f = Filter::from_name(f);
        if matches!(f, Filter::Image | Filter::Unknown) {
            return None;
        }
        let (out, err) = filters::apply(f, parms.get(i).copied().flatten(), &data, max);
        if err == Some(filters::FilterError::TooLarge) {
            return None;
        }
        data = out;
    }
    Some(data)
}

/// Length of the stream data starting at `start`: `/Length` when
/// `endstream` follows it, otherwise up to the next `endstream`.
pub(crate) fn extent(s: &[u8], start: usize, len: Option<i64>) -> usize {
    let start = start.min(s.len());
    if let Some(l) = len {
        if l >= 0 && (l as usize) <= s.len() - start {
            let mut e = start + l as usize;
            while e < s.len() && is_ws(s[e]) && e < start + l as usize + 4 {
                e += 1;
            }
            if s[e..].starts_with(b"endstream") {
                return l as usize;
            }
        }
    }
    match find(s, b"endstream", start) {
        Some(p) => {
            let mut e = p;
            if e > start && s[e - 1] == b'\n' {
                e -= 1;
            }
            if e > start && s[e - 1] == b'\r' {
                e -= 1;
            }
            e - start
        }
        None => match len {
            Some(l) if l >= 0 => (l as usize).min(s.len() - start),
            _ => s.len() - start,
        },
    }
}

/// Recovery: every `n g obj` in the file (the last one for a number wins)
/// and every `trailer` dictionary (later keys win).
pub(crate) fn scan(s: &[u8]) -> Table {
    let mut map = BTreeMap::new();
    let mut i = 0;
    while let Some(p) = find(s, b"obj", i) {
        i = p + 3;
        if s.get(p + 3).is_some_and(|&c| is_regular(c)) {
            continue;
        }
        // back over "<num> <generation> " before "obj"
        let mut k = p;
        let ws_end = k;
        while k > 0 && is_ws(s[k - 1]) {
            k -= 1;
        }
        if k == ws_end {
            continue;
        }
        let g_end = k;
        while k > 0 && s[k - 1].is_ascii_digit() {
            k -= 1;
        }
        if k == g_end || g_end - k > 5 {
            continue;
        }
        let g_start = k;
        while k > 0 && is_ws(s[k - 1]) {
            k -= 1;
        }
        if k == g_start {
            continue;
        }
        let n_end = k;
        while k > 0 && s[k - 1].is_ascii_digit() {
            k -= 1;
        }
        if k == n_end || n_end - k > 10 || (k > 0 && is_regular(s[k - 1])) {
            continue;
        }
        let num = parse::parse_uint(&s[k..n_end]);
        let generation = parse::parse_uint(&s[g_start..g_end]);
        if let (Some(n), Some(g)) = (num, generation) {
            if n <= u32::MAX as u64 && g <= u16::MAX as u64 {
                map.insert(n as u32, Loc::At(k, g as u16));
            }
        }
    }
    let mut trailer = Dict::new();
    let mut i = 0;
    while let Some(p) = find(s, b"trailer", i) {
        i = p + 7;
        let mut lx = Lexer::new(s, p + 7);
        if let Ok(Obj::Dict(d)) = lx.obj(0) {
            for (k, v) in d.iter() {
                if matches!(k, b"Root" | b"Info" | b"Encrypt" | b"ID") {
                    trailer.insert(k, v.clone());
                }
            }
        }
    }
    Table { map, trailer }
}

// ---------------------------------------------------------------- revisions

/// How a revision's cross-reference section is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrefKind {
    /// A classic `xref` table.
    Table,
    /// A cross-reference stream (PDF 1.5+).
    Stream,
    /// A classic table whose trailer points at a cross-reference stream too (`/XRefStm`).
    Hybrid,
}

/// One saved state of a file (incremental saves append a new one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    /// Where this revision ends: just after its `%%EOF` and the line end
    /// after it. `Doc::open(&bytes[..end])` opens the file as it was then.
    pub end: usize,
    /// Byte offset of this revision's cross-reference section.
    pub startxref: usize,
    /// How that section is stored.
    pub xref_kind: XrefKind,
    /// `/Prev`: the offset of the previous revision's section, if any.
    pub prev: Option<usize>,
}

/// The revisions of a file, oldest first, found by following `/Prev` from
/// the last `startxref`. A section that no `startxref` points at (the
/// main table of a linearized file, whose `startxref` points at the
/// first-page table) belongs to the revision after it, and `%%EOF` markers
/// outside the chain (the first part of a linearized file, junk) do not
/// count. Empty when the file has no readable chain (a damaged file).
pub fn revisions(s: &[u8]) -> Vec<Revision> {
    // every startxref value and the position just after its line
    let mut sx: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while let Some(p) = find(s, b"startxref", i) {
        i = p + 9;
        let mut lx = Lexer::new(s, p + 9);
        if let Some(v) = lx.uint() {
            sx.push((p, v as usize));
        }
    }
    let Some(&(_, mut off)) = sx.last() else {
        return Vec::new();
    };
    let mut out: Vec<Revision> = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..MAX_SECTIONS {
        if !seen.insert(off) || off >= s.len() {
            break;
        }
        let mut lx = Lexer::new(s, off);
        let (kind, trailer) = if lx.eat(b"xref") {
            match classic(&mut lx) {
                Some((_, t)) => {
                    let k = if t.contains_key(b"XRefStm") {
                        XrefKind::Hybrid
                    } else {
                        XrefKind::Table
                    };
                    (k, t)
                }
                None => break,
            }
        } else {
            match stream_section(s, off) {
                Some((_, t)) => (XrefKind::Stream, t),
                None => break,
            }
        };
        let prev = trailer
            .get(b"Prev")
            .and_then(Obj::as_int)
            .filter(|&p| p >= 0)
            .map(|p| p as usize);
        // the first startxref after this section that points at it
        if let Some(&(p, _)) = sx.iter().find(|&&(p, v)| v == off && p > off) {
            let end = match find(s, b"%%EOF", p) {
                Some(e) => {
                    let mut e = e + 5;
                    if s.get(e) == Some(&b'\r') {
                        e += 1;
                    }
                    if s.get(e) == Some(&b'\n') {
                        e += 1;
                    }
                    e
                }
                None => s.len(),
            };
            if out.iter().all(|r| r.end != end) {
                out.push(Revision {
                    end,
                    startxref: off,
                    xref_kind: kind,
                    prev,
                });
            }
        }
        match prev {
            Some(p) => off = p,
            None => break,
        }
    }
    out.sort_by_key(|r| r.end);
    out
}
