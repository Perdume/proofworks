//! A page's paint log for maskcheck: glyph boxes, filled paths and images in
//! the order the page paints them, form XObjects flattened in place, with the
//! clip box, glyph clips, fill opacity, blend mode and fill colour.
//!
//! **Stand-in for pdftext's paint-log output (R9-01, "칠하기 기록").** It
//! follows P33's `run()` (research/nondev/probes10/p33_pdfcover.py), which is
//! also what research/maskcheck/mk_paintlogs.py records, and reads fonts only
//! as far as glyph boxes and the text of revisions need: `/Widths`, `/W`,
//! `/DW`, the standard 14 widths, ToUnicode, Identity-H and the UCS-2 Korean
//! CMaps. When pdftext's paint log is merged, the bundle takes it from there
//! and this file goes.
//!
//! The glyphs' text never leaves the bundle: it is used to name the *kind*
//! of what is left behind (kpii) and to diff revisions, never shown.

use super::std14;
use maskcheck::{BBox, Glyph, GlyphMode, ImageOp, Op, PaintLog, SubPath, fills_from_path};
use pdfpages::{Dict, Doc, Obj};
use std::collections::BTreeMap;

/// One page as recorded.
#[derive(Clone, Debug, Default)]
pub struct Page {
    /// The paint log maskcheck judges.
    pub log: PaintLog,
    /// For each `Op::Glyph` in `log.ops`, by op index: its text (one char, or
    /// more for a ligature; `\u{FFFD}` when the font has no mapping).
    pub text: BTreeMap<usize, String>,
    /// The page's media box `[x0 y0 x1 y1]`.
    pub media: [f64; 4],
    /// Images drawn: id (object number) to the stream's object number.
    pub images: Vec<u32>,
    /// Ops cut because the page went over [`MAX_OPS`].
    pub truncated: bool,
}

impl Page {
    /// The page's text in paint order: glyph text, and a space for every
    /// other operation (as P33's `text_of`). For revision diffs only.
    pub fn plain(&self) -> String {
        let mut s = String::new();
        for (i, op) in self.log.ops.iter().enumerate() {
            match op {
                Op::Glyph(_) => s.push_str(self.text.get(&i).map_or("\u{FFFD}", |t| t.as_str())),
                _ => s.push(' '),
            }
        }
        s
    }
}

/// Most operations recorded for one page (a map with a million strokes
/// stops here and says so).
pub const MAX_OPS: usize = 400_000;
const MAX_DEPTH: u32 = 8;

type M = [f64; 6];
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mul(a: &M, b: &M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn apply(m: &M, x: f64, y: f64) -> (f64, f64) {
    (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
}

fn bbox_of(pts: &[(f64, f64)]) -> [f64; 4] {
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for &(x, y) in pts {
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
    }
    b
}

fn isect(a: Option<[f64; 4]>, b: [f64; 4]) -> [f64; 4] {
    match a {
        None => b,
        Some(a) => [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])],
    }
}

fn bb(b: [f64; 4]) -> BBox {
    BBox::new(b[0] as f32, b[1] as f32, b[2] as f32, b[3] as f32)
}

// ------------------------------------------------------------------ lexer

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(Vec<u8>),
    Str(Vec<u8>),
    Arr(Vec<Tok>),
    Other,
}

impl Tok {
    fn num(&self) -> Option<f64> {
        if let Tok::Num(n) = self { Some(*n) } else { None }
    }
}

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0 | 0x0C)
}
fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

