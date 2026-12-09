//! Stand-in for the `pdfpages` engine (R5-02), written to its API contract so
//! the app could be built before that crate merged:
//!
//! ```text
//! Doc::open(bytes) -> Result<Doc, Error>     doc.page_count()     doc.page_info(i)
//! assemble(docs, &[(doc_index, page_index, rotate)]) -> Result<Vec<u8>, Error>
//! ```
//!
//! When `crates/pdfpages` lands, this module goes and `lib.rs` imports the
//! same names from there. Until then it is a small but honest PDF reader and
//! writer working at the object level, never drawing anything:
//!
//! - reads classic cross-reference tables, cross-reference streams (PDF 1.5,
//!   Flate with PNG predictors), object streams, hybrid files (`/XRefStm`),
//!   incremental updates (the `/Prev` chain, newest entry wins);
//! - when the table is missing or points at the wrong bytes, scans the file
//!   for `N G obj` and `trailer` and says so ([`Doc::recovered`]);
//! - walks the page tree with inherited `/Resources /MediaBox /CropBox
//!   /Rotate`, guarding against cycles;
//! - refuses encrypted files ([`Error::Encrypted`]);
//! - writes a new file with only the objects the chosen pages reach,
//!   renumbered, with a classic table. Annotations and links stay (a link to a
//!   page that is not kept becomes inert); document-level parts (outlines,
//!   named destinations, the form dictionary, structure tree) are dropped.
//!
//! Stream data is copied with its filters untouched; only cross-reference and
//! object streams are inflated (with `zipkit`'s inflate).
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

/// A PDF object.
#[derive(Clone, Debug, PartialEq)]
pub enum Obj {
    /// `null`
    Null,
    /// `true` / `false`
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A real number.
    Real(f64),
    /// A string (literal or hex), as bytes.
    Str(Vec<u8>),
    /// A name, without the slash, `#xx` decoded.
    Name(Vec<u8>),
    /// An array.
    Array(Vec<Obj>),
    /// A dictionary (keys in file order).
    Dict(Dict),
    /// A stream: its dictionary and its raw (still encoded) data.
    Stream(Dict, Vec<u8>),
    /// An indirect reference.
    Ref(u32, u16),
}

/// Dictionary entries in file order.
pub type Dict = Vec<(Vec<u8>, Obj)>;

fn dget<'a>(d: &'a Dict, k: &[u8]) -> Option<&'a Obj> {
    d.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v)
}
fn dset(d: &mut Dict, k: &[u8], v: Obj) {
    d.retain(|(x, _)| x != k);
    d.push((k.to_vec(), v));
}

impl Obj {
    fn as_int(&self) -> Option<i64> {
        match *self {
            Obj::Int(i) => Some(i),
            Obj::Real(r) if r.is_finite() && r.fract() == 0.0 && r.abs() < 9e15 => Some(r as i64),
            _ => None,
        }
    }
    fn as_num(&self) -> Option<f64> {
        match *self {
            Obj::Int(i) => Some(i as f64),
            Obj::Real(r) if r.is_finite() => Some(r),
            _ => None,
        }
    }
    fn dict(&self) -> Option<&Dict> {
        match self {
            Obj::Dict(d) | Obj::Stream(d, _) => Some(d),
            _ => None,
        }
    }
    fn is_name(&self, n: &[u8]) -> bool {
        matches!(self, Obj::Name(x) if x == n)
    }
}

/// Why a file could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// No `%PDF-` header near the start: not a PDF at all.
    NotPdf,
    /// The file is encrypted (has an `/Encrypt` dictionary); it must be
    /// opened with its password and saved without one first.
    Encrypted,
    /// A PDF whose pages could not be found even by scanning (the text says what failed).
    Damaged(&'static str),
    /// Over a size limit (object count, inflated stream size, nesting).
    TooLarge(&'static str),
    /// The call was used wrongly (a page index out of range, a rotation not a multiple of 90).
    Usage(&'static str),
}

impl Error {
    /// A stable short id for programs (`not-pdf`, `encrypted`, `damaged`, `too-large`, `usage`).
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotPdf => "not-pdf",
            Error::Encrypted => "encrypted",
            Error::Damaged(_) => "damaged",
            Error::TooLarge(_) => "too-large",
            Error::Usage(_) => "usage",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotPdf => f.write_str("not a PDF file (no %PDF- header)"),
            Error::Encrypted => f.write_str(
                "the PDF is encrypted; open it with its password and save a copy without one",
            ),
            Error::Damaged(w) => write!(f, "damaged PDF: {w}"),
            Error::TooLarge(w) => write!(f, "over a size limit: {w}"),
            Error::Usage(w) => write!(f, "{w}"),
        }
    }
}

impl std::error::Error for Error {}

type R<T> = Result<T, Error>;

/// Limits that keep hostile files from using unbounded memory or time.
const MAX_DEPTH: usize = 64;
const MAX_INFLATE: usize = 64 << 20;
const MAX_OBJECTS: usize = 4_000_000;
const MAX_PAGES: usize = 200_000;

// ------------------------------------------------------------------ lexer

fn is_ws(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}
fn is_regular(c: u8) -> bool {
    !is_ws(c) && !is_delim(c)
}

