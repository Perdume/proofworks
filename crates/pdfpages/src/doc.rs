//! An opened PDF: objects, page tree, and the read-only API.

use crate::filters::{self, Filter, FilterError};
use crate::obj::{Dict, Obj};
use crate::parse;
use crate::xref::{self, Loc};
use crate::{Error, R};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

/// Which kind of data an encryption hook is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A string inside an object.
    String,
    /// A stream's data.
    Stream,
}

/// An encryption or decryption hook: `(object number, generation, kind,
/// bytes) -> bytes`. The engine never computes keys; the caller does
/// (ISO 32000-2 §7.6) and is called once per string and per stream.
pub type Hook<'a> = &'a dyn Fn(u32, u16, Kind, &[u8]) -> Vec<u8>;

/// The `/Encrypt` dictionary of a file and its `/ID`, as found.
#[derive(Clone, Debug, PartialEq)]
pub struct EncryptDict {
    /// The dictionary, with indirect values resolved one level.
    pub dict: Dict,
    /// The strings of the trailer's `/ID` array (usually two).
    pub id: Vec<Vec<u8>>,
}

impl EncryptDict {
    /// `/EncryptMetadata` (true when absent).
    pub fn encrypt_metadata(&self) -> bool {
        !matches!(self.dict.get(b"EncryptMetadata"), Some(Obj::Bool(false)))
    }
}

/// Size and turn of one page, as a viewer shows it before drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageInfo {
    /// `/MediaBox` (inherited if need be), `[x0 y0 x1 y1]` with x0 <= x1,
    /// y0 <= y1; US Letter when the file gives none.
    pub media_box: [f64; 4],
    /// `/CropBox` (inherited if need be), or the media box when there is none.
    pub crop_box: [f64; 4],
    /// `/Rotate` normalised to 0, 90, 180 or 270 (clockwise); a value that is
    /// not a multiple of 90 counts as 0, as in poppler.
    pub rotate: u16,
}

#[derive(Clone, Debug)]
pub(crate) enum Data {
    /// A range of the file.
    Src(usize, usize),
    /// Decrypted bytes.
    Own(Vec<u8>),
}

#[derive(Clone, Debug)]
pub(crate) struct Slot {
    pub generation: u16,
    pub obj: Obj,
    pub data: Option<Data>,
}

#[derive(Clone, Debug)]
pub(crate) struct Page {
    pub num: u32,
    /// Inheritable entries the leaf lacks, from its ancestors.
    pub inherited: Dict,
}

/// An opened PDF.
#[derive(Clone, Debug)]
pub struct Doc {
    pub(crate) src: Vec<u8>,
    pub(crate) objs: BTreeMap<u32, Slot>,
    pub(crate) trailer: Dict,
    pub(crate) pages: Vec<Page>,
    /// Every node of the page tree (`/Pages` and `/Page` objects).
    pub(crate) tree: BTreeSet<u32>,
    pub(crate) catalog: u32,
    version: String,
    recovered: bool,
    encrypt: Option<EncryptDict>,
}

pub(crate) const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
/// Deepest chain of references followed by `resolve`.
const MAX_REFS: usize = 32;
/// Most pages read.
const MAX_PAGES: usize = 1 << 20;
/// Largest object stream accepted, decoded.
const MAX_OBJSTM: usize = 64 << 20;
/// Largest total of decoded object streams for one file.
const MAX_OBJSTM_TOTAL: usize = 256 << 20;
/// Largest output of [`Doc::stream_decoded`].
pub const MAX_DECODED: usize = 512 << 20;

#[derive(Clone, Copy)]
enum Mode<'a> {
    Plain,
    Hook(Hook<'a>),
    Raw,
}

/// The `/Encrypt` dictionary and `/ID` of a file, or `None` when it is not
/// encrypted. Use it to derive the key before [`Doc::open_with`].
pub fn encryption(bytes: &[u8]) -> R<Option<EncryptDict>> {
    Ok(open_inner(bytes, Mode::Raw)?.encrypt)
}

fn header(b: &[u8]) -> Option<String> {
    let p = parse::find(&b[..b.len().min(1024)], b"%PDF-", 0)?;
    let v: String = b[p + 5..]
        .iter()
        .take(4)
        .take_while(|c| c.is_ascii_digit() || **c == b'.')
        .map(|&c| c as char)
        .collect();
    Some(if v.is_empty() { String::from("1.4") } else { v })
}