enum Item {
    Operand(Tok),
    Op(Vec<u8>),
    ArrOpen,
    ArrClose,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if is_ws(c) {
                self.i += 1;
            } else if c == b'%' {
                while self.i < self.s.len() && !matches!(self.s[self.i], b'\r' | b'\n') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn literal(&mut self) -> Vec<u8> {
        // after '('
        let mut out = Vec::new();
        let mut depth = 1;
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\\' => {
                    let Some(&e) = self.s.get(self.i) else { break };
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => {
                            if self.s.get(self.i) == Some(&b'\n') {
                                self.i += 1;
                            }
                        }
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.s.get(self.i) {
                                    Some(&d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        // after '<'
        let mut out = Vec::new();
        let mut hi: Option<u8> = None;
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            if c == b'>' {
                break;
            }
            let v = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => continue,
            };
            match hi.take() {
                None => hi = Some(v),
                Some(h) => out.push(h << 4 | v),
            }
        }
        if let Some(h) = hi {
            out.push(h << 4);
        }
        out
    }

    fn word(&mut self) -> &[u8] {
        let st = self.i;
        while self.i < self.s.len() && !is_ws(self.s[self.i]) && !is_delim(self.s[self.i]) {
            self.i += 1;
        }
        &self.s[st..self.i]
    }

    /// Skip an inline image's data after `ID`: up to whitespace, `EI`, whitespace or end.
    fn skip_inline_image(&mut self) {
        self.i += 1; // the single whitespace after ID
        while self.i + 2 <= self.s.len() {
            if &self.s[self.i..self.i + 2] == b"EI"
                && self.i > 0
                && is_ws(self.s[self.i - 1])
                && self.s.get(self.i + 2).is_none_or(|&c| is_ws(c))
            {
                self.i += 2;
                return;
            }
            self.i += 1;
        }
        self.i = self.s.len();
    }

    fn next(&mut self) -> Option<Item> {
        self.skip();
        let c = *self.s.get(self.i)?;
        match c {
            b'(' => {
                self.i += 1;
                Some(Item::Operand(Tok::Str(self.literal())))
            }
            b'<' if self.s.get(self.i + 1) == Some(&b'<') => {
                // a dictionary (marked-content properties): skip it whole
                let mut depth = 0;
                while self.i < self.s.len() {
                    if self.s[self.i..].starts_with(b"<<") {
                        depth += 1;
                        self.i += 2;
                    } else if self.s[self.i..].starts_with(b">>") {
                        depth -= 1;
                        self.i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else if self.s[self.i] == b'(' {
                        self.i += 1;
                        self.literal();
                    } else {
                        self.i += 1;
                    }
                }
                Some(Item::Operand(Tok::Other))
            }
            b'<' => {
                self.i += 1;
                Some(Item::Operand(Tok::Str(self.hex())))
            }
            b'[' => {
                self.i += 1;
                Some(Item::ArrOpen)
            }
            b']' => {
                self.i += 1;
                Some(Item::ArrClose)
            }
            b'/' => {
                self.i += 1;
                let w = self.word().to_vec();
                Some(Item::Operand(Tok::Name(decode_name(&w))))
            }
            b'{' | b'}' | b')' | b'>' => {
                self.i += 1;
                Some(Item::Operand(Tok::Other))
            }
            _ => {
                let w = self.word();
                if w.is_empty() {
                    self.i += 1;
                    return Some(Item::Operand(Tok::Other));
                }
                if let Some(n) = parse_num(w) {
                    return Some(Item::Operand(Tok::Num(n)));
                }
                let w = w.to_vec();
                if w == b"ID" {
                    self.skip_inline_image();
                }
                Some(Item::Op(w))
            }
        }
    }
}

fn decode_name(w: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w.len());
    let mut i = 0;
    while i < w.len() {
        if w[i] == b'#' && i + 2 < w.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&w[i + 1..i + 3]).unwrap_or("zz"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(w[i]);
        i += 1;
    }
    out
}

fn parse_num(w: &[u8]) -> Option<f64> {
    let s = std::str::from_utf8(w).ok()?;
    let first = *w.first()?;
    if !(first.is_ascii_digit() || matches!(first, b'+' | b'-' | b'.')) {
        return None;
    }
    if let Ok(v) = s.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    // PDF reals like "--5" or "5." or "-.5": be lenient as readers are
    let t = s.trim_start_matches(['+', '-']);
    let neg = s.len() - t.len() > 0 && s.as_bytes()[s.len() - t.len() - 1] == b'-';
    let v: f64 = if t.is_empty() { 0.0 } else { t.parse().ok()? };
    Some(if neg { -v } else { v })
}

// ------------------------------------------------------------------ fonts

#[derive(Clone, Debug)]
struct Font {
    /// two-byte codes (Type0) or one-byte
    cid: bool,
    /// code lengths from a ToUnicode codespace (Type0 only), else fixed
    code_lens: Vec<(usize, u32, u32)>,
    first: u32,
    widths: Vec<f64>,
    std: Option<&'static [u16; 224]>,
    courier: bool,
    missing: f64,
    w: BTreeMap<u32, f64>,
    dw: f64,
    /// predefined UCS-2 / UTF-16 CMap: code is the Unicode value
    ucs2: bool,
    to_unicode: BTreeMap<u32, String>,
    /// width scale (Type3: FontMatrix[0] * 1000)
    scale: f64,
}

impl Font {
    fn fallback() -> Font {
        Font {
            cid: false,
            code_lens: Vec::new(),
            first: 0,
            widths: Vec::new(),
            std: Some(&std14::HELVETICA),
            courier: false,
            missing: 500.0,
            w: BTreeMap::new(),
            dw: 1000.0,
            ucs2: false,
            to_unicode: BTreeMap::new(),
            scale: 1.0,
        }
    }