struct Lex<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Lex<'a> {
    fn new(b: &'a [u8], p: usize) -> Self {
        Lex { b, p }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.p).copied()
    }
    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if is_ws(c) {
                self.p += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.p += 1;
                }
            } else {
                break;
            }
        }
    }
    /// The regular-character run at the cursor (a keyword or number), not consumed.
    fn word(&self) -> &'a [u8] {
        let s = self.p.min(self.b.len());
        let mut e = s;
        while e < self.b.len() && is_regular(self.b[e]) {
            e += 1;
        }
        &self.b[s..e]
    }
    fn keyword(&mut self, kw: &[u8]) -> bool {
        self.skip_ws();
        if self.word() == kw {
            self.p += kw.len();
            true
        } else {
            false
        }
    }
    /// An unsigned integer token, or nothing (cursor unchanged).
    fn uint(&mut self) -> Option<u64> {
        self.skip_ws();
        let w = self.word();
        if w.is_empty() || w.len() > 18 || !w.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.p += w.len();
        Some(w.iter().fold(0u64, |a, &d| a * 10 + (d - b'0') as u64))
    }

    fn object(&mut self, depth: usize) -> R<Obj> {
        if depth > MAX_DEPTH {
            return Err(Error::TooLarge("objects nested too deeply"));
        }
        self.skip_ws();
        let Some(c) = self.peek() else {
            return Err(Error::Damaged("file ends inside an object"));
        };
        match c {
            b'/' => {
                self.p += 1;
                Ok(Obj::Name(self.name()))
            }
            b'(' => {
                self.p += 1;
                Ok(Obj::Str(self.literal()))
            }
            b'<' if self.b.get(self.p + 1) == Some(&b'<') => {
                self.p += 2;
                let mut d = Dict::new();
                loop {
                    self.skip_ws();
                    match self.peek() {
                        None => return Err(Error::Damaged("dictionary not closed")),
                        Some(b'>') => {
                            self.p += 1;
                            if self.peek() == Some(b'>') {
                                self.p += 1;
                            }
                            break;
                        }
                        Some(b'/') => {
                            self.p += 1;
                            let k = self.name();
                            self.skip_ws();
                            if self.peek() == Some(b'>') {
                                d.push((k, Obj::Null));
                                continue;
                            }
                            let v = self.object(depth + 1)?;
                            d.push((k, v));
                        }
                        Some(_) => {
                            // not a key: skip one token or object (tolerance)
                            let before = self.p;
                            if self.object(depth + 1).is_err() || self.p == before {
                                return Err(Error::Damaged("bad dictionary key"));
                            }
                        }
                    }
                }
                Ok(Obj::Dict(d))
            }
            b'<' => {
                self.p += 1;
                Ok(Obj::Str(self.hex()))
            }
            b'[' => {
                self.p += 1;
                let mut a = Vec::new();
                loop {
                    self.skip_ws();
                    match self.peek() {
                        None => return Err(Error::Damaged("array not closed")),
                        Some(b']') => {
                            self.p += 1;
                            break;
                        }
                        Some(_) => a.push(self.object(depth + 1)?),
                    }
                }
                Ok(Obj::Array(a))
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    // a stray delimiter: ')' '>' ']' '{' '}'
                    self.p += 1;
                    return Err(Error::Damaged("unexpected delimiter"));
                }
                match w {
                    b"true" => {
                        self.p += 4;
                        Ok(Obj::Bool(true))
                    }
                    b"false" => {
                        self.p += 5;
                        Ok(Obj::Bool(false))
                    }
                    b"null" => {
                        self.p += 4;
                        Ok(Obj::Null)
                    }
                    _ => {
                        let n = number(w).ok_or(Error::Damaged("unknown keyword in an object"))?;
                        self.p += w.len();
                        // `n g R`?
                        if let Obj::Int(num) = n {
                            if (0..=i64::from(u32::MAX)).contains(&num) {
                                let save = self.p;
                                if let Some(g) = self.uint() {
                                    self.skip_ws();
                                    if self.word() == b"R" && g <= 65535 {
                                        self.p += 1;
                                        return Ok(Obj::Ref(num as u32, g as u16));
                                    }
                                }
                                self.p = save;
                            }
                        }
                        Ok(n)
                    }
                }
            }
        }
    }

    fn name(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            if !is_regular(c) {
                break;
            }
            self.p += 1;
            if c == b'#' {
                let h = |x: Option<&u8>| x.and_then(|c| (*c as char).to_digit(16));
                if let (Some(a), Some(b)) = (h(self.b.get(self.p)), h(self.b.get(self.p + 1))) {
                    out.push((a * 16 + b) as u8);
                    self.p += 2;
                    continue;
                }
            }
            out.push(c);
        }
        out
    }

    fn literal(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut nest = 1usize;
        while let Some(c) = self.peek() {
            self.p += 1;
            match c {
                b'(' => {
                    nest += 1;
                    out.push(c);
                }
                b')' => {
                    nest -= 1;
                    if nest == 0 {
                        return out;
                    }
                    out.push(c);
                }
                b'\r' => {
                    if self.peek() == Some(b'\n') {
                        self.p += 1;
                    }
                    out.push(b'\n');
                }
                b'\\' => {
                    let Some(e) = self.peek() else { break };
                    self.p += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.p += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.p += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut hi: Option<u8> = None;
        while let Some(c) = self.peek() {
            self.p += 1;
            if c == b'>' {
                break;
            }
            if let Some(v) = (c as char).to_digit(16) {
                match hi.take() {
                    Some(h) => out.push(h * 16 + v as u8),
                    None => hi = Some(v as u8),
                }
            }
        }
        if let Some(h) = hi {
            out.push(h * 16);
        }
        out
    }
}

fn number(w: &[u8]) -> Option<Obj> {
    let s = std::str::from_utf8(w).ok()?;
    let body = s.trim_start_matches(['+', '-']);
    if body.is_empty()
        || s.len() - body.len() > 1
        || !body.bytes().all(|c| c.is_ascii_digit() || c == b'.')
    {
        return None;
    }
    if !body.contains('.') {
        if let Ok(i) = s.parse::<i64>() {
            return Some(Obj::Int(i));
        }
    }
    if body.bytes().filter(|&c| c == b'.').count() > 1 || body == "." {
        return Some(Obj::Real(0.0));
    }
    let t = if body.starts_with('.') {
        format!("{}0{}", &s[..s.len() - body.len()], body)
    } else {
        s.to_string()
    };
    let t = t.strip_suffix('.').unwrap_or(&t);
    t.parse::<f64>().ok().map(Obj::Real)
}

// ------------------------------------------------------------------ streams

/// Inflate a zlib (or, failing that, raw DEFLATE) stream. Data before a
/// corruption is kept, as PDF readers do.
fn inflate(data: &[u8], limit: usize) -> R<Vec<u8>> {
    let zlib = data.len() >= 2
        && data[0] & 0x0f == 8
        && (u16::from(data[0]) << 8 | u16::from(data[1])) % 31 == 0
        && data[1] & 0x20 == 0;
    let body = if zlib { &data[2..] } else { data };
    let mut out = Vec::new();
    match zipkit::inflate::inflate_into(body, &mut out, limit) {
        Ok(_) => Ok(out),
        Err(zipkit::inflate::InflateError::TooLarge) => Err(Error::TooLarge(
            "a compressed stream inflates past the limit",
        )),
        Err(_) if !out.is_empty() => Ok(out),
        Err(_) => Err(Error::Damaged(
            "a compressed cross-reference or object stream does not inflate",
        )),
    }
}

fn unpredict(data: Vec<u8>, parms: Option<&Dict>) -> R<Vec<u8>> {
    let Some(p) = parms else { return Ok(data) };
    let int = |k: &[u8], d: i64| dget(p, k).and_then(Obj::as_int).unwrap_or(d);
    let pred = int(b"Predictor", 1);
    if pred < 10 {
        return if pred == 1 {
            Ok(data)
        } else {
            Err(Error::Damaged("unsupported stream predictor"))
        };
    }
    let colors = int(b"Colors", 1).clamp(1, 32) as usize;
    let bpc = int(b"BitsPerComponent", 8).clamp(1, 16) as usize;
    let cols = int(b"Columns", 1).clamp(1, 1 << 20) as usize;
    let bpp = (colors * bpc).div_ceil(8).max(1);
    let row = (colors * bpc * cols).div_ceil(8);
    let mut out = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row];
    for chunk in data.chunks(row + 1) {
        if chunk.len() < 2 {
            break;
        }
        let f = chunk[0];
        let mut cur: Vec<u8> = chunk[1..].to_vec();
        cur.resize(row, 0);
        for i in 0..row {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            let add = match f {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((a as u16 + b as u16) / 2) as u8,
                4 => {
                    let p = a as i16 + b as i16 - c as i16;
                    let (pa, pb, pc) = (
                        (p - a as i16).abs(),
                        (p - b as i16).abs(),
                        (p - c as i16).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return Err(Error::Damaged("bad PNG predictor row")),
            };
            cur[i] = cur[i].wrapping_add(add);
        }
        out.extend_from_slice(&cur);
        prev = cur;
    }
    Ok(out)
}

/// Decode a cross-reference or object stream (Flate and predictors only).
fn decode(d: &Dict, data: &[u8]) -> R<Vec<u8>> {
    let filters: Vec<&Obj> = match dget(d, b"Filter") {
        None | Some(Obj::Null) => vec![],
        Some(Obj::Array(a)) => a.iter().collect(),
        Some(f) => vec![f],
    };
    let parms: Vec<Option<&Dict>> = match dget(d, b"DecodeParms") {
        Some(Obj::Array(a)) => a.iter().map(|x| x.dict()).collect(),
        Some(x) => vec![x.dict()],
        None => vec![],
    };
    let mut cur = data.to_vec();
    for (i, f) in filters.iter().enumerate() {
        if f.is_name(b"FlateDecode") || f.is_name(b"Fl") {
            cur = inflate(&cur, MAX_INFLATE)?;
            cur = unpredict(cur, parms.get(i).copied().flatten())?;
        } else {
            return Err(Error::Damaged(
                "cross-reference or object stream uses a filter other than Flate",
            ));
        }
    }
    Ok(cur)
}

// ------------------------------------------------------------------ cross-reference

#[derive(Clone, Copy, Debug, PartialEq)]
enum Loc {
    Free,
    At(usize),
    InStream(u32, u32),
}

fn find_last(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len())
        .rev()
        .find(|&i| &hay[i..i + needle.len()] == needle)
}

/// Parse `N G obj <object> [stream ... endstream]` at `at`. `len_of` resolves
/// an indirect `/Length`.
fn parse_indirect(b: &[u8], at: usize, len_of: &dyn Fn(u32) -> Option<i64>) -> R<(u32, u16, Obj)> {
    let mut lx = Lex::new(b, at);
    let num = lx.uint().ok_or(Error::Damaged("no object number"))?;
    let generation = lx.uint().ok_or(Error::Damaged("no generation number"))?;
    if !lx.keyword(b"obj") || num > u32::MAX as u64 || generation > 65535 {
        return Err(Error::Damaged("no obj keyword"));
    }
    let o = lx.object(0)?;
    let Obj::Dict(d) = o else {
        return Ok((num as u32, generation as u16, o));
    };
    if !lx.keyword(b"stream") {
        return Ok((num as u32, generation as u16, Obj::Dict(d)));
    }
    // the stream keyword ends with CRLF or LF (CR alone and spaces tolerated)
    while lx.peek() == Some(b' ') {
        lx.p += 1;
    }
    if lx.peek() == Some(b'\r') {
        lx.p += 1;
    }
    if lx.peek() == Some(b'\n') {
        lx.p += 1;
    }
    let start = lx.p.min(b.len());
    let declared = match dget(&d, b"Length") {
        Some(Obj::Ref(n, _)) => len_of(*n),
        Some(x) => x.as_int(),
        None => None,
    };
    let ends_ok = |end: usize| -> bool {
        let mut l = Lex::new(b, end);
        l.skip_ws();
        l.word() == b"endstream"
    };
    let end = match declared {
        Some(n)
            if n >= 0
                && start
                    .checked_add(n as usize)
                    .is_some_and(|e| e <= b.len() && ends_ok(e)) =>
        {
            start + n as usize
        }
        _ => {
            // search for endstream and drop the end-of-line before it
            let rel = b[start..]
                .windows(9)
                .position(|w| w == b"endstream")
                .ok_or(Error::Damaged("stream without endstream"))?;
            let mut e = start + rel;
            if e > start && b[e - 1] == b'\n' {
                e -= 1;
            }
            if e > start && b[e - 1] == b'\r' {
                e -= 1;
            }
            e
        }
    };
    Ok((
        num as u32,
        generation as u16,
        Obj::Stream(d, b[start..end].to_vec()),
    ))
}

struct Xref {
    map: BTreeMap<u32, (Loc, u16)>,
    trailer: Dict,
}

impl Xref {
    fn add(&mut self, num: u32, loc: Loc, generation: u16) {
        if self.map.len() < MAX_OBJECTS {
            self.map.entry(num).or_insert((loc, generation));
        }
    }
    fn merge_trailer(&mut self, t: &Dict) {
        for (k, v) in t {
            if dget(&self.trailer, k).is_none() {
                self.trailer.push((k.clone(), v.clone()));
            }
        }
    }
}

fn read_xref_chain(b: &[u8], start: usize) -> R<Xref> {
    let mut x = Xref {
        map: BTreeMap::new(),
        trailer: Dict::new(),
    };
    let mut seen = HashSet::new();
    let mut next = Some(start);
    while let Some(at) = next.take() {
        if !seen.insert(at) || at >= b.len() {
            if x.trailer.is_empty() {
                return Err(Error::Damaged("startxref points outside the file"));
            }
            break;
        }
        let mut lx = Lex::new(b, at);
        let trailer = if lx.keyword(b"xref") {
            classic_section(b, &mut lx, &mut x)?
        } else {
            xref_stream(b, at, &mut x)?
        };
        x.merge_trailer(&trailer);
        next = dget(&trailer, b"Prev")
            .and_then(Obj::as_int)
            .filter(|&p| p >= 0)
            .map(|p| p as usize);
    }
    Ok(x)
}

fn classic_section(b: &[u8], lx: &mut Lex<'_>, x: &mut Xref) -> R<Dict> {
    let mut entries = Vec::new();
    loop {
        lx.skip_ws();
        if lx.keyword(b"trailer") {
            break;
        }
        let first = lx.uint().ok_or(Error::Damaged("bad xref subsection"))?;
        let count = lx.uint().ok_or(Error::Damaged("bad xref subsection"))?;
        for i in 0..count {
            let off = lx.uint().ok_or(Error::Damaged("bad xref entry"))?;
            let generation = lx.uint().ok_or(Error::Damaged("bad xref entry"))?;
            lx.skip_ws();
            let kind = lx.peek();
            lx.p += 1;
            let num = first
                .checked_add(i)
                .filter(|&n| n <= u32::MAX as u64)
                .ok_or(Error::Damaged("xref number too big"))?;
            let loc = match kind {
                Some(b'n') => Loc::At(off as usize),
                Some(b'f') => Loc::Free,
                _ => return Err(Error::Damaged("bad xref entry type")),
            };
            if entries.len() >= MAX_OBJECTS {
                return Err(Error::TooLarge("too many objects"));
            }
            entries.push((num as u32, loc, generation.min(65535) as u16));
        }
    }
    let t = match lx.object(0)? {
        Obj::Dict(d) => d,
        _ => return Err(Error::Damaged("trailer is not a dictionary")),
    };
    // a hybrid file: the stream's entries come before the table's
    if let Some(s) = dget(&t, b"XRefStm").and_then(Obj::as_int) {
        if s >= 0 {
            let _ = xref_stream(b, s as usize, x);
        }
    }
    for (n, l, g) in entries {
        // object 0 and free entries never shadow an older in-use entry with a location
        if n == 0 {
            continue;
        }
        x.add(n, l, g);
    }
    Ok(t)
}

fn xref_stream(b: &[u8], at: usize, x: &mut Xref) -> R<Dict> {
    let (_, _, o) = parse_indirect(b, at, &|_| None)?;
    let Obj::Stream(d, raw) = o else {
        return Err(Error::Damaged(
            "startxref does not point at a table or stream",
        ));
    };
    if !dget(&d, b"Type").is_some_and(|t| t.is_name(b"XRef")) {
        return Err(Error::Damaged(
            "startxref points at a stream that is not a cross-reference stream",
        ));
    }
    let data = decode(&d, &raw)?;
    let w: Vec<usize> = match dget(&d, b"W") {
        Some(Obj::Array(a)) if a.len() == 3 => a
            .iter()
            .map(|v| v.as_int().unwrap_or(-1))
            .map(|v| if (0..=8).contains(&v) { v as usize } else { 99 })
            .collect(),
        _ => return Err(Error::Damaged("cross-reference stream without /W")),
    };
    if w.iter().any(|&v| v > 8) || w.iter().sum::<usize>() == 0 {
        return Err(Error::Damaged("bad /W in a cross-reference stream"));
    }
    let size = dget(&d, b"Size").and_then(Obj::as_int).unwrap_or(0).max(0);
    let index: Vec<i64> = match dget(&d, b"Index") {
        Some(Obj::Array(a)) => a.iter().filter_map(Obj::as_int).collect(),
        _ => vec![0, size],
    };
    let rec = w[0] + w[1] + w[2];
    let field = |s: &[u8]| s.iter().fold(0u64, |a, &c| (a << 8) | c as u64);
    let mut pos = 0usize;
    for pair in index.chunks(2) {
        let (first, count) = (pair[0], *pair.get(1).unwrap_or(&0));
        if first < 0 || count < 0 {
            return Err(Error::Damaged("bad /Index in a cross-reference stream"));
        }
        for i in 0..count as u64 {
            let Some(r) = data.get(pos..pos + rec) else {
                return Ok(d);
            };
            pos += rec;
            let t = if w[0] == 0 { 1 } else { field(&r[..w[0]]) };
            let f2 = field(&r[w[0]..w[0] + w[1]]);
            let f3 = field(&r[w[0] + w[1]..]);
            let num = first as u64 + i;
            if num == 0 || num > u32::MAX as u64 {
                continue;
            }
            match t {
                0 => x.add(num as u32, Loc::Free, 0),
                1 => x.add(num as u32, Loc::At(f2 as usize), f3.min(65535) as u16),
                2 if f2 <= u32::MAX as u64 && f3 <= u32::MAX as u64 => {
                    x.add(num as u32, Loc::InStream(f2 as u32, f3 as u32), 0)
                }
                _ => {}
            }
        }
    }
    Ok(d)
}

/// Every `N G obj` in the file (the last definition wins) and every trailer dictionary.
fn scan(b: &[u8]) -> (BTreeMap<u32, (usize, u16)>, Vec<Dict>) {
    let mut objs = BTreeMap::new();
    let mut trailers = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if &b[i..i + 3] == b"obj"
            && b.get(i + 3).is_none_or(|&c| !is_regular(c))
            && i > 0
            && is_ws(b[i - 1])
        {
            // walk back: ws, generation digits, ws, num digits
            let mut j = i;
            while j > 0 && is_ws(b[j - 1]) {
                j -= 1;
            }
            let ge = j;
            while j > 0 && b[j - 1].is_ascii_digit() {
                j -= 1;
            }
            let gs = j;
            while j > 0 && is_ws(b[j - 1]) {
                j -= 1;
            }
            let ne = j;
            while j > 0 && b[j - 1].is_ascii_digit() {
                j -= 1;
            }
            let ns = j;
            let starts_clean = ns == 0 || !is_regular(b[ns - 1]);
            if gs < ge && ns < ne && ne < gs && starts_clean && ne - ns <= 10 && ge - gs <= 5 {
                let num: u64 = std::str::from_utf8(&b[ns..ne])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(u64::MAX);
                let generation: u64 = std::str::from_utf8(&b[gs..ge])
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(u64::MAX);
                if num <= u32::MAX as u64 && generation <= 65535 && objs.len() < MAX_OBJECTS {
                    objs.insert(num as u32, (ns, generation as u16));
                }
            }
            i += 3;
            continue;
        }
        if b[i] == b't' && b[i..].starts_with(b"trailer") {
            let mut lx = Lex::new(b, i + 7);
            if let Ok(Obj::Dict(d)) = lx.object(0) {
                trailers.push(d);
            }
            i += 7;
            continue;
        }
        i += 1;
    }
    (objs, trailers)
}

// ------------------------------------------------------------------ document

/// Size and turn of one page, as a viewer shows it before drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageInfo {
    /// `/MediaBox` (inherited if need be), `[x0 y0 x1 y1]` with x0 <= x1, y0 <= y1.
    pub media_box: [f64; 4],
    /// `/CropBox`, or the media box when there is none.
    pub crop_box: [f64; 4],
    /// `/Rotate` normalised to 0, 90, 180 or 270 (clockwise).
    pub rotate: u16,
}