fn version_key(v: &[u8]) -> (u32, u32) {
    let mut it = v.split(|&c| c == b'.');
    let num = |x: Option<&[u8]>| {
        x.and_then(parse::parse_uint)
            .map(|n| n.min(99) as u32)
            .unwrap_or(0)
    };
    (num(it.next()), num(it.next()))
}

fn open_inner(b: &[u8], mode: Mode) -> R<Doc> {
    let version = header(b).ok_or(Error::NotPdf)?;
    let src = b.to_vec();
    let first = match xref::read(&src) {
        Some(t) => match build(&src, t, false, mode) {
            Ok(p) => Some(p),
            Err(e @ (Error::Encrypted | Error::TooLarge(_))) => return Err(e),
            Err(_) => None,
        },
        None => None,
    };
    let p = match first {
        Some(p) => p,
        None => build(&src, xref::scan(&src), true, mode)?,
    };
    let mut version = version;
    if let Some(v) = p.catalog_version {
        if version_key(v.as_bytes()) > version_key(version.as_bytes()) {
            version = v;
        }
    }
    Ok(Doc {
        src,
        objs: p.objs,
        trailer: p.trailer,
        pages: p.pages,
        tree: p.tree,
        catalog: p.catalog,
        version,
        recovered: p.recovered,
        encrypt: p.encrypt,
    })
}

struct Parts {
    objs: BTreeMap<u32, Slot>,
    trailer: Dict,
    pages: Vec<Page>,
    tree: BTreeSet<u32>,
    catalog: u32,
    catalog_version: Option<String>,
    recovered: bool,
    encrypt: Option<EncryptDict>,
}

fn slot_data<'a>(src: &'a [u8], s: &'a Slot) -> &'a [u8] {
    match &s.data {
        Some(Data::Src(a, l)) => &src[*a..*a + *l],
        Some(Data::Own(v)) => v,
        None => &[],
    }
}

fn decrypt_strings(o: &mut Obj, n: u32, g: u16, hook: Hook, depth: usize) {
    if depth > parse::MAX_DEPTH {
        return;
    }
    match o {
        Obj::Str(s) => *s = hook(n, g, Kind::String, s),
        Obj::Array(a) => a
            .iter_mut()
            .for_each(|x| decrypt_strings(x, n, g, hook, depth + 1)),
        Obj::Dict(d) | Obj::Stream(d) => d
            .values_mut()
            .for_each(|x| decrypt_strings(x, n, g, hook, depth + 1)),
        _ => {}
    }
}