    /// Split a string into codes.
    fn codes(&self, b: &[u8]) -> Vec<(u32, usize)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            let mut len = if self.cid { 2 } else { 1 };
            if !self.code_lens.is_empty() {
                // shortest codespace range that matches
                for n in 1..=4usize {
                    if i + n > b.len() {
                        break;
                    }
                    let v = b[i..i + n].iter().fold(0u32, |a, &x| a << 8 | x as u32);
                    if self.code_lens.iter().any(|&(l, lo, hi)| l == n && v >= lo && v <= hi) {
                        len = n;
                        break;
                    }
                }
            }
            let end = (i + len).min(b.len());
            let v = b[i..end].iter().fold(0u32, |a, &x| a << 8 | x as u32);
            out.push((v, end - i));
            i = end;
        }
        out
    }

    fn text(&self, c: u32) -> String {
        if let Some(t) = self.to_unicode.get(&c) {
            return t.clone();
        }
        if self.ucs2 {
            return char::from_u32(c).map_or_else(|| String::from("\u{FFFD}"), String::from);
        }
        if !self.cid {
            return String::from(winansi(c as u8));
        }
        String::from("\u{FFFD}")
    }

    fn width(&self, c: u32, text: &str) -> f64 {
        if self.cid {
            if self.ucs2 {
                // a predefined Unicode CMap: the code is not the CID, so /W
                // cannot be used (P27); half width for Latin, full for the rest
                return if c < 0x2E80 { 500.0 } else { 1000.0 };
            }
            return *self.w.get(&c).unwrap_or(&self.dw);
        }
        if c >= self.first {
            if let Some(&w) = self.widths.get((c - self.first) as usize) {
                return w * self.scale;
            }
        }
        if self.courier {
            return 600.0;
        }
        if let Some(t) = self.std {
            if (32..256).contains(&c) {
                return t[(c - 32) as usize] as f64;
            }
        }
        let _ = text;
        self.missing
    }
}

fn winansi(b: u8) -> char {
    const HI: [u16; 32] = [
        0x20AC, 0xFFFD, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0xFFFD, 0x017D, 0xFFFD,
        0xFFFD, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0xFFFD, 0x017E, 0x0178,
    ];
    match b {
        0x80..=0x9F => char::from_u32(HI[(b - 0x80) as usize] as u32).unwrap_or('\u{FFFD}'),
        _ => b as char,
    }
}

struct Ctx<'a> {
    doc: &'a Doc,
    fonts: BTreeMap<u32, Font>,
}

impl Ctx<'_> {
    fn resolve(&self, o: &Obj) -> Obj {
        self.doc.resolve(o)
    }
    fn dict(&self, o: Option<&Obj>) -> Dict {
        match o.map(|o| self.resolve(o)) {
            Some(Obj::Dict(d)) | Some(Obj::Stream(d)) => d,
            _ => Dict::new(),
        }
    }
    fn num(&self, o: Option<&Obj>) -> Option<f64> {
        o.and_then(|o| self.resolve(o).as_f64())
    }

    fn font(&mut self, fonts: &Dict, name: &[u8]) -> Font {
        let Some(o) = fonts.get(name) else { return Font::fallback() };
        let key = o.as_ref().map(|r| r.0);
        if let Some(k) = key {
            if let Some(f) = self.fonts.get(&k) {
                return f.clone();
            }
        }
        let f = self.load_font(&self.dict(Some(o)));
        if let Some(k) = key {
            self.fonts.insert(k, f.clone());
        }
        f
    }

    fn stream_of(&self, o: Option<&Obj>) -> Option<Vec<u8>> {
        let (n, _) = o?.as_ref()?;
        self.doc.stream_decoded(n).ok()
    }

    fn load_font(&self, d: &Dict) -> Font {
        let mut f = Font::fallback();
        let sub = d.get(b"Subtype").and_then(|s| s.as_name()).unwrap_or(b"").to_vec();
        let base = d.get(b"BaseFont").and_then(|s| s.as_name()).unwrap_or(b"").to_vec();
        let base = match base.iter().position(|&c| c == b'+') {
            Some(6) => base[7..].to_vec(),
            _ => base,
        };
        let has = |s: &str| base.windows(s.len()).any(|w| w.eq_ignore_ascii_case(s.as_bytes()));
        f.courier = has("Courier");
        f.std = Some(if has("Times") {
            if has("Bold") { &std14::TIMES_BOLD } else { &std14::TIMES }
        } else if has("Bold") {
            &std14::HELVETICA_BOLD
        } else {
            &std14::HELVETICA
        });
        if let Some(tu) = self.stream_of(d.get(b"ToUnicode")) {
            let (map, lens) = parse_cmap(&tu);
            f.to_unicode = map;
            f.code_lens = lens;
        }
        if sub == b"Type0" {
            f.cid = true;
            let enc = d.get(b"Encoding").map(|e| self.resolve(e));
            match &enc {
                Some(Obj::Name(n)) => {
                    let n = n.as_slice();
                    f.ucs2 = n.starts_with(b"Uni")
                        && (n.ends_with(b"UCS2-H") || n.ends_with(b"UCS2-V") || n.ends_with(b"UTF16-H") || n.ends_with(b"UTF16-V"));
                    if n.starts_with(b"KSC")
                        || n.starts_with(b"GB")
                        || n.starts_with(b"90")
                        || n.starts_with(b"B5")
                        || n.starts_with(b"ETen")
                    {
                        // mixed one/two-byte CMaps: lead bytes 0x81-0xFE
                        f.code_lens = vec![(1, 0x00, 0x80), (2, 0x8100, 0xFEFF)];
                    }
                }
                Some(Obj::Stream(_)) => {
                    if let Some(cm) = self.stream_of(d.get(b"Encoding")) {
                        let (_, lens) = parse_cmap(&cm);
                        if !lens.is_empty() {
                            f.code_lens = lens;
                        }
                    }
                }
                _ => {}
            }
            if f.code_lens.is_empty() {
                f.code_lens = vec![(2, 0, 0xFFFF)];
            }
            let desc = match d.get(b"DescendantFonts").map(|x| self.resolve(x)) {
                Some(Obj::Array(a)) => a.first().map(|x| self.dict(Some(x))).unwrap_or_default(),
                _ => Dict::new(),
            };
            f.dw = self.num(desc.get(b"DW")).unwrap_or(1000.0);
            if let Some(Obj::Array(w)) = desc.get(b"W").map(|x| self.resolve(x)) {
                let mut i = 0;
                while i < w.len() {
                    let Some(c0) = self.num(w.get(i)) else { break };
                    match w.get(i + 1).map(|x| self.resolve(x)) {
                        Some(Obj::Array(list)) => {
                            for (k, x) in list.iter().enumerate() {
                                if let Some(v) = self.num(Some(x)) {
                                    f.w.insert(c0 as u32 + k as u32, v);
                                }
                            }
                            i += 2;
                        }
                        Some(_) => {
                            let (Some(c1), Some(v)) = (self.num(w.get(i + 1)), self.num(w.get(i + 2))) else { break };
                            let (a, b) = (c0 as u32, (c1 as u32).min(c0 as u32 + 65536));
                            for c in a..=b {
                                f.w.insert(c, v);
                            }
                            i += 3;
                        }
                        None => break,
                    }
                }
            }
            return f;
        }
        f.code_lens.clear(); // simple fonts: one byte per code
        f.first = self.num(d.get(b"FirstChar")).unwrap_or(0.0).max(0.0) as u32;
        if let Some(Obj::Array(w)) = d.get(b"Widths").map(|x| self.resolve(x)) {
            f.widths = w.iter().map(|x| self.num(Some(x)).unwrap_or(0.0)).collect();
        }
        let fd = self.dict(d.get(b"FontDescriptor"));
        if let Some(m) = self.num(fd.get(b"MissingWidth")) {
            if m > 0.0 {
                f.missing = m;
            }
        }
        if sub == b"Type3" {
            if let Some(Obj::Array(fm)) = d.get(b"FontMatrix").map(|x| self.resolve(x)) {
                f.scale = self.num(fm.first()).unwrap_or(0.001) * 1000.0;
            }
        }
        f
    }
}