#[derive(Clone, Debug)]
struct Page {
    num: u32,
    /// Inheritable entries the leaf lacks, taken from its ancestors.
    inherited: Dict,
}

/// An opened PDF.
#[derive(Clone, Debug)]
pub struct Doc {
    objs: HashMap<u32, Obj>,
    pages: Vec<Page>,
    tree: HashSet<u32>,
    page_set: HashSet<u32>,
    catalog: Option<u32>,
    version: String,
    recovered: bool,
}

const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

impl Doc {
    /// Read a PDF. Encrypted files are refused; files whose cross-reference
    /// data is missing or wrong are read by scanning ([`Doc::recovered`]).
    pub fn open(b: &[u8]) -> R<Doc> {
        let head = b.len().min(1024);
        let base = b[..head]
            .windows(5)
            .position(|w| w == b"%PDF-")
            .ok_or(Error::NotPdf)?;
        let version = {
            let v: Vec<u8> = b[base + 5..]
                .iter()
                .take(4)
                .take_while(|c| c.is_ascii_digit() || **c == b'.')
                .copied()
                .collect();
            String::from_utf8(v)
                .ok()
                .filter(|v| v.len() >= 3)
                .unwrap_or_else(|| "1.4".into())
        };
        let tail = b.len().saturating_sub(4096);
        let chain = find_last(&b[tail..], b"startxref")
            .and_then(|i| Lex::new(b, tail + i + 9).uint())
            .ok_or(Error::Damaged("no startxref"))
            .and_then(|s| read_xref_chain(b, s as usize));
        let mut recovered = false;
        let mut x = match chain {
            Ok(x) => x,
            Err(_) => {
                recovered = true;
                Xref {
                    map: BTreeMap::new(),
                    trailer: Dict::new(),
                }
            }
        };
        // check every table entry points at its own object; scan if any does not
        let (mut scanned, mut trailers) = (None, Vec::new());
        let bad = |x: &Xref| {
            x.map.iter().any(|(&n, &(l, _))| match l {
                Loc::At(o) => {
                    let mut lx = Lex::new(b, o);
                    lx.uint() != Some(n as u64)
                }
                _ => false,
            })
        };
        if recovered || bad(&x) || dget(&x.trailer, b"Root").is_none() {
            let (objs, tr) = scan(b);
            recovered = true;
            for (&n, &(o, g)) in &objs {
                let e = x.map.entry(n).or_insert((Loc::At(o), g));
                let ok = match e.0 {
                    Loc::At(at) => Lex::new(b, at).uint() == Some(n as u64),
                    Loc::InStream(..) => true,
                    Loc::Free => false,
                };
                if !ok {
                    *e = (Loc::At(o), g);
                }
            }
            scanned = Some(objs);
            trailers = tr;
        }
        let mut trailer = x.trailer.clone();
        for t in trailers.iter().rev() {
            for (k, v) in t {
                if dget(&trailer, k).is_none() {
                    trailer.push((k.clone(), v.clone()));
                }
            }
        }
        if dget(&trailer, b"Encrypt").is_some_and(|e| !matches!(e, Obj::Null)) {
            return Err(Error::Encrypted);
        }

        // load objects: direct ones first, then object streams
        let map = x.map;
        let direct_len = |n: u32| -> Option<i64> {
            match map.get(&n) {
                Some(&(Loc::At(o), _)) => parse_indirect(b, o, &|_| None)
                    .ok()
                    .and_then(|(_, _, v)| v.as_int()),
                _ => None,
            }
        };
        let mut objs: HashMap<u32, Obj> = HashMap::new();
        for (&n, &(l, _)) in &map {
            if let Loc::At(o) = l {
                if let Ok((num, _, v)) = parse_indirect(b, o, &direct_len) {
                    if num == n {
                        objs.insert(n, v);
                    }
                }
            }
        }
        let mut stm_cache: HashMap<u32, Option<Vec<(u32, Obj)>>> = HashMap::new();
        let mut unpack = |s: u32, objs: &HashMap<u32, Obj>| -> Option<Vec<(u32, Obj)>> {
            stm_cache
                .entry(s)
                .or_insert_with(|| {
                    let Some(Obj::Stream(d, raw)) = objs.get(&s) else {
                        return None;
                    };
                    let data = decode(d, raw).ok()?;
                    let n = dget(d, b"N").and_then(Obj::as_int)?.clamp(0, 1 << 20) as usize;
                    let first = dget(d, b"First").and_then(Obj::as_int)?.max(0) as usize;
                    let mut lx = Lex::new(&data, 0);
                    let mut heads = Vec::new();
                    for _ in 0..n {
                        let (Some(num), Some(off)) = (lx.uint(), lx.uint()) else {
                            break;
                        };
                        heads.push((num, off));
                    }
                    let mut out = Vec::new();
                    for (num, off) in heads {
                        let at = first.checked_add(off as usize)?;
                        if at >= data.len() || num > u32::MAX as u64 {
                            continue;
                        }
                        let mut l = Lex::new(&data, at);
                        if let Ok(v) = l.object(0) {
                            out.push((num as u32, v));
                        }
                    }
                    Some(out)
                })
                .clone()
        };
        for (&n, &(l, _)) in &map {
            if let Loc::InStream(s, idx) = l {
                if let Some(list) = unpack(s, &objs) {
                    // the index says which; the header's own number confirms it
                    let hit = list
                        .get(idx as usize)
                        .filter(|(num, _)| *num == n)
                        .or_else(|| list.iter().find(|(num, _)| *num == n));
                    if let Some((_, v)) = hit {
                        objs.insert(n, v.clone());
                    }
                }
            }
        }
        if let Some(sc) = scanned {
            // a scanned file may also hide objects in object streams the table never named
            let stms: Vec<u32> = sc
                .keys()
                .copied()
                .filter(|n| matches!(objs.get(n), Some(Obj::Stream(d, _)) if dget(d, b"Type").is_some_and(|t| t.is_name(b"ObjStm"))))
                .collect();
            for s in stms {
                for (num, v) in unpack(s, &objs).unwrap_or_default() {
                    objs.entry(num).or_insert(v);
                }
            }
        }

        let mut doc = Doc {
            objs,
            pages: Vec::new(),
            tree: HashSet::new(),
            page_set: HashSet::new(),
            catalog: None,
            version,
            recovered,
        };
        let mut root = match dget(&trailer, b"Root") {
            Some(Obj::Ref(n, _)) if doc.objs.get(n).and_then(Obj::dict).is_some() => Some(*n),
            _ => None,
        };
        if root.is_none() {
            // a catalog found by its /Type
            let mut cands: Vec<u32> = doc
                .objs
                .iter()
                .filter(|(_, o)| {
                    o.dict()
                        .is_some_and(|d| dget(d, b"Type").is_some_and(|t| t.is_name(b"Catalog")))
                })
                .map(|(n, _)| *n)
                .collect();
            cands.sort_unstable();
            root = cands.last().copied();
            doc.recovered = true;
        }
        doc.catalog = root;
        if let Some(r) = root {
            if let Some(Obj::Name(v)) = doc
                .objs
                .get(&r)
                .and_then(Obj::dict)
                .and_then(|d| dget(d, b"Version"))
                .cloned()
            {
                if v.as_slice() > doc.version.as_bytes() && v.len() <= 4 {
                    doc.version = String::from_utf8_lossy(&v).into_owned();
                }
            }
            let top = doc
                .objs
                .get(&r)
                .and_then(Obj::dict)
                .and_then(|d| dget(d, b"Pages"))
                .cloned();
            if let Some(Obj::Ref(p, _)) = top {
                doc.walk(p)?;
            }
        }
        if doc.pages.is_empty() {
            // no usable page tree: every page object, in object order
            let mut leaves: Vec<u32> = doc
                .objs
                .iter()
                .filter(|(_, o)| {
                    o.dict()
                        .is_some_and(|d| dget(d, b"Type").is_some_and(|t| t.is_name(b"Page")))
                })
                .map(|(n, _)| *n)
                .collect();
            leaves.sort_unstable();
            for n in leaves.into_iter().take(MAX_PAGES) {
                let mut inherited = Dict::new();
                let mut cur = doc
                    .objs
                    .get(&n)
                    .and_then(Obj::dict)
                    .and_then(|d| dget(d, b"Parent"))
                    .cloned();
                let mut hops = 0;
                while let (Some(Obj::Ref(p, _)), true) = (cur.clone(), hops < MAX_DEPTH) {
                    hops += 1;
                    let Some(pd) = doc.objs.get(&p).and_then(Obj::dict) else {
                        break;
                    };
                    doc.tree.insert(p);
                    for k in INHERITED {
                        if dget(&inherited, k).is_none() {
                            if let Some(v) = dget(pd, k) {
                                inherited.push((k.to_vec(), v.clone()));
                            }
                        }
                    }
                    cur = dget(pd, b"Parent").cloned();
                }
                doc.pages.push(Page { num: n, inherited });
            }
            if !doc.pages.is_empty() {
                doc.recovered = true;
            }
        }
        if doc.pages.is_empty() {
            return Err(Error::Damaged("no pages found"));
        }
        doc.page_set = doc.pages.iter().map(|p| p.num).collect();
        // inherited entries the leaf itself has are not inherited
        for p in &mut doc.pages {
            if let Some(d) = doc.objs.get(&p.num).and_then(Obj::dict) {
                p.inherited.retain(|(k, _)| dget(d, k).is_none());
            }
        }
        Ok(doc)
    }

