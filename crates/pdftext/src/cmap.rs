//! CMaps: ToUnicode and embedded encoding CMaps (codespace ranges, bfchar,
//! bfrange with increments and arrays, cidchar, cidrange, WMode), the
//! predefined CJK CMaps by name, and CP949 (KS X 1001 + UHC) decoding.

use crate::lex::{Lexer, Tok};
use crate::tables;
use alloc::vec::Vec;

/// Most entries kept from one CMap (bfchar + array members + cidchar).
pub const MAX_ENTRIES: usize = 1 << 20;
/// Most code-point units one mapping keeps (longer ones are cut).
pub const MAX_CHARS: usize = 8;

/// Up to [`MAX_CHARS`] characters: what one code maps to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Chars {
    /// The characters.
    pub c: [char; MAX_CHARS],
    /// How many are used.
    pub n: usize,
}

impl Chars {
    pub(crate) fn push(&mut self, ch: char) {
        if self.n < MAX_CHARS {
            self.c[self.n] = ch;
            self.n += 1;
        }
    }
    pub(crate) fn as_slice(&self) -> &[char] {
        &self.c[..self.n]
    }
    pub(crate) fn clear(&mut self) {
        self.n = 0;
    }
}

/// UTF-16BE code units (bytes, odd count: the last byte alone is one unit)
/// to characters; unpaired surrogates are dropped.
pub(crate) fn utf16_into(b: &[u8], out: &mut Chars) {
    let mut units: [u16; 2 * MAX_CHARS] = [0; 2 * MAX_CHARS];
    let mut n = 0;
    let mut i = 0;
    while i < b.len() && n < units.len() {
        units[n] = if i + 1 < b.len() {
            (b[i] as u16) << 8 | b[i + 1] as u16
        } else {
            b[i] as u16
        };
        n += 1;
        i += 2;
    }
    units_into(&units[..n], out);
}

pub(crate) fn units_into(u: &[u16], out: &mut Chars) {
    let mut i = 0;
    while i < u.len() {
        let a = u[i] as u32;
        if (0xD800..0xDC00).contains(&a)
            && i + 1 < u.len()
            && (0xDC00..0xE000).contains(&(u[i + 1] as u32))
        {
            let c = 0x10000 + ((a - 0xD800) << 10) + (u[i + 1] as u32 - 0xDC00);
            if let Some(ch) = char::from_u32(c) {
                out.push(ch);
            }
            i += 2;
            continue;
        }
        if let Some(ch) = char::from_u32(a) {
            out.push(ch);
        }
        i += 1;
    }
}

#[derive(Clone, Debug)]
struct Space {
    len: u8,
    lo: [u8; 4],
    hi: [u8; 4],
}

#[derive(Clone, Debug)]
enum Dst {
    /// Destination UTF-16 units; the last one is incremented by the offset.
    Inc(Vec<u16>),
    /// One destination per code, from `pool_idx` in `arrs`.
    Arr(u32),
}

#[derive(Clone, Debug)]
struct URange {
    len: u8,
    lo: u32,
    hi: u32,
    dst: Dst,
}

/// A parsed CMap.
#[derive(Clone, Debug, Default)]
pub struct CMap {
    spaces: Vec<Space>,
    /// (len << 32 | code, start in pool, count)
    chars: Vec<(u64, u32, u8)>,
    pool: Vec<char>,
    ranges: Vec<URange>,
    /// Array destinations: (start in pool, count) per member.
    arrs: Vec<(u32, u8)>,
    cid_chars: Vec<(u64, u32)>,
    cid_ranges: Vec<(u8, u32, u32, u32)>,
    /// `/WMode 1`: vertical.
    pub vertical: bool,
    /// The name given to `usecmap`, if any.
    pub usecmap: Option<Vec<u8>>,
}

fn be(b: &[u8]) -> u32 {
    let mut v: u32 = 0;
    for &x in b.iter().take(4) {
        v = v << 8 | x as u32;
    }
    v
}

fn key(len: usize, code: u32) -> u64 {
    (len as u64) << 32 | code as u64
}

fn name_to_chars(n: &[u8], out: &mut Chars) {
    crate::font::glyph_name_into(n, out);
}

