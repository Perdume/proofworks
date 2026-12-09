//! Writing: assembling picked pages into a new file, and saving a document
//! with some streams replaced. Always a classic cross-reference table.

use crate::doc::{Doc, EncryptDict, Hook, Kind};
use crate::obj::{Dict, Obj, write_dict, write_int, write_obj};
use crate::{Error, R};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

/// A stream to replace in [`Doc::assemble_with_replacements`]: object
/// number, dictionary entries to set (a `Null` value removes the key), and
/// the new stored (encoded) data.
pub type Replacement = (u32, Dict, Vec<u8>);

struct Out<'a> {
    buf: Vec<u8>,
    xref: Vec<(u32, usize, u16)>,
    enc: Option<(&'a EncryptDict, Hook<'a>)>,
    enc_num: Option<u32>,
}

fn encrypt_strings(o: &mut Obj, n: u32, g: u16, hook: Hook, depth: usize) {
    if depth > crate::parse::MAX_DEPTH {
        return;
    }
    match o {
        Obj::Str(s) => *s = hook(n, g, Kind::String, s),
        Obj::Array(a) => a
            .iter_mut()
            .for_each(|x| encrypt_strings(x, n, g, hook, depth + 1)),
        Obj::Dict(d) | Obj::Stream(d) => d
            .values_mut()
            .for_each(|x| encrypt_strings(x, n, g, hook, depth + 1)),
        _ => {}
    }
}

fn is_identity_crypt(d: &Dict) -> bool {
    let first = match d.get(b"Filter") {
        Some(Obj::Name(n)) => Some(n.as_slice()),
        Some(Obj::Array(a)) => a.first().and_then(Obj::as_name),
        _ => None,
    };
    first == Some(b"Crypt")
}

impl<'a> Out<'a> {
    fn new(version: &str, enc: Option<(&'a EncryptDict, Hook<'a>)>) -> Out<'a> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"%PDF-");
        buf.extend_from_slice(version.as_bytes());
        buf.extend_from_slice(b"\n%\xE2\xE3\xCF\xD3\n");
        Out {
            buf,
            xref: Vec::new(),
            enc,
            enc_num: None,
        }
    }

    /// Writes `n g obj`. A stream is `Obj::Stream(dict)` plus its data;
    /// `/Length` is set here. Strings and data go through the encryption hook.
    fn object(&mut self, n: u32, g: u16, obj: Obj, data: Option<&[u8]>) {
        let mut obj = obj;
        let mut owned: Option<Vec<u8>> = None;
        if let (Some((e, hook)), false) = (self.enc, Some(n) == self.enc_num) {
            encrypt_strings(&mut obj, n, g, hook, 0);
            if let (Some(d), Some(data)) = (obj.as_dict(), data) {
                let meta = d.get(b"Type").is_some_and(|t| t.is_name(b"Metadata"));
                if !(meta && !e.encrypt_metadata()) && !is_identity_crypt(d) {
                    owned = Some(hook(n, g, Kind::Stream, data));
                }
            }
        }
        let data = owned.as_deref().or(data);
        self.xref.push((n, self.buf.len(), g));
        write_int(&mut self.buf, n as i64);
        self.buf.push(b' ');
        write_int(&mut self.buf, g as i64);
        self.buf.extend_from_slice(b" obj\n");
        match (obj, data) {
            (Obj::Stream(mut d) | Obj::Dict(mut d), Some(data)) => {
                d.insert(b"Length", Obj::Int(data.len() as i64));
                write_dict(&mut self.buf, &d);
                self.buf.extend_from_slice(b"\nstream\n");
                self.buf.extend_from_slice(data);
                self.buf.extend_from_slice(b"\nendstream");
            }
            (o, _) => write_obj(&mut self.buf, &o),
        }
        self.buf.extend_from_slice(b"\nendobj\n");
    }

    fn finish(mut self, mut trailer: Dict) -> Vec<u8> {
        self.xref.sort_unstable_by_key(|x| x.0);
        self.xref.dedup_by_key(|x| x.0);
        let size = self.xref.last().map_or(1, |x| x.0 + 1);
        let at = self.buf.len();
        let mut s = String::new();
        use core::fmt::Write as _;
        // one subsection per run of numbers in use, so a file whose objects
        // have high, sparse numbers does not get a table of every number
        let _ = writeln!(s, "xref");
        let mut k = 0;
        let mut first_run = true;
        while k < self.xref.len() || first_run {
            let start = if first_run { 0 } else { self.xref[k].0 };
            let mut end = k;
            let mut next = start + if first_run { 1 } else { 0 };
            while end < self.xref.len() && self.xref[end].0 == next {
                end += 1;
                next += 1;
            }
            let _ = writeln!(s, "{start} {}", next - start);
            if first_run {
                s.push_str("0000000000 65535 f \n");
            }
            for e in &self.xref[k..end] {
                let _ = writeln!(s, "{:010} {:05} n ", e.1, e.2);
            }
            k = end;
            first_run = false;
        }
        self.buf.extend_from_slice(s.as_bytes());
        trailer.insert(b"Size", Obj::Int(size as i64));
        self.buf.extend_from_slice(b"trailer\n");
        write_dict(&mut self.buf, &trailer);
        let mut s = String::new();
        let _ = write!(s, "\nstartxref\n{at}\n%%EOF\n");
        self.buf.extend_from_slice(s.as_bytes());
        self.buf
    }

    /// Writes the `/Encrypt` dictionary (never encrypted) and adds `/Encrypt`
    /// and `/ID` to the trailer.
    fn encrypt_trailer(&mut self, n: u32, trailer: &mut Dict) {
        if let Some((e, _)) = self.enc {
            self.enc_num = Some(n);
            self.object(n, 0, Obj::Dict(e.dict.clone()), None);
            trailer.insert(b"Encrypt", Obj::Ref(n, 0));
            if !e.id.is_empty() {
                trailer.insert(
                    b"ID",
                    Obj::Array(e.id.iter().map(|i| Obj::Str(i.clone())).collect()),
                );
            }
        }
    }
}