    fn walk(&mut self, top: u32) -> R<()> {
        let mut stack: Vec<(u32, Dict)> = vec![(top, Dict::new())];
        let mut seen = HashSet::new();
        while let Some((n, inh)) = stack.pop() {
            if !seen.insert(n) {
                continue;
            }
            let Some(d) = self.objs.get(&n).and_then(Obj::dict) else {
                continue;
            };
            let is_tree = dget(d, b"Type").is_some_and(|t| t.is_name(b"Pages"))
                || (dget(d, b"Kids").is_some()
                    && !dget(d, b"Type").is_some_and(|t| t.is_name(b"Page")));
            if is_tree {
                self.tree.insert(n);
                let mut here = inh.clone();
                for k in INHERITED {
                    if let Some(v) = dget(d, k) {
                        dset(&mut here, k, v.clone());
                    }
                }
                let kids: Vec<u32> = match dget(d, b"Kids") {
                    Some(Obj::Array(a)) => a
                        .iter()
                        .filter_map(|k| {
                            if let Obj::Ref(r, _) = k {
                                Some(*r)
                            } else {
                                None
                            }
                        })
                        .collect(),
                    Some(Obj::Ref(r, _)) => match self.objs.get(r) {
                        Some(Obj::Array(a)) => a
                            .iter()
                            .filter_map(|k| {
                                if let Obj::Ref(r, _) = k {
                                    Some(*r)
                                } else {
                                    None
                                }
                            })
                            .collect(),
                        _ => vec![],
                    },
                    _ => vec![],
                };
                for k in kids.into_iter().rev() {
                    stack.push((k, here.clone()));
                }
            } else {
                if self.pages.len() >= MAX_PAGES {
                    return Err(Error::TooLarge("too many pages"));
                }
                self.pages.push(Page {
                    num: n,
                    inherited: inh,
                });
            }
        }
        Ok(())
    }