impl CMap {
    /// Parses a CMap (ToUnicode or encoding). Never fails: what cannot be
    /// read is left out.
    pub fn parse(data: &[u8]) -> CMap {
        let mut m = CMap::default();
        let mut lx = Lexer::new(data);
        #[derive(PartialEq, Clone, Copy)]
        enum Sec {
            None,
            Space,
            BfChar,
            BfRange,
            CidChar,
            CidRange,
            Skip,
        }
        let mut sec = Sec::None;
        let mut buf: Vec<Tok<'_>> = Vec::new();
        let mut arr: Option<Vec<Vec<u8>>> = None;
        let mut last_name: Option<Vec<u8>> = None;
        let mut entries = 0usize;
        let mut tmp = Chars::default();
        for t in lx.by_ref() {
            if let Some(a) = arr.as_mut() {
                match t {
                    Tok::ArrClose => {
                        let members = arr.take().unwrap_or_default();
                        // bfrange with an array destination: buf holds lo, hi
                        if sec == Sec::BfRange && buf.len() == 2 {
                            if let (Tok::Str(lo), Tok::Str(hi)) = (&buf[0], &buf[1]) {
                                let (l, h) = (be(lo), be(hi));
                                if h >= l && !lo.is_empty() && lo.len() <= 4 {
                                    let start = m.arrs.len() as u32;
                                    for mem in members.iter().take((h - l + 1) as usize) {
                                        if entries >= MAX_ENTRIES {
                                            break;
                                        }
                                        entries += 1;
                                        tmp.clear();
                                        utf16_into(mem, &mut tmp);
                                        let ps = m.pool.len() as u32;
                                        m.pool.extend_from_slice(tmp.as_slice());
                                        m.arrs.push((ps, tmp.n as u8));
                                    }
                                    let count = m.arrs.len() as u32 - start;
                                    if count > 0 {
                                        m.ranges.push(URange {
                                            len: lo.len() as u8,
                                            lo: l,
                                            hi: l + count - 1,
                                            dst: Dst::Arr(start),
                                        });
                                    }
                                }
                            }
                        }
                        buf.clear();
                    }
                    Tok::Str(s) => a.push(s.into_owned()),
                    _ => {}
                }
                continue;
            }
            match t {
                Tok::Op(op) => {
                    match op {
                        b"begincodespacerange" => sec = Sec::Space,
                        b"beginbfchar" => sec = Sec::BfChar,
                        b"beginbfrange" => sec = Sec::BfRange,
                        b"begincidchar" => sec = Sec::CidChar,
                        b"begincidrange" => sec = Sec::CidRange,
                        b"beginnotdefrange" | b"beginnotdefchar" => sec = Sec::Skip,
                        b"usecmap" => m.usecmap = last_name.take(),
                        b"def" => {
                            if buf.len() >= 2 {
                                if let (Tok::Name(n), Tok::Num(v)) =
                                    (&buf[buf.len() - 2], &buf[buf.len() - 1])
                                {
                                    if &n[..] == b"WMode" {
                                        m.vertical = *v == 1.0;
                                    }
                                }
                            }
                        }
                        _ => {
                            if op.starts_with(b"end") {
                                sec = Sec::None;
                            }
                        }
                    }
                    buf.clear();
                    continue;
                }
                Tok::Name(ref n) => {
                    last_name = Some(n.to_vec());
                }
                Tok::ArrOpen => {
                    arr = Some(Vec::new());
                    continue;
                }
                _ => {}
            }
            if sec == Sec::None || sec == Sec::Skip {
                if matches!(t, Tok::Name(_) | Tok::Num(_)) {
                    buf.push(t);
                    if buf.len() > 4 {
                        buf.remove(0);
                    }
                }
                continue;
            }
            buf.push(t);
            let need = match sec {
                Sec::Space | Sec::BfChar | Sec::CidChar => 2,
                _ => 3,
            };
            if buf.len() < need {
                continue;
            }
            if entries >= MAX_ENTRIES {
                buf.clear();
                continue;
            }
            match sec {
                Sec::Space => {
                    if let (Tok::Str(lo), Tok::Str(hi)) = (&buf[0], &buf[1]) {
                        if !lo.is_empty() && lo.len() <= 4 && lo.len() == hi.len() {
                            let mut s = Space {
                                len: lo.len() as u8,
                                lo: [0; 4],
                                hi: [0; 4],
                            };
                            s.lo[..lo.len()].copy_from_slice(lo);
                            s.hi[..hi.len()].copy_from_slice(hi);
                            m.spaces.push(s);
                        }
                    }
                }
                Sec::BfChar => {
                    if let Tok::Str(src) = &buf[0] {
                        if !src.is_empty() && src.len() <= 4 {
                            tmp.clear();
                            match &buf[1] {
                                Tok::Str(d) => utf16_into(d, &mut tmp),
                                Tok::Name(n) => name_to_chars(n, &mut tmp),
                                _ => {}
                            }
                            entries += 1;
                            let ps = m.pool.len() as u32;
                            m.pool.extend_from_slice(tmp.as_slice());
                            m.chars.push((key(src.len(), be(src)), ps, tmp.n as u8));
                        }
                    }
                }
                Sec::BfRange => {
                    if let (Tok::Str(lo), Tok::Str(hi)) = (&buf[0], &buf[1]) {
                        let (l, h) = (be(lo), be(hi));
                        if !lo.is_empty() && lo.len() <= 4 && h >= l {
                            match &buf[2] {
                                Tok::Str(d) => {
                                    let mut u = Vec::with_capacity(d.len().div_ceil(2));
                                    let mut i = 0;
                                    while i < d.len() {
                                        u.push(if i + 1 < d.len() {
                                            (d[i] as u16) << 8 | d[i + 1] as u16
                                        } else {
                                            d[i] as u16
                                        });
                                        i += 2;
                                    }
                                    if !u.is_empty() {
                                        entries += 1;
                                        m.ranges.push(URange {
                                            len: lo.len() as u8,
                                            lo: l,
                                            hi: h,
                                            dst: Dst::Inc(u),
                                        });
                                    }
                                }
                                Tok::Name(n) => {
                                    // a range to one glyph name: only its first code is meaningful
                                    tmp.clear();
                                    name_to_chars(n, &mut tmp);
                                    entries += 1;
                                    let ps = m.pool.len() as u32;
                                    m.pool.extend_from_slice(tmp.as_slice());
                                    m.chars.push((key(lo.len(), l), ps, tmp.n as u8));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Sec::CidChar => {
                    if let (Tok::Str(src), Tok::Num(cid)) = (&buf[0], &buf[1]) {
                        if !src.is_empty() && src.len() <= 4 && *cid >= 0.0 {
                            entries += 1;
                            m.cid_chars.push((key(src.len(), be(src)), *cid as u32));
                        }
                    }
                }
                Sec::CidRange => {
                    if let (Tok::Str(lo), Tok::Str(hi), Tok::Num(cid)) = (&buf[0], &buf[1], &buf[2])
                    {
                        let (l, h) = (be(lo), be(hi));
                        if !lo.is_empty() && lo.len() <= 4 && h >= l && *cid >= 0.0 {
                            entries += 1;
                            m.cid_ranges.push((lo.len() as u8, l, h, *cid as u32));
                        }
                    }
                }
                Sec::None | Sec::Skip => {}
            }
            buf.clear();
        }
        // later entries win (as in pdf.js and poppler): stable sort, then keep the last of equal keys
        m.chars.sort_by_key(|e| e.0);
        let mut dedup: Vec<(u64, u32, u8)> = Vec::with_capacity(m.chars.len());
        for e in m.chars.drain(..) {
            if dedup.last().is_some_and(|l| l.0 == e.0) {
                dedup.pop();
            }
            dedup.push(e);
        }
        m.chars = dedup;
        m.ranges.sort_by_key(|r| (r.len, r.lo));
        m.cid_chars.sort_by_key(|e| e.0);
        m.cid_ranges.sort_by_key(|r| (r.0, r.1));
        m
    }

    /// Whether the CMap has codespace ranges.
    pub fn has_codespace(&self) -> bool {
        !self.spaces.is_empty()
    }

    /// Whether the CMap maps anything to Unicode.
    pub fn has_unicode(&self) -> bool {
        !self.chars.is_empty() || !self.ranges.is_empty()
    }

    /// The length of the code at the start of `s` by the codespace ranges
    /// (1 when there are none or `s` is empty).
    pub fn code_len(&self, s: &[u8]) -> usize {
        if self.spaces.is_empty() || s.is_empty() {
            return 1;
        }
        for n in 1..=4usize {
            if n > s.len() {
                break;
            }
            for sp in &self.spaces {
                if sp.len as usize == n && (0..n).all(|k| sp.lo[k] <= s[k] && s[k] <= sp.hi[k]) {
                    return n;
                }
            }
        }
        // no range matches: the shortest range length whose first byte fits, else the shortest
        let mut best = 0usize;
        for sp in &self.spaces {
            if sp.lo[0] <= s[0] && s[0] <= sp.hi[0] && (best == 0 || (sp.len as usize) < best) {
                best = sp.len as usize;
            }
        }
        if best == 0 {
            best = self
                .spaces
                .iter()
                .map(|s| s.len as usize)
                .min()
                .unwrap_or(1);
        }
        best.min(s.len()).max(1)
    }

    fn lookup_exact(&self, len: usize, code: u32, out: &mut Chars) -> bool {
        let k = key(len, code);
        if let Ok(i) = self.chars.binary_search_by_key(&k, |e| e.0) {
            let (_, s, n) = self.chars[i];
            for &c in &self.pool[s as usize..s as usize + n as usize] {
                out.push(c);
            }
            return true;
        }
        // ranges: the last range (by start) at or before code, of this length
        let idx = self
            .ranges
            .partition_point(|r| (r.len as usize, r.lo) <= (len, code));
        let mut i = idx;
        // overlapping ranges are rare; look back a few
        let mut looked = 0;
        while i > 0 && looked < 8 {
            i -= 1;
            looked += 1;
            let r = &self.ranges[i];
            if r.len as usize != len {
                break;
            }
            if code >= r.lo && code <= r.hi {
                let off = code - r.lo;
                match &r.dst {
                    Dst::Inc(u) => {
                        let mut v: [u16; 2 * MAX_CHARS] = [0; 2 * MAX_CHARS];
                        let n = u.len().min(v.len());
                        v[..n].copy_from_slice(&u[..n]);
                        if n > 0 {
                            let last = v[n - 1] as u32 + off;
                            if last > 0xFFFF && n == 1 {
                                if let Some(ch) = char::from_u32(last) {
                                    out.push(ch);
                                }
                                return true;
                            }
                            v[n - 1] = last as u16;
                        }
                        units_into(&v[..n], out);
                    }
                    Dst::Arr(start) => {
                        let (s, n) = self.arrs[*start as usize + off as usize];
                        for &c in &self.pool[s as usize..s as usize + n as usize] {
                            out.push(c);
                        }
                    }
                }
                return true;
            }
        }
        false
    }

    /// Unicode for a code of `len` bytes. A code not found at its own length
    /// is looked up at the other lengths (ToUnicode CMaps whose codespace
    /// disagrees with the font's codes are common).
    pub fn lookup(&self, len: usize, code: u32, out: &mut Chars) -> bool {
        if self.lookup_exact(len, code, out) {
            return true;
        }
        for n in 1..=4 {
            if n != len && (n >= 4 || code < 1 << (8 * n)) && self.lookup_exact(n, code, out) {
                return true;
            }
        }
        false
    }

    /// The CID of a code (encoding CMaps).
    pub fn cid(&self, len: usize, code: u32) -> Option<u32> {
        let k = key(len, code);
        if let Ok(i) = self.cid_chars.binary_search_by_key(&k, |e| e.0) {
            return Some(self.cid_chars[i].1);
        }
        let idx = self
            .cid_ranges
            .partition_point(|r| (r.0 as usize, r.1) <= (len, code));
        let mut i = idx;
        let mut looked = 0;
        while i > 0 && looked < 8 {
            i -= 1;
            looked += 1;
            let r = self.cid_ranges[i];
            if r.0 as usize != len {
                break;
            }
            if code >= r.1 && code <= r.2 {
                return Some(r.3 + (code - r.1));
            }
        }
        None
    }

    /// Entries kept (for size reports).
    pub fn entries(&self) -> usize {
        self.chars.len()
            + self.ranges.len()
            + self.arrs.len()
            + self.cid_chars.len()
            + self.cid_ranges.len()
    }
}

/// How a predefined (named) CMap reads codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Predef {
    /// Identity-H/V: 2-byte codes, CID = code; text only through ToUnicode.
    Identity,
    /// Uni*-UCS2-*: 2-byte codes = UCS-2.
    Ucs2,
    /// Uni*-UTF16-*: 2 or 4 bytes (surrogate pairs).
    Utf16,
    /// Uni*-UTF8-*: 1 to 4 bytes.
    Utf8,
    /// Uni*-UTF32-*: 4 bytes.
    Utf32,
    /// KSC-EUC, KSCms-UHC, KSCpc-EUC: 1 byte below 0x81, else 2; CP949 text.
    Cp949,
    /// Shift-JIS (RKSJ): 2 bytes after 0x81-0x9F and 0xE0-0xFC.
    Sjis,
    /// Other EUC/GBK/Big5 CMaps: 2 bytes after 0x81-0xFE; text only through ToUnicode.
    Lead81,
    /// Any other name: 2-byte codes, text only through ToUnicode.
    TwoByte,
}

/// The predefined CMap a name means, and whether it is vertical (`-V`).
pub fn predef(name: &[u8]) -> (Predef, bool) {
    let vertical = name.ends_with(b"-V");
    let has = |p: &[u8]| name.windows(p.len()).any(|w| w == p);
    let p = if name.starts_with(b"Identity") {
        Predef::Identity
    } else if has(b"UCS2") {
        Predef::Ucs2
    } else if has(b"UTF16") {
        Predef::Utf16
    } else if has(b"UTF8") {
        Predef::Utf8
    } else if has(b"UTF32") {
        Predef::Utf32
    } else if name.starts_with(b"KSC") && (has(b"EUC") || has(b"UHC")) {
        Predef::Cp949
    } else if has(b"RKSJ") {
        Predef::Sjis
    } else if has(b"EUC") || has(b"GBK") || has(b"B5") || has(b"GB-") {
        Predef::Lead81
    } else {
        Predef::TwoByte
    };
    (p, vertical)
}

impl Predef {
    /// The length of the code at the start of `s`.
    pub fn code_len(self, s: &[u8]) -> usize {
        let b = s[0];
        let n = match self {
            Predef::Identity | Predef::Ucs2 | Predef::TwoByte => 2,
            Predef::Utf16 => {
                if (0xD8..0xDC).contains(&b) {
                    4
                } else {
                    2
                }
            }
            Predef::Utf8 => match b {
                0..=0x7F => 1,
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                0xF0..=0xF7 => 4,
                _ => 1,
            },
            Predef::Utf32 => 4,
            Predef::Cp949 | Predef::Lead81 => {
                if b >= 0x81 {
                    2
                } else {
                    1
                }
            }
            Predef::Sjis => {
                if (0x81..=0x9F).contains(&b) || (0xE0..=0xFC).contains(&b) {
                    2
                } else {
                    1
                }
            }
        };
        n.min(s.len()).max(1)
    }

    /// Text straight from the code, for the Unicode-based CMaps and CP949.
    pub fn text(self, c: &[u8], cp: &Cp949, out: &mut Chars) -> bool {
        match self {
            Predef::Ucs2 => {
                if c.len() == 2 {
                    if let Some(ch) = char::from_u32(be(c)) {
                        out.push(ch);
                        return true;
                    }
                }
                false
            }
            Predef::Utf16 => {
                let before = out.n;
                utf16_into(c, out);
                out.n > before
            }
            Predef::Utf8 => match core::str::from_utf8(c) {
                Ok(s) => {
                    for ch in s.chars() {
                        out.push(ch);
                    }
                    !s.is_empty()
                }
                Err(_) => false,
            },
            Predef::Utf32 => match char::from_u32(be(c)) {
                Some(ch) => {
                    out.push(ch);
                    true
                }
                None => false,
            },
            Predef::Cp949 => {
                if c.len() == 1 {
                    if c[0] < 0x80 {
                        out.push(c[0] as char);
                        return true;
                    }
                    return false;
                }
                match cp.decode(c[0], c[1]) {
                    Some(ch) => {
                        out.push(ch);
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }
}

/// CP949 decoding (KS X 1001 in EUC-KR form plus the UHC hangul extension).
pub struct Cp949 {
    /// Set bits of `KSX_HANGUL` before each word.
    prefix: [u16; tables::KSX_HANGUL.len() + 1],
}

impl Default for Cp949 {
    fn default() -> Self {
        Cp949::new()
    }
}

impl Cp949 {
    pub(crate) const fn from_prefix(prefix: [u16; tables::KSX_HANGUL.len() + 1]) -> Cp949 {
        Cp949 { prefix }
    }

    /// Builds the rank table (175 words).
    pub fn new() -> Cp949 {
        let mut prefix = [0u16; tables::KSX_HANGUL.len() + 1];
        for (i, w) in tables::KSX_HANGUL.iter().enumerate() {
            prefix[i + 1] = prefix[i] + w.count_ones() as u16;
        }
        Cp949 { prefix }
    }

    /// The `k`-th (0-based) syllable with bit `set` in the KS X 1001 set.
    fn select(&self, k: usize, set: bool) -> Option<u32> {
        let words = tables::KSX_HANGUL.len();
        // count of matching bits before word i
        let before = |i: usize| -> usize {
            if set {
                self.prefix[i] as usize
            } else {
                i * 64 - self.prefix[i] as usize
            }
        };
        let (mut lo, mut hi) = (0usize, words);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if before(mid + 1) <= k {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo >= words {
            return None;
        }
        let mut w = tables::KSX_HANGUL[lo];
        if !set {
            w = !w;
        }
        let mut r = k - before(lo);
        for b in 0..64 {
            if w >> b & 1 == 1 {
                if r == 0 {
                    let i = lo * 64 + b;
                    return if i < 11172 {
                        Some(0xAC00 + i as u32)
                    } else {
                        None
                    };
                }
                r -= 1;
            }
        }
        None
    }

    /// The character of a two-byte CP949 code.
    pub fn decode(&self, lead: u8, trail: u8) -> Option<char> {
        let (l, t) = (lead as usize, trail as usize);
        if (0xB0..=0xC8).contains(&l) && (0xA1..=0xFE).contains(&t) {
            let k = (l - 0xB0) * 94 + (t - 0xA1);
            return if k < 2350 {
                self.select(k, true).and_then(char::from_u32)
            } else {
                None
            };
        }
        if (0xA1..=0xAF).contains(&l) && (0xA1..=0xFE).contains(&t) {
            let v = tables::KSX_OTHER[(l - 0xA1) * 94 + (t - 0xA1)];
            return if v == 0 {
                None
            } else {
                char::from_u32(v as u32)
            };
        }
        if (0xCA..=0xFD).contains(&l) && (0xA1..=0xFE).contains(&t) {
            let v = tables::KSX_OTHER[(15 + l - 0xCA) * 94 + (t - 0xA1)];
            return if v == 0 {
                None
            } else {
                char::from_u32(v as u32)
            };
        }
        if (0x81..=0xC6).contains(&l) {
            let tt = match t {
                0x41..=0x5A => t - 0x41,
                0x61..=0x7A => t - 0x61 + 26,
                0x81..=0xFE => t - 0x81 + 52,
                _ => return None,
            };
            let q = if l <= 0xA0 {
                (l - 0x81) * 178 + tt
            } else if tt < 84 {
                32 * 178 + (l - 0xA1) * 84 + tt
            } else {
                return None;
            };
            return if q < 11172 - 2350 {
                self.select(q, false).and_then(char::from_u32)
            } else {
                None
            };
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(m: &CMap, len: usize, code: u32) -> alloc::string::String {
        let mut c = Chars::default();
        m.lookup(len, code, &mut c);
        c.as_slice().iter().collect()
    }

    #[test]
    fn tounicode() {
        let m = CMap::parse(
            b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /X def
            1 begincodespacerange <0000> <FFFF> endcodespacerange
            2 beginbfchar <0003> <0020> <0010> <D835DC00> endbfchar
            2 beginbfrange <0020> <0022> <AC00> <0030> <0031> [<0041> <00660069>] endbfrange
            1 beginbfchar <0011> /Euro endbfchar
            endcmap",
        );
        assert_eq!(text(&m, 2, 3), " ");
        assert_eq!(text(&m, 2, 0x10), "\u{1D400}");
        assert_eq!(text(&m, 2, 0x22), "갂");
        assert_eq!(text(&m, 2, 0x31), "fi");
        assert_eq!(text(&m, 2, 0x11), "€");
        assert_eq!(text(&m, 2, 0x40), "");
        assert_eq!(m.code_len(&[0, 3]), 2);
    }

    #[test]
    fn cp949_samples() {
        let cp = Cp949::new();
        assert_eq!(cp.decode(0xB0, 0xA1), Some('가'));
        assert_eq!(cp.decode(0xC8, 0xFE), Some('힝'));
        assert_eq!(cp.decode(0x81, 0x41), Some('갂'));
        assert_eq!(cp.decode(0xC6, 0x52), Some('힣'));
        assert_eq!(cp.decode(0xC6, 0x41), Some('힍'));
        assert_eq!(cp.decode(0xC6, 0x53), None);
        assert_eq!(cp.decode(0xA1, 0xA1), Some('\u{3000}'));
        assert_eq!(cp.decode(0xCA, 0xA1), Some('伽'));
    }
}