fn build(src: &[u8], table: xref::Table, recovered: bool, mode: Mode) -> R<Parts> {
    let mut objs: BTreeMap<u32, Slot> = BTreeMap::new();
    // file position each object was defined at (scan mode: later wins)
    let mut pos: BTreeMap<u32, usize> = BTreeMap::new();
    let mut pending: Vec<(u32, usize, Option<Obj>)> = Vec::new();
    let mut in_stm: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for (&num, loc) in &table.map {
        match *loc {
            Loc::At(off, _) => {
                let Some(ind) = parse::indirect(src, off) else {
                    continue;
                };
                if ind.num != num {
                    continue;
                }
                if let (Obj::Stream(d), Some(st)) = (&ind.obj, ind.data) {
                    pending.push((num, st, d.get(b"Length").cloned()));
                }
                pos.insert(num, off);
                objs.insert(
                    num,
                    Slot {
                        generation: ind.generation,
                        obj: ind.obj,
                        data: None,
                    },
                );
            }
            Loc::In(c, i) => in_stm.entry(c).or_default().push((num, i)),
            Loc::Free => {}
        }
    }
    for (num, st, len) in pending {
        let l = match len {
            Some(Obj::Int(l)) => Some(l),
            Some(Obj::Ref(r, _)) => objs.get(&r).and_then(|s| s.obj.as_int()),
            _ => None,
        };
        let l = xref::extent(src, st, l);
        if let Some(s) = objs.get_mut(&num) {
            s.data = Some(Data::Src(st, l));
        }
    }
    let mut trailer = table.trailer;
    if recovered {
        // cross-reference streams carry the trailer keys in PDF 1.5+ files
        let mut xs: Vec<(usize, u32)> = objs
            .iter()
            .filter(|(_, s)| {
                s.obj
                    .as_dict()
                    .is_some_and(|d| d.get(b"Type").is_some_and(|t| t.is_name(b"XRef")))
            })
            .map(|(&n, _)| (pos[&n], n))
            .collect();
        xs.sort();
        for (_, n) in xs.iter().rev() {
            if let Some(d) = objs[n].obj.as_dict() {
                for k in [&b"Root"[..], b"Info", b"Encrypt", b"ID"] {
                    if !trailer.contains_key(k) {
                        if let Some(v) = d.get(k) {
                            trailer.insert(k, v.clone());
                        }
                    }
                }
            }
        }
        // every object stream's contents
        let mut stms: Vec<(usize, u32)> = objs
            .iter()
            .filter(|(_, s)| {
                matches!(&s.obj, Obj::Stream(d) if d.get(b"Type").is_some_and(|t| t.is_name(b"ObjStm")))
            })
            .map(|(&n, _)| (pos[&n], n))
            .collect();
        stms.sort();
        for (_, c) in stms {
            in_stm.entry(c).or_default();
        }
    }
    // encryption
    let enc_ref = trailer.get(b"Encrypt").cloned();
    let mut encrypt = None;
    let mut enc_num = None;
    if let Some(e) = &enc_ref {
        if let Mode::Plain = mode {
            return Err(Error::Encrypted);
        }
        let d = match e {
            Obj::Ref(n, _) => {
                enc_num = Some(*n);
                objs.get(n).and_then(|s| s.obj.as_dict()).cloned()
            }
            Obj::Dict(d) => Some(d.clone()),
            _ => None,
        };
        let mut d = d.unwrap_or_default();
        for v in d.values_mut() {
            if let Obj::Ref(n, _) = v {
                if let Some(s) = objs.get(n) {
                    if !matches!(s.obj, Obj::Stream(_)) {
                        *v = s.obj.clone();
                    }
                }
            }
        }
        let id = match trailer.get(b"ID") {
            Some(Obj::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(<[u8]>::to_vec))
                .collect(),
            _ => Vec::new(),
        };
        encrypt = Some(EncryptDict { dict: d, id });
    }
    if let (Mode::Hook(hook), Some(enc)) = (mode, &encrypt) {
        let meta = enc.encrypt_metadata();
        for (&n, s) in objs.iter_mut() {
            if Some(n) == enc_num {
                continue;
            }
            let d = s.obj.as_dict();
            let ty = d.and_then(|d| d.get(b"Type"));
            if matches!(s.obj, Obj::Stream(_)) && ty.is_some_and(|t| t.is_name(b"XRef")) {
                continue;
            }
            let skip_data =
                (!meta && ty.is_some_and(|t| t.is_name(b"Metadata"))) || identity_crypt(d);
            decrypt_strings(&mut s.obj, n, s.generation, hook, 0);
            if s.data.is_some() && !skip_data {
                let plain = hook(n, s.generation, Kind::Stream, slot_data(src, s));
                s.data = Some(Data::Own(plain));
            }
        }
    }
    // object streams
    let mut budget = MAX_OBJSTM_TOTAL;
    for (c, wanted) in in_stm {
        let Some(cs) = objs.get(&c) else { continue };
        let Obj::Stream(cd) = &cs.obj else { continue };
        if matches!(mode, Mode::Raw) && encrypt.is_some() {
            continue; // still encrypted: nothing to read
        }
        let cpos = pos.get(&c).copied().unwrap_or(0);
        let n = cd.get(b"N").and_then(Obj::as_int).unwrap_or(0);
        let first = cd.get(b"First").and_then(Obj::as_int).unwrap_or(-1);
        if n <= 0 || first < 0 {
            continue;
        }
        let cap = MAX_OBJSTM.min(budget);
        let Ok(data) = decode_with(&objs, cd, slot_data(src, cs), cap) else {
            if budget < MAX_OBJSTM {
                return Err(Error::TooLarge("object streams"));
            }
            continue;
        };
        budget = budget.saturating_sub(data.len());
        let n = (n as usize).min(data.len() / 2 + 1);
        let mut lx = parse::Lexer::new(&data, 0);
        let mut heads: Vec<(u32, usize)> = Vec::with_capacity(n);
        for _ in 0..n {
            let (Some(num), Some(off)) = (lx.uint(), lx.uint()) else {
                break;
            };
            if num > u32::MAX as u64 {
                break;
            }
            heads.push((num as u32, off as usize));
        }
        let put = |num: u32, off: usize, objs: &mut BTreeMap<u32, Slot>| {
            let at = (first as usize).saturating_add(off);
            if at >= data.len() {
                return;
            }
            let mut lx = parse::Lexer::new(&data, at);
            let obj = lx.obj(0).unwrap_or(Obj::Null);
            objs.insert(
                num,
                Slot {
                    generation: 0,
                    obj,
                    data: None,
                },
            );
        };
        if recovered {
            for &(num, off) in &heads {
                // a later direct definition wins over this object stream
                if pos.get(&num).is_some_and(|&p| p > cpos) {
                    continue;
                }
                pos.insert(num, cpos);
                put(num, off, &mut objs);
            }
        } else {
            for (num, idx) in wanted {
                let off = match heads.get(idx as usize) {
                    Some(&(m, o)) if m == num => Some(o),
                    _ => heads.iter().find(|(m, _)| *m == num).map(|&(_, o)| o),
                };
                if let Some(o) = off {
                    put(num, o, &mut objs);
                }
            }
        }
    }
    // catalog
    let mut catalog = match trailer.get(b"Root") {
        Some(Obj::Ref(n, _)) if objs.get(n).is_some_and(|s| s.obj.as_dict().is_some()) => Some(*n),
        _ => None,
    };
    if catalog.is_none() && recovered {
        catalog = objs
            .iter()
            .filter(|(_, s)| {
                s.obj
                    .as_dict()
                    .is_some_and(|d| d.get(b"Type").is_some_and(|t| t.is_name(b"Catalog")))
            })
            .max_by_key(|(n, _)| pos.get(n).copied().unwrap_or(0))
            .map(|(&n, _)| n);
        if let Some(c) = catalog {
            trailer.insert(b"Root", Obj::Ref(c, 0));
        }
    }
    if matches!(mode, Mode::Raw) {
        return Ok(Parts {
            objs,
            trailer,
            pages: Vec::new(),
            tree: BTreeSet::new(),
            catalog: catalog.unwrap_or(0),
            catalog_version: None,
            recovered,
            encrypt,
        });
    }
    let catalog = catalog.ok_or(Error::Damaged("no document catalog"))?;
    let cat = objs[&catalog].obj.as_dict().cloned().unwrap_or_default();
    let catalog_version = cat.get(b"Version").and_then(|v| {
        let v = resolve_in(&objs, v);
        v.as_name().map(|n| n.iter().map(|&c| c as char).collect())
    });
    let root = match cat.get(b"Pages") {
        Some(Obj::Ref(n, _)) => *n,
        _ => return Err(Error::Damaged("no page tree")),
    };
    let (pages, tree) = walk_pages(&objs, root)?;
    if pages.is_empty() {
        return Err(Error::Damaged("no pages"));
    }
    Ok(Parts {
        objs,
        trailer,
        pages,
        tree,
        catalog,
        catalog_version,
        recovered,
        encrypt,
    })
}