    /// Number of pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether the cross-reference data was missing or wrong and the file was read by scanning.
    pub fn recovered(&self) -> bool {
        self.recovered
    }

    /// The header version (or the catalog's `/Version` when newer), such as `1.7`.
    pub fn version(&self) -> &str {
        &self.version
    }

    fn resolve<'a>(&'a self, mut o: &'a Obj) -> &'a Obj {
        for _ in 0..MAX_DEPTH {
            match o {
                Obj::Ref(n, _) => match self.objs.get(n) {
                    Some(v) => o = v,
                    None => return &Obj::Null,
                },
                _ => return o,
            }
        }
        &Obj::Null
    }

    fn page_entry(&self, i: usize, k: &[u8]) -> Option<&Obj> {
        let p = &self.pages[i];
        self.objs
            .get(&p.num)
            .and_then(Obj::dict)
            .and_then(|d| dget(d, k))
            .or_else(|| dget(&p.inherited, k))
            .map(|v| self.resolve(v))
    }

    fn rect(&self, o: Option<&Obj>) -> Option<[f64; 4]> {
        let Some(Obj::Array(a)) = o else { return None };
        if a.len() != 4 {
            return None;
        }
        let v: Vec<f64> = a.iter().filter_map(|x| self.resolve(x).as_num()).collect();
        if v.len() != 4 {
            return None;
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
        let r = self
            .page_entry(i, b"Rotate")
            .and_then(Obj::as_int)
            .unwrap_or(0);
        PageInfo {
            media_box,
            crop_box,
            rotate: (r.rem_euclid(360) / 90 * 90) as u16,
        }
    }
}

// ------------------------------------------------------------------ writing

fn write_obj(o: &Obj, out: &mut Vec<u8>) {
    match o {
        Obj::Null => out.extend_from_slice(b"null"),
        Obj::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Obj::Int(i) => out.extend_from_slice(i.to_string().as_bytes()),
        Obj::Real(r) => {
            let r = if r.is_finite() { *r } else { 0.0 };
            let mut s = format!("{r}");
            if s.contains('.') && s.len() > 12 {
                // keep the precision PDF readers use (about 6 significant decimals)
                s = format!("{r:.6}");
                while s.ends_with('0') {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
            }
            out.extend_from_slice(s.as_bytes());
        }
        Obj::Str(s) => {
            out.push(b'(');
            for &c in s {
                match c {
                    b'(' | b')' | b'\\' => {
                        out.push(b'\\');
                        out.push(c);
                    }
                    b'\r' => out.extend_from_slice(b"\\r"),
                    _ => out.push(c),
                }
            }
            out.push(b')');
        }
        Obj::Name(n) => {
            out.push(b'/');
            for &c in n {
                if c == b'#' || !(0x21..=0x7e).contains(&c) || is_delim(c) {
                    let _ = write!(Hex(out), "#{c:02X}");
                } else {
                    out.push(c);
                }
            }
        }
        Obj::Array(a) => {
            out.push(b'[');
            for (i, v) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_obj(v, out);
            }
            out.push(b']');
        }
        Obj::Dict(d) => write_dict(d, out),
        Obj::Stream(d, data) => {
            let mut d = d.clone();
            dset(&mut d, b"Length", Obj::Int(data.len() as i64));
            write_dict(&d, out);
            out.extend_from_slice(b"\nstream\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\nendstream");
        }
        Obj::Ref(n, _) => out.extend_from_slice(format!("{n} 0 R").as_bytes()),
    }
}

struct Hex<'a>(&'a mut Vec<u8>);
impl std::fmt::Write for Hex<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