/// Copies objects from the source documents, renumbering them.
struct Copier<'a> {
    docs: &'a [Doc],
    maps: Vec<BTreeMap<u32, u32>>,
    pages: Vec<BTreeMap<u32, u32>>,
    queue: VecDeque<(usize, u32)>,
    next: u32,
    names: Vec<Option<BTreeMap<Vec<u8>, Obj>>>,
}

impl Copier<'_> {
    fn map(&mut self, d: usize, o: &Obj, depth: usize) -> Obj {
        if depth > crate::parse::MAX_DEPTH {
            return Obj::Null;
        }
        match o {
            Obj::Ref(n, _) => self.map_ref(d, *n),
            Obj::Array(a) => Obj::Array(a.iter().map(|x| self.map(d, x, depth + 1)).collect()),
            Obj::Dict(x) => Obj::Dict(self.map_dict(d, x, depth + 1)),
            Obj::Stream(x) => Obj::Stream(self.map_dict(d, x, depth + 1)),
            other => other.clone(),
        }
    }

    fn map_ref(&mut self, d: usize, n: u32) -> Obj {
        let docs = self.docs;
        let doc = &docs[d];
        if doc.tree.contains(&n) {
            return match self.pages[d].get(&n) {
                Some(&x) => Obj::Ref(x, 0),
                None => Obj::Null,
            };
        }
        if n == doc.catalog || !doc.objs.contains_key(&n) {
            return Obj::Null;
        }
        if let Some(&x) = self.maps[d].get(&n) {
            return Obj::Ref(x, 0);
        }
        let x = self.next;
        self.next += 1;
        self.maps[d].insert(n, x);
        self.queue.push_back((d, n));
        Obj::Ref(x, 0)
    }

    fn map_dict(&mut self, d: usize, x: &Dict, depth: usize) -> Dict {
        let mut out = Dict::new();
        for (k, v) in x.iter() {
            match k {
                b"Dest" => {
                    if let Some(nd) = self.map_dest(d, v, depth) {
                        out.insert(k, nd);
                    }
                }
                b"A" => {
                    let docs = self.docs;
                    let doc = &docs[d];
                    let a = doc.res(v);
                    let goto = a
                        .as_dict()
                        .is_some_and(|a| a.get(b"S").is_some_and(|s| doc.res(s).is_name(b"GoTo")));
                    if !goto {
                        let m = self.map(d, v, depth + 1);
                        out.insert(k, m);
                        continue;
                    }
                    let a = a.as_dict().cloned().unwrap_or_default();
                    let Some(dest) = a.get(b"D").and_then(|dd| self.map_dest(d, dd, depth)) else {
                        continue; // the target page is not in the new file
                    };
                    let mut na = Dict::new();
                    for (ak, av) in a.iter() {
                        if ak != b"D" && ak != b"Next" {
                            let m = self.map(d, av, depth + 1);
                            na.insert(ak, m);
                        }
                    }
                    na.insert(b"D", dest);
                    out.insert(k, Obj::Dict(na));
                }
                _ => {
                    let m = self.map(d, v, depth + 1);
                    out.insert(k, m);
                }
            }
        }
        out
    }

    /// An explicit destination whose page is in the new file, or `None`.
    fn map_dest(&mut self, d: usize, v: &Obj, depth: usize) -> Option<Obj> {
        let docs = self.docs;
        let doc = &docs[d];
        let mut dest = doc.res(v).clone();
        if let Obj::Name(n) | Obj::Str(n) = &dest {
            if self.names[d].is_none() {
                self.names[d] = Some(doc.named_dests());
            }
            dest = self.names[d].as_ref()?.get(n.as_slice())?.clone();
        }
        if let Obj::Dict(x) = &dest {
            dest = doc.res(x.get(b"D")?).clone();
        }
        let a = dest.as_array()?;
        let (p, _) = a.first()?.as_ref()?;
        if !doc.tree.contains(&p) {
            return None;
        }
        let x = *self.pages[d].get(&p)?;
        let mut na = alloc::vec![Obj::Ref(x, 0)];
        for e in &a[1..] {
            na.push(self.map(d, e, depth + 1));
        }
        Some(Obj::Array(na))
    }
}