/// Codespace ranges of a CMap: (bytes per code, low, high).
type Codespace = Vec<(usize, u32, u32)>;

/// A CMap's code-to-text map (bfchar, bfrange) and codespace ranges.
fn parse_cmap(s: &[u8]) -> (BTreeMap<u32, String>, Codespace) {
    let mut map = BTreeMap::new();
    let mut lens = Vec::new();
    let mut lx = Lexer { s, i: 0 };
    let mut toks: Vec<Tok> = Vec::new();
    let mut arr: Vec<usize> = Vec::new();
    let utf16 = |b: &[u8]| -> String {
        let u: Vec<u16> = b.chunks(2).map(|c| if c.len() == 2 { u16::from_be_bytes([c[0], c[1]]) } else { c[0] as u16 }).collect();
        String::from_utf16_lossy(&u)
    };
    let code = |b: &[u8]| b.iter().take(4).fold(0u32, |a, &x| a << 8 | x as u32);
    let mut mode = 0u8;
    let mut n = 0usize;
    while let Some(it) = lx.next() {
        n += 1;
        if n > 2_000_000 {
            break;
        }
        match it {
            Item::Operand(t) => toks.push(t),
            Item::ArrOpen => arr.push(toks.len()),
            Item::ArrClose => {
                if let Some(p) = arr.pop() {
                    let a = toks.split_off(p.min(toks.len()));
                    toks.push(Tok::Arr(a));
                }
            }
            Item::Op(op) => {
                match op.as_slice() {
                    b"begincodespacerange" => mode = 1,
                    b"beginbfchar" => mode = 2,
                    b"beginbfrange" => mode = 3,
                    b"endcodespacerange" | b"endbfchar" | b"endbfrange" => {
                        match mode {
                            1 => {
                                for p in toks.chunks(2) {
                                    if let [Tok::Str(a), Tok::Str(b)] = p {
                                        lens.push((a.len().clamp(1, 4), code(a), code(b)));
                                    }
                                }
                            }
                            2 => {
                                for p in toks.chunks(2) {
                                    if let [Tok::Str(a), Tok::Str(b)] = p {
                                        map.insert(code(a), utf16(b));
                                    }
                                }
                            }
                            3 => {
                                for p in toks.chunks(3) {
                                    match p {
                                        [Tok::Str(a), Tok::Str(b), Tok::Str(d)] => {
                                            let (lo, hi) = (code(a), code(b));
                                            if hi < lo || hi - lo > 65536 {
                                                continue;
                                            }
                                            let base: Vec<u16> = d
                                                .chunks(2)
                                                .map(|c| if c.len() == 2 { u16::from_be_bytes([c[0], c[1]]) } else { c[0] as u16 })
                                                .collect();
                                            for (k, c) in (lo..=hi).enumerate() {
                                                let mut u = base.clone();
                                                if let Some(last) = u.last_mut() {
                                                    *last = last.wrapping_add(k as u16);
                                                }
                                                map.insert(c, String::from_utf16_lossy(&u));
                                            }
                                        }
                                        [Tok::Str(a), Tok::Str(b), Tok::Arr(list)] => {
                                            let (lo, hi) = (code(a), code(b));
                                            for (k, t) in list.iter().enumerate() {
                                                if let Tok::Str(d) = t {
                                                    if lo + (k as u32) <= hi {
                                                        map.insert(lo + k as u32, utf16(d));
                                                    }
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                        mode = 0;
                    }
                    _ => {}
                }
                toks.clear();
                arr.clear();
            }
        }
    }
    (map, lens)
}

// ------------------------------------------------------------------ interpreter

#[derive(Clone)]
struct Gs {
    ctm: M,
    ca: f64,
    normal: bool,
    clip: Option<[f64; 4]>,
    tclip: bool,
    fill: [f64; 3],
    font: Option<Font>,
    fs: f64,
    tc: f64,
    tw: f64,
    th: f64,
    tl: f64,
    rise: f64,
    tr: i64,
}

struct Rec<'a, 'b> {
    ctx: &'b mut Ctx<'a>,
    page: Page,
}

fn color(a: &[Tok], n: usize) -> Option<[f64; 3]> {
    let v: Vec<f64> = a.iter().filter_map(Tok::num).collect();
    let v = if v.len() > n { &v[v.len() - n..] } else { &v[..] };
    match v.len() {
        1 => Some([v[0]; 3]),
        3 => Some([v[0], v[1], v[2]]),
        4 => {
            let k = v[3];
            Some([1.0 - (v[0] + k).min(1.0), 1.0 - (v[1] + k).min(1.0), 1.0 - (v[2] + k).min(1.0)])
        }
        _ => None,
    }
}

impl Rec<'_, '_> {
    fn push(&mut self, op: Op) -> bool {
        if self.page.log.ops.len() >= MAX_OPS {
            self.page.truncated = true;
            return false;
        }
        self.page.log.ops.push(op);
        true
    }

    fn run(&mut self, data: &[u8], res: &Dict, ctm0: M, depth: u32) {
        let fonts = self.ctx.dict(res.get(b"Font"));
        let xobjs = self.ctx.dict(res.get(b"XObject"));
        let gstates = self.ctx.dict(res.get(b"ExtGState"));
        let mut g = Gs {
            ctm: ctm0,
            ca: 1.0,
            normal: true,
            clip: None,
            tclip: false,
            fill: [0.0; 3],
            font: None,
            fs: 0.0,
            tc: 0.0,
            tw: 0.0,
            th: 1.0,
            tl: 0.0,
            rise: 0.0,
            tr: 0,
        };
        let mut stack: Vec<Gs> = Vec::new();
        let mut tm = ID;
        let mut tlm = ID;
        let mut path: Vec<(Vec<(f64, f64)>, bool)> = Vec::new();
        let mut wpend = false;
        let mut btg: Vec<[f64; 4]> = Vec::new();
        let mut toks: Vec<Tok> = Vec::new();
        let mut arr: Vec<usize> = Vec::new();
        let mut lx = Lexer { s: data, i: 0 };
        while let Some(it) = lx.next() {
            if self.page.truncated {
                return;
            }
            let op = match it {
                Item::Operand(t) => {
                    toks.push(t);
                    continue;
                }
                Item::ArrOpen => {
                    arr.push(toks.len());
                    continue;
                }
                Item::ArrClose => {
                    if let Some(p) = arr.pop() {
                        let a = toks.split_off(p.min(toks.len()));
                        toks.push(Tok::Arr(a));
                    }
                    continue;
                }
                Item::Op(op) => op,
            };
            let a = std::mem::take(&mut toks);
            arr.clear();
            let nums: Vec<f64> = a.iter().filter_map(Tok::num).collect();
            let last = |k: usize| -> Option<&[f64]> { (nums.len() >= k).then(|| &nums[nums.len() - k..]) };
            match op.as_slice() {
                b"q" => {
                    if stack.len() < 256 {
                        stack.push(g.clone());
                    }
                }
                b"Q" => {
                    if let Some(s) = stack.pop() {
                        g = s;
                    }
                }
                b"g" => g.fill = color(&a, 1).unwrap_or(g.fill),
                b"rg" => g.fill = color(&a, 3).unwrap_or(g.fill),
                b"k" => g.fill = color(&a, 4).unwrap_or(g.fill),
                b"sc" | b"scn" => {
                    if let Some(c) = color(&a, 4) {
                        g.fill = c;
                    }
                }
                b"cs" => g.fill = [0.0; 3],
                b"W" | b"W*" => wpend = true,
                b"cm" => {
                    if let Some(m) = last(6) {
                        g.ctm = mul(&[m[0], m[1], m[2], m[3], m[4], m[5]], &g.ctm);
                    }
                }
                b"gs" => {
                    if let Some(Tok::Name(n)) = a.last() {
                        let gd = self.ctx.dict(gstates.get(n));
                        if let Some(ca) = self.ctx.num(gd.get(b"ca")) {
                            g.ca = ca;
                        }
                        if let Some(bm) = gd.get(b"BM").map(|x| self.ctx.resolve(x)) {
                            let first = match &bm {
                                Obj::Array(v) => v.first().and_then(|x| x.as_name().map(<[u8]>::to_vec)),
                                o => o.as_name().map(<[u8]>::to_vec),
                            };
                            g.normal = matches!(first.as_deref(), Some(b"Normal") | Some(b"Compatible") | None);
                        }
                        if let Some(sm) = gd.get(b"SMask") {
                            if !sm.is_name(b"None") {
                                g.ca = g.ca.min(0.5);
                            }
                        }
                    }
                }
                b"BT" => {
                    tm = ID;
                    tlm = ID;
                    btg.clear();
                }
                b"ET" => {
                    if g.tr >= 4 && !btg.is_empty() {
                        let u = btg.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |u, b| {
                            [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])]
                        });
                        g.clip = Some(isect(g.clip, u));
                        g.tclip = true;
                    }
                }
                b"Tr" => g.tr = nums.last().map_or(g.tr, |&v| v as i64),
                b"Tf" => {
                    if let (Some(Tok::Name(n)), Some(&s)) = (a.iter().rev().find(|t| matches!(t, Tok::Name(_))), nums.last()) {
                        g.font = Some(self.ctx.font(&fonts, n));
                        g.fs = s;
                    }
                }
                b"Tc" => g.tc = nums.last().copied().unwrap_or(g.tc),
                b"Tw" => g.tw = nums.last().copied().unwrap_or(g.tw),
                b"Tz" => g.th = nums.last().map_or(g.th, |v| v / 100.0),
                b"TL" => g.tl = nums.last().copied().unwrap_or(g.tl),
                b"Ts" => g.rise = nums.last().copied().unwrap_or(g.rise),
                b"Td" | b"TD" => {
                    if let Some(v) = last(2) {
                        if op == b"TD" {
                            g.tl = -v[1];
                        }
                        tlm = mul(&[1.0, 0.0, 0.0, 1.0, v[0], v[1]], &tlm);
                        tm = tlm;
                    }
                }
                b"Tm" => {
                    if let Some(m) = last(6) {
                        tlm = [m[0], m[1], m[2], m[3], m[4], m[5]];
                        tm = tlm;
                    }
                }
                b"T*" | b"'" | b"\"" => {
                    if op == b"\"" {
                        if let Some(v) = last(2) {
                            g.tw = v[0];
                            g.tc = v[1];
                        }
                    }
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -g.tl], &tlm);
                    tm = tlm;
                    if op != b"T*" {
                        if let Some(Tok::Str(s)) = a.last() {
                            self.show(s, &g, &mut tm, &mut btg);
                        }
                    }
                }
                b"Tj" => {
                    if let Some(Tok::Str(s)) = a.last() {
                        self.show(s, &g, &mut tm, &mut btg);
                    }
                }
                b"TJ" => {
                    if let Some(Tok::Arr(list)) = a.last() {
                        for t in list {
                            match t {
                                Tok::Str(s) => self.show(s, &g, &mut tm, &mut btg),
                                Tok::Num(n) => tm = mul(&[1.0, 0.0, 0.0, 1.0, -n / 1000.0 * g.fs * g.th, 0.0], &tm),
                                _ => {}
                            }
                        }
                    }
                }
                b"re" => {
                    if let Some(v) = last(4) {
                        let (x, y, w, h) = (v[0], v[1], v[2], v[3]);
                        let c = &g.ctm;
                        path.push((vec![apply(c, x, y), apply(c, x + w, y), apply(c, x + w, y + h), apply(c, x, y + h)], false));
                    }
                }
                b"m" => {
                    if let Some(v) = last(2) {
                        path.push((vec![apply(&g.ctm, v[0], v[1])], false));
                    }
                }
                b"l" => {
                    if let (Some(v), Some(p)) = (last(2), path.last_mut()) {
                        p.0.push(apply(&g.ctm, v[0], v[1]));
                    }
                }
                b"c" | b"v" | b"y" => {
                    if let (Some(v), Some(p)) = (last(2), path.last_mut()) {
                        p.0.push(apply(&g.ctm, v[0], v[1]));
                        p.1 = true;
                    }
                }
                b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" | b"S" | b"s" => {
                    let fill = !matches!(op.as_slice(), b"n" | b"S" | b"s");
                    if fill {
                        let subs: Vec<SubPath> = path
                            .iter()
                            .filter(|(q, _)| !q.is_empty())
                            .map(|(q, curved)| SubPath { pts: q.iter().map(|&(x, y)| (x as f32, y as f32)).collect(), curved: *curved })
                            .collect();
                        let neutral = g.fill.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
                            - g.fill.iter().cloned().fold(f64::INFINITY, f64::min)
                            < 0.08;
                        for f in fills_from_path(&subs, g.clip.map(bb), g.tclip, g.ca as f32, g.normal, neutral) {
                            if !self.push(Op::Fill(f)) {
                                return;
                            }
                        }
                    }
                    if wpend {
                        let pts: Vec<(f64, f64)> = path.iter().flat_map(|(q, _)| q.iter().copied()).collect();
                        if !pts.is_empty() {
                            g.clip = Some(isect(g.clip, bbox_of(&pts)));
                        }
                    }
                    path.clear();
                    wpend = false;
                }
                b"Do" if depth < MAX_DEPTH => {
                    let Some(Tok::Name(n)) = a.last() else { continue };
                    let Some(r) = xobjs.get(n) else { continue };
                    let Some((num, _)) = r.as_ref() else { continue };
                    let Some(Obj::Stream(xd)) = self.ctx.doc.get(num).cloned() else { continue };
                    let st = xd.get(b"Subtype").and_then(|s| s.as_name()).unwrap_or(b"");
                    if st == b"Form" {
                        let m = match xd.get(b"Matrix").map(|x| self.ctx.resolve(x)) {
                            Some(Obj::Array(v)) if v.len() == 6 => {
                                let f: Vec<f64> = v.iter().map(|x| self.ctx.num(Some(x)).unwrap_or(0.0)).collect();
                                [f[0], f[1], f[2], f[3], f[4], f[5]]
                            }
                            _ => ID,
                        };
                        let fres = if xd.get(b"Resources").is_some() { self.ctx.dict(xd.get(b"Resources")) } else { res.clone() };
                        if let Ok(body) = self.ctx.doc.stream_decoded(num) {
                            // the form inherits the graphics state; its clip and
                            // glyph clip go on as they are
                            self.run_form(&body, &fres, mul(&m, &g.ctm), depth + 1, &g);
                        }
                    } else if st == b"Image" {
                        let c = &g.ctm;
                        let b = bbox_of(&[apply(c, 0.0, 0.0), apply(c, 1.0, 0.0), apply(c, 0.0, 1.0), apply(c, 1.0, 1.0)]);
                        let w = self.ctx.num(xd.get(b"Width")).unwrap_or(0.0) as u32;
                        let h = self.ctx.num(xd.get(b"Height")).unwrap_or(0.0) as u32;
                        if !self.page.images.contains(&num) {
                            self.page.images.push(num);
                        }
                        if !self.push(Op::Image(ImageOp { bbox: bb(b), id: num, w, h })) {
                            return;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// A form XObject: the same interpreter with the caller's state.
    fn run_form(&mut self, data: &[u8], res: &Dict, ctm: M, depth: u32, outer: &Gs) {
        // run() starts from a fresh state; carry the clip and opacity in
        let before = self.page.log.ops.len();
        self.run(data, res, ctm, depth);
        // fills recorded inside the form are cut to the outer clip too
        if let Some(c) = outer.clip {
            for op in &mut self.page.log.ops[before..] {
                if let Op::Fill(f) = op {
                    f.bbox = BBox::new(
                        f.bbox.x0.max(c[0] as f32),
                        f.bbox.y0.max(c[1] as f32),
                        f.bbox.x1.min(c[2] as f32),
                        f.bbox.y1.min(c[3] as f32),
                    );
                }
            }
        }
        if outer.tclip {
            // painted inside a glyph clip: nothing in the form is a cover
            let ops = &mut self.page.log.ops;
            let mut k = before;
            while k < ops.len() {
                if matches!(ops[k], Op::Fill(_)) {
                    ops.remove(k);
                } else {
                    k += 1;
                }
            }
        }
    }

    fn show(&mut self, s: &[u8], g: &Gs, tm: &mut M, btg: &mut Vec<[f64; 4]>) {
        let Some(font) = &g.font else { return };
        for (c, len) in font.codes(s) {
            let ch = font.text(c);
            let w = font.width(c, &ch) / 1000.0;
            let trm = mul(&[g.fs * g.th, 0.0, 0.0, g.fs, 0.0, g.rise], &mul(tm, &g.ctm));
            let space = len == 1 && c == 32;
            let adv = (w * g.fs + g.tc + if space { g.tw } else { 0.0 }) * g.th;
            if !ch.trim().is_empty() {
                let cs = [(0.0, -0.2), (w, -0.2), (0.0, 0.8), (w, 0.8)]
                    .map(|(u, v)| (trm[4] + u * trm[0] + v * trm[2], trm[5] + u * trm[1] + v * trm[3]));
                let b = bbox_of(&cs);
                btg.push(b);
                if g.tr != 7 {
                    let mode = if g.tr == 3 { GlyphMode::Invisible } else { GlyphMode::Visible };
                    let i = self.page.log.ops.len();
                    if !self.push(Op::Glyph(Glyph { bbox: bb(b), mode })) {
                        return;
                    }
                    self.page.text.insert(i, ch);
                }
            }
            *tm = mul(&[1.0, 0.0, 0.0, 1.0, adv, 0.0], tm);
        }
    }
}

/// Records every page of `doc`.
pub fn record(doc: &Doc) -> Vec<Page> {
    let mut ctx = Ctx { doc, fonts: BTreeMap::new() };
    let mut out = Vec::with_capacity(doc.page_count());
    for i in 0..doc.page_count() {
        let pd = doc.page_dict(i);
        let res = ctx.dict(pd.get(b"Resources"));
        let info = doc.page_info(i);
        let data = doc.page_contents(i).unwrap_or_default();
        let mut r = Rec { ctx: &mut ctx, page: Page { media: info.media_box, ..Page::default() } };
        r.run(&data, &res, ID, 0);
        out.push(r.page);
    }
    out
}

/// The annotations of page `i` maskcheck looks at.
pub fn annots(doc: &Doc, i: usize) -> Vec<maskcheck::Annot> {
    use maskcheck::{Annot, AnnotKind};
    let pd = doc.page_dict(i);
    let list = match pd.get(b"Annots").map(|x| doc.resolve(x)) {
        Some(Obj::Array(a)) => a,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for a in list.iter().take(10_000) {
        let d = match doc.resolve(a) {
            Obj::Dict(d) => d,
            _ => continue,
        };
        let subtype = match d.get(b"Subtype").and_then(|s| s.as_name()) {
            Some(b"Square") => AnnotKind::Square,
            Some(b"Polygon") => AnnotKind::Polygon,
            Some(b"Redact") => AnnotKind::Redact,
            Some(b"Highlight") => AnnotKind::Highlight,
            _ => AnnotKind::Other,
        };
        let nums = |o: Option<&Obj>| -> Vec<f64> {
            match o.map(|x| doc.resolve(x)) {
                Some(Obj::Array(v)) => v.iter().filter_map(|x| doc.resolve(x).as_f64()).collect(),
                _ => Vec::new(),
            }
        };
        let r = nums(d.get(b"Rect"));
        if r.len() != 4 {
            continue;
        }
        let ic = nums(d.get(b"IC"));
        let interior = match ic.len() {
            1 => Some([ic[0] as f32; 3]),
            3 => Some([ic[0] as f32, ic[1] as f32, ic[2] as f32]),
            4 => Some([0, 1, 2].map(|k| 1.0 - (ic[k] + ic[3]).min(1.0) as f32)),
            _ => None,
        };
        let ca = d.get(b"CA").and_then(|x| doc.resolve(x).as_f64()).unwrap_or(1.0) as f32;
        out.push(Annot { subtype, rect: BBox::new(r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32), interior, ca });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexer_strings_and_inline_images() {
        let s = b"BT (a\\)b\\050\\\n c) Tj <48 65 6C6C6F> Tj ET BI /W 2 /H 1 ID \xff\x00EIx EI Q";
        let mut lx = Lexer { s, i: 0 };
        let mut v = Vec::new();
        while let Some(it) = lx.next() {
            v.push(match it {
                Item::Operand(Tok::Str(s)) => String::from_utf8_lossy(&s).into_owned(),
                Item::Op(o) => String::from_utf8_lossy(&o).into_owned(),
                _ => String::from("."),
            });
        }
        assert_eq!(v, ["BT", "a)b( c", "Tj", "Hello", "Tj", "ET", "BI", ".", ".", ".", ".", "ID", "Q"]);
    }

    #[test]
    fn cmap_bfchar_bfrange_codespace() {
        let cm = b"1 begincodespacerange <0000> <FFFF> endcodespacerange
2 beginbfchar <0003> <0020> <0024> <AC00> endbfchar
2 beginbfrange <0010> <0012> <0041> <0020> <0021> [<0031> <D83DDE00>] endbfrange";
        let (m, l) = parse_cmap(cm);
        assert_eq!(l, vec![(2, 0, 0xFFFF)]);
        assert_eq!(m[&3], " ");
        assert_eq!(m[&0x24], "가");
        assert_eq!(m[&0x12], "C");
        assert_eq!(m[&0x21], "\u{1F600}");
    }
}