fn write_dict(d: &Dict, out: &mut Vec<u8>) {
    out.extend_from_slice(b"<<");
    for (k, v) in d {
        write_obj(&Obj::Name(k.clone()), out);
        out.push(b' ');
        write_obj(v, out);
        out.push(b' ');
    }
    out.extend_from_slice(b">>");
}

/// Renumbering state for one source document.
struct Copy<'a> {
    doc: &'a Doc,
    /// old page object -> new number of its first appearance
    pages: HashMap<u32, u32>,
    map: HashMap<u32, u32>,
    todo: Vec<u32>,
}

impl Copy<'_> {
    fn remap(&mut self, o: &Obj, next: &mut u32) -> Obj {
        match o {
            Obj::Ref(n, _) => {
                if let Some(&p) = self.pages.get(n) {
                    return Obj::Ref(p, 0);
                }
                if self.doc.tree.contains(n)
                    || Some(*n) == self.doc.catalog
                    || self.doc.page_set.contains(n)
                    || !self.doc.objs.contains_key(n)
                {
                    return Obj::Null;
                }
                let new = *self.map.entry(*n).or_insert_with(|| {
                    let v = *next;
                    *next += 1;
                    self.todo.push(*n);
                    v
                });
                Obj::Ref(new, 0)
            }
            Obj::Array(a) => Obj::Array(a.iter().map(|v| self.remap(v, next)).collect()),
            Obj::Dict(d) => Obj::Dict(
                d.iter()
                    .map(|(k, v)| (k.clone(), self.remap(v, next)))
                    .collect(),
            ),
            Obj::Stream(d, data) => Obj::Stream(
                d.iter()
                    .map(|(k, v)| (k.clone(), self.remap(v, next)))
                    .collect(),
                data.clone(),
            ),
            other => other.clone(),
        }
    }
}