/// A `/Crypt` first filter naming the Identity crypt filter (or none).
fn identity_crypt(d: Option<&Dict>) -> bool {
    let Some(d) = d else { return false };
    let first = match d.get(b"Filter") {
        Some(Obj::Name(n)) => Some(n.as_slice()),
        Some(Obj::Array(a)) => a.first().and_then(Obj::as_name),
        _ => None,
    };
    if first != Some(b"Crypt") {
        return false;
    }
    let parms = match d.get(b"DecodeParms") {
        Some(Obj::Dict(p)) => Some(p),
        Some(Obj::Array(a)) => a.first().and_then(Obj::as_dict),
        _ => None,
    };
    parms
        .and_then(|p| p.get(b"Name"))
        .is_none_or(|n| n.is_name(b"Identity"))
}

fn resolve_in<'a>(objs: &'a BTreeMap<u32, Slot>, mut o: &'a Obj) -> &'a Obj {
    for _ in 0..MAX_REFS {
        match o {
            Obj::Ref(n, _) => match objs.get(n) {
                Some(s) => o = &s.obj,
                None => return &Obj::Null,
            },
            _ => return o,
        }
    }
    &Obj::Null
}

/// The filter chain of a stream dictionary: (filter, parameters) pairs.
fn chain<'a>(
    objs: &'a BTreeMap<u32, Slot>,
    d: &'a Dict,
) -> Vec<(Filter, Option<&'a Dict>, &'a [u8])> {
    let names: Vec<&[u8]> = match d.get(b"Filter").map(|f| resolve_in(objs, f)) {
        Some(Obj::Name(n)) => alloc::vec![n.as_slice()],
        Some(Obj::Array(a)) => a
            .iter()
            .filter_map(|x| resolve_in(objs, x).as_name())
            .collect(),
        _ => Vec::new(),
    };
    let parms: Vec<Option<&Dict>> = match d.get(b"DecodeParms").map(|p| resolve_in(objs, p)) {
        Some(Obj::Dict(p)) => alloc::vec![Some(p)],
        Some(Obj::Array(a)) => a
            .iter()
            .map(|x| match resolve_in(objs, x) {
                Obj::Dict(p) => Some(p),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    names
        .into_iter()
        .enumerate()
        .map(|(i, n)| (Filter::from_name(n), parms.get(i).copied().flatten(), n))
        .collect()
}

/// Decodes through the chain until an image codec; damaged data gives what
/// decoded before the damage.
fn decode_with(objs: &BTreeMap<u32, Slot>, d: &Dict, raw: &[u8], max: usize) -> R<Vec<u8>> {
    let mut data: Option<Vec<u8>> = None;
    for (f, p, _) in chain(objs, d) {
        match f {
            Filter::Image => break,
            Filter::Crypt => continue,
            Filter::Unknown => return Err(Error::Unsupported("unknown stream filter")),
            _ => {}
        }
        let input: &[u8] = data.as_deref().unwrap_or(raw);
        let (out, err) = filters::apply(f, p, input, max);
        if err == Some(FilterError::TooLarge) {
            return Err(Error::TooLarge("decoded stream"));
        }
        data = Some(out);
    }
    Ok(data.unwrap_or_else(|| raw.to_vec()))
}

fn walk_pages(objs: &BTreeMap<u32, Slot>, root: u32) -> R<(Vec<Page>, BTreeSet<u32>)> {
    let mut pages = Vec::new();
    let mut tree = BTreeSet::new();
    let mut stack: Vec<(u32, Dict)> = alloc::vec![(root, Dict::new())];
    while let Some((n, inh)) = stack.pop() {
        if !tree.insert(n) {
            continue;
        }
        let Some(d) = objs.get(&n).and_then(|s| s.obj.as_dict()) else {
            tree.remove(&n);
            continue;
        };
        let kids = d.get(b"Kids").map(|k| resolve_in(objs, k));
        let is_page = d.get(b"Type").is_some_and(|t| t.is_name(b"Page"));
        match kids {
            Some(Obj::Array(k)) if !is_page => {
                let mut inh2 = inh.clone();
                for key in INHERITED {
                    if let Some(v) = d.get(key) {
                        inh2.insert(key, v.clone());
                    }
                }
                for kid in k.iter().rev() {
                    if let Obj::Ref(m, _) = kid {
                        stack.push((*m, inh2.clone()));
                    }
                }
                if stack.len() > MAX_PAGES {
                    return Err(Error::TooLarge("page tree"));
                }
            }
            _ => {
                if d.get(b"Type").is_some_and(|t| t.is_name(b"Pages")) {
                    continue; // an empty /Pages node
                }
                let inherited: Dict = inh
                    .iter()
                    .filter(|(k, _)| !d.contains_key(k))
                    .map(|(k, v)| (k.to_vec(), v.clone()))
                    .collect();
                pages.push(Page { num: n, inherited });
                if pages.len() > MAX_PAGES {
                    return Err(Error::TooLarge("page count"));
                }
            }
        }
    }
    Ok((pages, tree))
}

impl Doc {
    /// Reads a PDF. An encrypted file is refused with [`Error::Encrypted`];
    /// a file whose cross-reference data is missing or wrong is read by
    /// scanning for objects ([`Doc::recovered`]).
    pub fn open(bytes: &[u8]) -> R<Doc> {
        open_inner(bytes, Mode::Plain)
    }

    /// Reads a PDF, decrypting an encrypted one with `decrypt`, which is
    /// called with each indirect object's number and generation for its
    /// strings and its stream data. Not called for cross-reference streams,
    /// the `/Encrypt` dictionary, metadata streams when `/EncryptMetadata`
    /// is false, streams whose first filter is the Identity `/Crypt` filter,
    /// or objects inside object streams (the object stream itself is
    /// decrypted). A file that is not encrypted opens as with [`Doc::open`].
    pub fn open_with(bytes: &[u8], decrypt: Hook) -> R<Doc> {
        open_inner(bytes, Mode::Hook(decrypt))
    }

    /// Number of pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether the cross-reference data was missing or wrong and the file
    /// was read by scanning for objects.
    pub fn recovered(&self) -> bool {
        self.recovered
    }

    /// The header version, or the catalog's `/Version` when newer, such as `1.7`.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The `/Encrypt` dictionary and `/ID` of a file opened with
    /// [`Doc::open_with`] (`None` when it was not encrypted).
    pub fn encrypt_dict(&self) -> Option<&EncryptDict> {
        self.encrypt.as_ref()
    }

    /// The trailer dictionary (`/Root`, `/Info`, `/ID`, ...).
    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }

    /// The catalog's object number.
    pub fn catalog(&self) -> u32 {
        self.catalog
    }

    /// Object `num` as read (`None` when the file has no such object).
    pub fn get(&self, num: u32) -> Option<&Obj> {
        self.objs.get(&num).map(|s| &s.obj)
    }

    /// Object numbers in use, ascending.
    pub fn object_numbers(&self) -> impl Iterator<Item = u32> + '_ {
        self.objs.keys().copied()
    }

    pub(crate) fn res<'a>(&'a self, o: &'a Obj) -> &'a Obj {
        resolve_in(&self.objs, o)
    }

    /// Follows references until a direct object (a missing object, or a
    /// chain longer than 32, gives `Null`).
    pub fn resolve(&self, o: &Obj) -> Obj {
        self.res(o).clone()
    }

    /// The object number and generation of page `i` (0-based).
    /// Panics if `i >= page_count()`.
    pub fn page_ref(&self, i: usize) -> (u32, u16) {
        let n = self.pages[i].num;
        (n, self.objs.get(&n).map_or(0, |s| s.generation))
    }

    pub(crate) fn page_entry(&self, i: usize, k: &[u8]) -> Option<&Obj> {
        let p = &self.pages[i];
        self.objs
            .get(&p.num)
            .and_then(|s| s.obj.as_dict())
            .and_then(|d| d.get(k))
            .or_else(|| p.inherited.get(k))
            .map(|v| self.res(v))
    }

    /// Page `i`'s dictionary with the inherited `/Resources`, `/MediaBox`,
    /// `/CropBox` and `/Rotate` filled in from its ancestors (values as in the
    /// file, references unresolved). Panics if `i >= page_count()`.
    pub fn page_dict(&self, i: usize) -> Dict {
        let p = &self.pages[i];
        let mut d = self
            .objs
            .get(&p.num)
            .and_then(|s| s.obj.as_dict())
            .cloned()
            .unwrap_or_default();
        for (k, v) in p.inherited.iter() {
            if !d.contains_key(k) {
                d.insert(k, v.clone());
            }
        }
        d
    }

    fn rect(&self, o: Option<&Obj>) -> Option<[f64; 4]> {
        let a = o?.as_array()?;
        if a.len() != 4 {
            return None;
        }
        let mut v = [0.0; 4];
        for (k, x) in a.iter().enumerate() {
            v[k] = self.res(x).as_f64()?;
        }
        Some([
            v[0].min(v[2]),
            v[1].min(v[3]),
            v[0].max(v[2]),
            v[1].max(v[3]),
        ])
    }

    /// Size and turn of page `i` (0-based). Panics if `i >= page_count()`.
    pub fn page_info(&self, i: usize) -> PageInfo {
        let media_box = self
            .rect(self.page_entry(i, b"MediaBox"))
            .unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let crop_box = self
            .rect(self.page_entry(i, b"CropBox"))
            .unwrap_or(media_box);
        PageInfo {
            media_box,
            crop_box,
            rotate: self.page_rotate(i),
        }
    }

    pub(crate) fn page_rotate(&self, i: usize) -> u16 {
        match self.page_entry(i, b"Rotate").and_then(Obj::as_int) {
            Some(r) if r % 90 == 0 => r.rem_euclid(360) as u16,
            _ => 0,
        }
    }

    /// Page `i`'s content: its `/Contents` stream decoded, or the streams of
    /// a `/Contents` array decoded and joined with a line feed where one does
    /// not end with one (as pypdf joins them). Panics if `i >= page_count()`.
    pub fn page_contents(&self, i: usize) -> R<Vec<u8>> {
        let Some(c) = self
            .objs
            .get(&self.pages[i].num)
            .and_then(|s| s.obj.as_dict())
            .and_then(|d| d.get(b"Contents"))
        else {
            return Ok(Vec::new());
        };
        let refs: Vec<u32> = match c {
            Obj::Ref(n, _) => match self.objs.get(n).map(|s| &s.obj) {
                Some(Obj::Array(a)) => a.iter().filter_map(|x| x.as_ref().map(|r| r.0)).collect(),
                _ => alloc::vec![*n],
            },
            Obj::Array(a) => a.iter().filter_map(|x| x.as_ref().map(|r| r.0)).collect(),
            _ => Vec::new(),
        };
        if refs.len() == 1 {
            return self.stream_decoded(refs[0]);
        }
        let mut out = Vec::new();
        for n in refs {
            if !matches!(self.get(n), Some(Obj::Stream(_))) {
                continue;
            }
            out.extend_from_slice(&self.stream_decoded(n)?);
            if out.last() != Some(&b'\n') {
                out.push(b'\n');
            }
            if out.len() > MAX_DECODED {
                return Err(Error::TooLarge("page content"));
            }
        }
        Ok(out)
    }

    /// Stream `num`'s data as stored, filters not undone (decrypted when the
    /// file was opened with [`Doc::open_with`]). `None` when `num` is not a stream.
    pub fn stream_raw(&self, num: u32) -> Option<&[u8]> {
        let s = self.objs.get(&num)?;
        s.data.as_ref()?;
        Some(slot_data(&self.src, s))
    }

    /// Stream `num`'s data with its filters undone: FlateDecode and
    /// LZWDecode (with PNG and TIFF predictors), ASCIIHexDecode,
    /// ASCII85Decode, RunLengthDecode, in a chain. Image codecs (DCT, JPX,
    /// JBIG2, CCITT) stay encoded: the chain stops before the first one, so
    /// a JPEG comes back as the JPEG file. Damaged data gives what decoded
    /// before the damage, as pypdf does; an unknown filter is
    /// [`Error::Unsupported`]; more than [`MAX_DECODED`] bytes is
    /// [`Error::TooLarge`].
    pub fn stream_decoded(&self, num: u32) -> R<Vec<u8>> {
        let s = self.objs.get(&num).ok_or(Error::Usage("no such object"))?;
        let Obj::Stream(d) = &s.obj else {
            return Err(Error::Usage("not a stream"));
        };
        decode_with(&self.objs, d, slot_data(&self.src, s), MAX_DECODED)
    }

    /// The filter names of stream `num`, in order (empty when not a stream).
    pub fn stream_filters(&self, num: u32) -> Vec<Vec<u8>> {
        match self.get(num) {
            Some(Obj::Stream(d)) => chain(&self.objs, d)
                .into_iter()
                .map(|(_, _, n)| n.to_vec())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Named destinations: catalog `/Dests` and the `/Names /Dests` tree.
    pub(crate) fn named_dests(&self) -> BTreeMap<Vec<u8>, Obj> {
        let mut m = BTreeMap::new();
        let Some(cat) = self.get(self.catalog).and_then(Obj::as_dict) else {
            return m;
        };
        if let Some(Obj::Dict(d)) = cat.get(b"Dests").map(|x| self.res(x)) {
            for (k, v) in d.iter() {
                m.insert(k.to_vec(), self.res(v).clone());
            }
        }
        let tree = cat
            .get(b"Names")
            .map(|x| self.res(x))
            .and_then(Obj::as_dict)
            .and_then(|n| n.get(b"Dests"))
            .map(|x| self.res(x));
        let mut stack: Vec<(&Obj, usize)> = tree.into_iter().map(|t| (t, 0)).collect();
        let mut steps = 0;
        while let Some((node, depth)) = stack.pop() {
            steps += 1;
            if depth > 32 || steps > 100_000 {
                break;
            }
            let Some(d) = node.as_dict() else { continue };
            if let Some(Obj::Array(a)) = d.get(b"Names").map(|x| self.res(x)) {
                for pair in a.chunks(2) {
                    if let [k, v] = pair {
                        if let Some(k) = self.res(k).as_str() {
                            m.entry(k.to_vec()).or_insert_with(|| self.res(v).clone());
                        }
                    }
                }
            }
            if let Some(Obj::Array(a)) = d.get(b"Kids").map(|x| self.res(x)) {
                for k in a.iter().rev() {
                    stack.push((self.res(k), depth + 1));
                }
            }
        }
        m
    }
}