fn out_version(docs: &[Doc], used: &BTreeSet<usize>) -> String {
    let mut best = (1u32, 4u32);
    for &d in used {
        let v = docs[d].version().as_bytes();
        let mut it = v.split(|&c| c == b'.');
        let maj = it
            .next()
            .and_then(crate::parse::parse_uint)
            .unwrap_or(1)
            .min(9) as u32;
        let min = it
            .next()
            .and_then(crate::parse::parse_uint)
            .unwrap_or(0)
            .min(9) as u32;
        best = best.max((maj, min));
    }
    alloc::format!("{}.{}", best.0, best.1)
}

/// Writes a new PDF whose pages are `picks` in order: `(document index, page
/// index, extra clockwise turn in degrees)`, the turn a multiple of 90
/// (negative turns counter-clockwise). The same page may be picked more than
/// once. Only objects the chosen pages reach are written, renumbered, with a
/// classic cross-reference table.
pub fn assemble(docs: &[Doc], picks: &[(usize, usize, i32)]) -> R<Vec<u8>> {
    assemble_with(docs, picks, None)
}

/// [`assemble`], encrypting the output with `encrypt`: its dictionary is
/// written as `/Encrypt` (with `/ID` in the trailer), and the hook is called
/// with the new object numbers for every string and stream, except the
/// `/Encrypt` dictionary itself and metadata streams when
/// `/EncryptMetadata` is false (ISO 32000-2 §7.6.2).
pub fn assemble_with(
    docs: &[Doc],
    picks: &[(usize, usize, i32)],
    encrypt: Option<(&EncryptDict, Hook)>,
) -> R<Vec<u8>> {
    if picks.is_empty() {
        return Err(Error::Usage("no pages to write"));
    }
    for &(d, p, r) in picks {
        if d >= docs.len() || p >= docs[d].page_count() {
            return Err(Error::Usage("page index out of range"));
        }
        if r % 90 != 0 {
            return Err(Error::Usage("a turn must be a multiple of 90 degrees"));
        }
    }
    if picks.len() > u32::MAX as usize / 2 {
        return Err(Error::TooLarge("page count"));
    }
    let used: BTreeSet<usize> = picks.iter().map(|p| p.0).collect();
    let mut c = Copier {
        docs,
        maps: alloc::vec![BTreeMap::new(); docs.len()],
        pages: alloc::vec![BTreeMap::new(); docs.len()],
        queue: VecDeque::new(),
        next: 3 + picks.len() as u32,
        names: alloc::vec![None; docs.len()],
    };
    for (k, &(d, p, _)) in picks.iter().enumerate() {
        c.pages[d]
            .entry(docs[d].pages[p].num)
            .or_insert(3 + k as u32);
    }
    let mut out = Out::new(&out_version(docs, &used), encrypt);
    let mut cat = Dict::new();
    cat.insert(b"Type", Obj::Name(b"Catalog".to_vec()));
    cat.insert(b"Pages", Obj::Ref(2, 0));
    out.object(1, 0, Obj::Dict(cat), None);
    let mut pages = Dict::new();
    pages.insert(b"Type", Obj::Name(b"Pages".to_vec()));
    pages.insert(
        b"Kids",
        Obj::Array(
            (0..picks.len())
                .map(|k| Obj::Ref(3 + k as u32, 0))
                .collect(),
        ),
    );
    pages.insert(b"Count", Obj::Int(picks.len() as i64));
    out.object(2, 0, Obj::Dict(pages), None);
    for (k, &(d, p, turn)) in picks.iter().enumerate() {
        let doc = &docs[d];
        let page = &doc.pages[p];
        let own = doc
            .objs
            .get(&page.num)
            .and_then(|s| s.obj.as_dict())
            .cloned()
            .unwrap_or_default();
        let mut pd = Dict::new();
        pd.insert(b"Type", Obj::Name(b"Page".to_vec()));
        pd.insert(b"Parent", Obj::Ref(2, 0));
        for (key, v) in own.iter().chain(page.inherited.iter()) {
            if matches!(key, b"Type" | b"Parent" | b"Rotate" | b"B") || pd.contains_key(key) {
                continue;
            }
            let m = c.map(d, v, 0);
            pd.insert(key, m);
        }
        let rot = (doc.page_rotate(p) as i64 + turn as i64).rem_euclid(360);
        if rot != 0 {
            pd.insert(b"Rotate", Obj::Int(rot));
        }
        out.object(3 + k as u32, 0, Obj::Dict(pd), None);
    }
    while let Some((d, n)) = c.queue.pop_front() {
        let x = c.maps[d][&n];
        let slot = &docs[d].objs[&n];
        let o = c.map(d, &slot.obj, 0);
        let data = slot
            .data
            .as_ref()
            .map(|_| docs[d].stream_raw(n).unwrap_or(&[]));
        out.object(x, 0, o, data);
    }
    let mut trailer = Dict::new();
    trailer.insert(b"Root", Obj::Ref(1, 0));
    let n = c.next;
    out.encrypt_trailer(n, &mut trailer);
    Ok(out.finish(trailer))
}