/// Write a new PDF whose pages are `picks` in order: `(doc index, page index,
/// extra clockwise turn in degrees, a multiple of 90)`. The same page may be
/// picked more than once. Only objects the chosen pages reach are written.
pub fn assemble(docs: &[Doc], picks: &[(usize, usize, i32)]) -> R<Vec<u8>> {
    if picks.is_empty() {
        return Err(Error::Usage("no pages to write"));
    }
    for &(d, p, r) in picks {
        if d >= docs.len() || p >= docs[d].page_count() {
            return Err(Error::Usage("page index out of range"));
        }
        if r % 90 != 0 {
            return Err(Error::Usage("rotation must be a multiple of 90 degrees"));
        }
    }
    let page_nums: Vec<u32> = (0..picks.len() as u32).map(|i| 3 + i).collect();
    let mut next = 3 + picks.len() as u32;
    let mut copies: Vec<Copy<'_>> = docs
        .iter()
        .map(|doc| Copy {
            doc,
            pages: HashMap::new(),
            map: HashMap::new(),
            todo: Vec::new(),
        })
        .collect();
    for (k, &(d, p, _)) in picks.iter().enumerate() {
        let old = docs[d].pages[p].num;
        copies[d].pages.entry(old).or_insert(page_nums[k]);
    }
    let mut out_objs: Vec<(u32, Obj)> = Vec::new();
    for (k, &(d, p, r)) in picks.iter().enumerate() {
        let doc = &docs[d];
        let page = &doc.pages[p];
        let mut dict = doc
            .objs
            .get(&page.num)
            .and_then(Obj::dict)
            .cloned()
            .unwrap_or_default();
        dict.retain(|(k, _)| k != b"Parent" && k != b"B");
        for (k, v) in &page.inherited {
            if dget(&dict, k).is_none() {
                dict.push((k.clone(), v.clone()));
            }
        }
        if dget(&dict, b"MediaBox").is_none() {
            dict.push((
                b"MediaBox".to_vec(),
                Obj::Array(vec![Obj::Int(0), Obj::Int(0), Obj::Int(612), Obj::Int(792)]),
            ));
        }
        let turn = (i64::from(doc.page_info(p).rotate) + i64::from(r)).rem_euclid(360);
        dset(&mut dict, b"Rotate", Obj::Int(turn));
        let mut new = match copies[d].remap(&Obj::Dict(dict), &mut next) {
            Obj::Dict(x) => x,
            _ => Dict::new(),
        };
        if !dget(&new, b"Type").is_some_and(|t| t.is_name(b"Page")) {
            dset(&mut new, b"Type", Obj::Name(b"Page".to_vec()));
        }
        new.insert(0, (b"Parent".to_vec(), Obj::Ref(2, 0)));
        out_objs.push((page_nums[k], Obj::Dict(new)));
        // drain what this page reaches
        while let Some(old) = copies[d].todo.pop() {
            let new_num = copies[d].map[&old];
            let o = docs[d].objs.get(&old).cloned().unwrap_or(Obj::Null);
            let v = copies[d].remap(&o, &mut next);
            out_objs.push((new_num, v));
        }
        if next as usize > MAX_OBJECTS + picks.len() + 3 {
            return Err(Error::TooLarge("too many objects"));
        }
    }
    let mut version = docs
        .iter()
        .map(|d| d.version.clone())
        .max()
        .unwrap_or_default();
    if version.as_str() < "1.4" {
        version = "1.4".into();
    }
    let catalog = Obj::Dict(vec![
        (b"Type".to_vec(), Obj::Name(b"Catalog".to_vec())),
        (b"Pages".to_vec(), Obj::Ref(2, 0)),
    ]);
    let kids = Obj::Array(page_nums.iter().map(|&n| Obj::Ref(n, 0)).collect());
    let tree = Obj::Dict(vec![
        (b"Type".to_vec(), Obj::Name(b"Pages".to_vec())),
        (b"Kids".to_vec(), kids),
        (b"Count".to_vec(), Obj::Int(picks.len() as i64)),
    ]);
    out_objs.push((1, catalog));
    out_objs.push((2, tree));
    out_objs.sort_by_key(|(n, _)| *n);

    let mut out = Vec::new();
    out.extend_from_slice(format!("%PDF-{version}\n%").as_bytes());
    out.extend_from_slice(&[0xe2, 0xe3, 0xcf, 0xd3, b'\n']);
    let mut offsets = vec![0usize; next as usize];
    for (n, o) in &out_objs {
        offsets[*n as usize] = out.len();
        out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        write_obj(o, &mut out);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {next}\n0000000000 65535 f \n").as_bytes());
    for off in &offsets[1..] {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<</Size {next} /Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    Ok(out)
}