impl Doc {
    /// Writes the whole document again with the streams in `replacements`
    /// replaced: each one's `/Filter`, `/DecodeParms`, `/DL` and `/Length` are
    /// removed, its new entries set (`Null` removes a key), its data
    /// replaced. Every object reachable from the trailer keeps its number
    /// and its bytes; objects nothing refers to (earlier revisions,
    /// cross-reference and object streams) are not written. The result is
    /// not encrypted.
    pub fn assemble_with_replacements(&self, replacements: &[Replacement]) -> R<Vec<u8>> {
        let mut reps: BTreeMap<u32, &Replacement> = BTreeMap::new();
        for r in replacements {
            if !matches!(self.get(r.0), Some(Obj::Stream(_))) {
                return Err(Error::Usage("a replaced object is not a stream"));
            }
            reps.insert(r.0, r);
        }
        // reachable objects
        let mut keep = BTreeSet::new();
        let mut todo: Vec<u32> = Vec::new();
        for k in [&b"Root"[..], b"Info"] {
            if let Some((n, _)) = self.trailer.get(k).and_then(Obj::as_ref) {
                todo.push(n);
            }
        }
        fn refs(o: &Obj, v: &mut Vec<u32>, depth: usize) {
            if depth > crate::parse::MAX_DEPTH {
                return;
            }
            match o {
                Obj::Ref(n, _) => v.push(*n),
                Obj::Array(a) => a.iter().for_each(|x| refs(x, v, depth + 1)),
                Obj::Dict(d) | Obj::Stream(d) => d.iter().for_each(|(_, x)| refs(x, v, depth + 1)),
                _ => {}
            }
        }
        while let Some(n) = todo.pop() {
            if !self.objs.contains_key(&n) || !keep.insert(n) {
                continue;
            }
            refs(&self.objs[&n].obj, &mut todo, 0);
            if let Some(r) = reps.get(&n) {
                refs(&Obj::Dict(r.1.clone()), &mut todo, 0);
            }
        }
        let mut out = Out::new(self.version(), None);
        for &n in &keep {
            let slot = &self.objs[&n];
            match (&slot.obj, reps.get(&n)) {
                (Obj::Stream(d), Some(r)) => {
                    let mut d = d.clone();
                    for k in [&b"Filter"[..], b"DecodeParms", b"DL", b"Length"] {
                        d.remove(k);
                    }
                    for (k, v) in r.1.iter() {
                        match v {
                            Obj::Null => {
                                d.remove(k);
                            }
                            _ => d.insert(k, v.clone()),
                        }
                    }
                    out.object(n, slot.generation, Obj::Stream(d), Some(&r.2));
                }
                (o, _) => {
                    let data = slot
                        .data
                        .as_ref()
                        .map(|_| self.stream_raw(n).unwrap_or(&[]));
                    out.object(n, slot.generation, o.clone(), data);
                }
            }
        }
        let mut trailer = Dict::new();
        for k in [&b"Root"[..], b"Info"] {
            if let Some(v @ Obj::Ref(n, _)) = self.trailer.get(k) {
                if keep.contains(n) {
                    trailer.insert(k, v.clone());
                }
            }
        }
        if let Some(Obj::Array(id)) = self.trailer.get(b"ID") {
            if self.encrypt_dict().is_none() {
                trailer.insert(b"ID", Obj::Array(id.clone()));
            }
        }
        Ok(out.finish(trailer))
    }
}
