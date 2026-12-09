//! The paint-log JSON the CLI and the WASM bundle take, read by hand (no
//! dependencies). Shape (README has the full description):
//!
//! ```text
//! {"pages":[{"area":501156,               (or "w" and "h": the page size in points)
//!            "ops":[{"op":"glyph","bbox":[x0,y0,x1,y1],"invisible":false},
//!                   {"op":"fill","bbox":[...],"alpha":1,"normal":true,"neutral":true,"rect":true},
//!                   {"op":"path","subpaths":[{"pts":[[x,y],...],"curved":false}],
//!                    "clip":[...]|null,"text_clip":false,"alpha":1,"normal":true,"neutral":true},
//!                   {"op":"image","bbox":[...],"id":0,"w":856,"h":540}],
//!            "annots":[{"subtype":"Square","rect":[...],"interior":[0,0,0],"ca":1}]}],
//!  "images":[{"id":0,"w":856,"h":540,"tiles":[{"x":0,"y":0,"w":856,"h":540,"px":"<base64 grey>"}]}]}
//! ```

use crate::image::{GrayBuf, Rect};
use crate::pdf::{
    Annot, AnnotKind, BBox, Glyph, GlyphMode, ImageId, ImageOp, Op, PaintLog, SubPath,
    fills_from_path,
};
use alloc::string::String;
use alloc::vec::Vec;

/// Why a paint-log JSON was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// Byte offset (syntax errors) or 0.
    pub at: usize,
    /// What is wrong, in English.
    pub msg: &'static str,
}

/// One page of a paint-log JSON.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintPage {
    /// Page area in square points.
    pub area: f32,
    /// The paint log (paths already turned into fills).
    pub log: PaintLog,
    /// The annotations.
    pub annots: Vec<Annot>,
}

/// Image pixels as tiles: the regions of each image the caller decoded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TileImages {
    tiles: Vec<(ImageId, Rect, Vec<u8>)>,
}

impl TileImages {
    /// The pixels of `r` in image `id`, if one tile holds all of it.
    pub fn region(&self, id: ImageId, r: Rect) -> Option<GrayBuf> {
        let (_, t, px) = self.tiles.iter().find(|(i, t, _)| {
            *i == id
                && t.x <= r.x
                && t.y <= r.y
                && t.x as u64 + t.w as u64 >= r.x as u64 + r.w as u64
                && t.y as u64 + t.h as u64 >= r.y as u64 + r.h as u64
        })?;
        let (w, h) = (r.w as usize, r.h as usize);
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let row = (r.y - t.y) as usize + y;
            let s = row * t.w as usize + (r.x - t.x) as usize;
            out.extend_from_slice(&px[s..s + w]);
        }
        Some(GrayBuf { w, h, px: out })
    }
}

/// A whole paint-log JSON.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintDoc {
    /// The pages, first first.
    pub pages: Vec<PaintPage>,
    /// The image pixels the file carries.
    pub images: TileImages,
}

/// Reads a paint-log JSON (a whole document `{"pages":[...]}` or one page).
pub fn paint_doc_from_json(s: &str) -> Result<PaintDoc, JsonError> {
    let v = Parser {
        s: s.as_bytes(),
        i: 0,
        depth: 0,
    }
    .document()?;
    let bad = |msg: &'static str| JsonError { at: 0, msg };
    let mut doc = PaintDoc::default();
    let pages: Vec<&V> = match v.get("pages") {
        Some(V::Arr(p)) => p.iter().collect(),
        Some(_) => return Err(bad("\"pages\" is not an array")),
        None if v.get("ops").is_some() => alloc::vec![&v],
        None => return Err(bad("no \"pages\" (or \"ops\" for one page)")),
    };
    for p in pages {
        doc.pages.push(page(p)?);
    }
    if let Some(imgs) = v.get("images") {
        let V::Arr(imgs) = imgs else {
            return Err(bad("\"images\" is not an array"));
        };
        for im in imgs {
            let id = num(im.get("id")).ok_or(bad("an image without a number \"id\""))? as ImageId;
            if let Some(V::Arr(ts)) = im.get("tiles") {
                for t in ts {
                    let g = |k: &str| {
                        num(t.get(k))
                            .filter(|v| *v >= 0.0 && *v <= u32::MAX as f64)
                            .map(|v| v as u32)
                    };
                    let r = Rect::new(
                        g("x").ok_or(bad("tile x"))?,
                        g("y").ok_or(bad("tile y"))?,
                        g("w").ok_or(bad("tile w"))?,
                        g("h").ok_or(bad("tile h"))?,
                    );
                    let Some(V::Str(b64)) = t.get("px") else {
                        return Err(bad("a tile without \"px\""));
                    };
                    let px = base64(b64).ok_or(bad("tile \"px\" is not base64"))?;
                    if px.len() as u64 != r.w as u64 * r.h as u64 {
                        return Err(bad("tile \"px\" is not w*h bytes"));
                    }
                    doc.images.tiles.push((id, r, px));
                }
            }
        }
    }
    Ok(doc)
}

fn page(p: &V) -> Result<PaintPage, JsonError> {
    let bad = |msg: &'static str| JsonError { at: 0, msg };
    let area = match (num(p.get("area")), num(p.get("w")), num(p.get("h"))) {
        (Some(a), _, _) => a,
        (None, Some(w), Some(h)) => w * h,
        _ => return Err(bad("a page without \"area\" (or \"w\" and \"h\")")),
    } as f32;
    let mut log = PaintLog::default();
    let Some(V::Arr(ops)) = p.get("ops") else {
        return Err(bad("a page without an \"ops\" array"));
    };
    for o in ops {
        let Some(V::Str(kind)) = o.get("op") else {
            return Err(bad("an op without \"op\""));
        };
        match kind.as_str() {
            "glyph" => log.ops.push(Op::Glyph(Glyph {
                bbox: bbox(o.get("bbox")).ok_or(bad("glyph bbox"))?,
                mode: if boolean(o.get("invisible")).unwrap_or(false) {
                    GlyphMode::Invisible
                } else {
                    GlyphMode::Visible
                },
            })),
            "fill" => log.ops.push(Op::Fill(crate::pdf::Fill {
                bbox: bbox(o.get("bbox")).ok_or(bad("fill bbox"))?,
                alpha: num(o.get("alpha")).unwrap_or(1.0) as f32,
                normal_blend: boolean(o.get("normal")).unwrap_or(true),
                neutral: boolean(o.get("neutral")).unwrap_or(false),
                rect: boolean(o.get("rect")).unwrap_or(false),
            })),
            "path" => {
                let Some(V::Arr(sps)) = o.get("subpaths") else {
                    return Err(bad("path without \"subpaths\""));
                };
                let mut subs = Vec::new();
                for sp in sps {
                    let Some(V::Arr(pts)) = sp.get("pts") else {
                        return Err(bad("subpath without \"pts\""));
                    };
                    let mut v = Vec::with_capacity(pts.len());
                    for q in pts {
                        let V::Arr(xy) = q else {
                            return Err(bad("a point is not [x, y]"));
                        };
                        match (
                            xy.first().and_then(|x| num(Some(x))),
                            xy.get(1).and_then(|y| num(Some(y))),
                        ) {
                            (Some(x), Some(y)) if xy.len() == 2 => v.push((x as f32, y as f32)),
                            _ => return Err(bad("a point is not [x, y]")),
                        }
                    }
                    subs.push(SubPath {
                        pts: v,
                        curved: boolean(sp.get("curved")).unwrap_or(false),
                    });
                }
                let clip = match o.get("clip") {
                    None | Some(V::Null) => None,
                    c => Some(bbox(c).ok_or(bad("path clip"))?),
                };
                for f in fills_from_path(
                    &subs,
                    clip,
                    boolean(o.get("text_clip")).unwrap_or(false),
                    num(o.get("alpha")).unwrap_or(1.0) as f32,
                    boolean(o.get("normal")).unwrap_or(true),
                    boolean(o.get("neutral")).unwrap_or(false),
                ) {
                    log.ops.push(Op::Fill(f));
                }
            }
            "image" => {
                let u = |k: &str| {
                    num(o.get(k))
                        .filter(|v| *v >= 0.0 && *v <= u32::MAX as f64)
                        .map(|v| v as u32)
                };
                log.ops.push(Op::Image(ImageOp {
                    bbox: bbox(o.get("bbox")).ok_or(bad("image bbox"))?,
                    id: u("id").ok_or(bad("image id"))?,
                    w: u("w").ok_or(bad("image w"))?,
                    h: u("h").ok_or(bad("image h"))?,
                }));
            }
            _ => return Err(bad("unknown \"op\" (glyph, fill, path, image)")),
        }
    }
    let mut annots = Vec::new();
    if let Some(V::Arr(an)) = p.get("annots") {
        for a in an {
            let subtype = match a.get("subtype") {
                Some(V::Str(s)) => match s.trim_start_matches('/') {
                    "Square" => AnnotKind::Square,
                    "Polygon" => AnnotKind::Polygon,
                    "Redact" => AnnotKind::Redact,
                    "Highlight" => AnnotKind::Highlight,
                    _ => AnnotKind::Other,
                },
                _ => AnnotKind::Other,
            };
            let interior = match a.get("interior") {
                Some(V::Arr(c)) => {
                    let c: Vec<f32> = c
                        .iter()
                        .filter_map(|x| num(Some(x)))
                        .map(|x| x as f32)
                        .collect();
                    match c.len() {
                        1 => Some([c[0]; 3]),
                        3 => Some([c[0], c[1], c[2]]),
                        4 => Some([0, 1, 2].map(|i| 1.0 - (c[i] + c[3]).min(1.0))),
                        _ => None,
                    }
                }
                _ => None,
            };
            annots.push(Annot {
                subtype,
                rect: bbox(a.get("rect")).ok_or(bad("annotation rect"))?,
                interior,
                ca: num(a.get("ca")).unwrap_or(1.0) as f32,
            });
        }
    }
    Ok(PaintPage { area, log, annots })
}

fn num(v: Option<&V>) -> Option<f64> {
    match v {
        Some(V::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn boolean(v: Option<&V>) -> Option<bool> {
    match v {
        Some(V::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn bbox(v: Option<&V>) -> Option<BBox> {
    let Some(V::Arr(a)) = v else { return None };
    if a.len() != 4 {
        return None;
    }
    let n: Vec<f32> = a
        .iter()
        .filter_map(|x| num(Some(x)))
        .map(|x| x as f32)
        .collect();
    (n.len() == 4).then(|| BBox::new(n[0], n[1], n[2], n[3]))
}

fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut pad = false;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad = true;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        if pad {
            return None;
        }
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A JSON value.
#[derive(Debug)]
enum V {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<V>),
    Obj(Vec<(String, V)>),
}

impl V {
    fn get(&self, k: &str) -> Option<&V> {
        match self {
            V::Obj(m) => m.iter().find(|(kk, _)| kk == k).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn err<T>(&self, msg: &'static str) -> Result<T, JsonError> {
        Err(JsonError { at: self.i, msg })
    }

    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn document(mut self) -> Result<V, JsonError> {
        if self.s.starts_with(b"\xef\xbb\xbf") {
            self.i = 3;
        }
        let v = self.value()?;
        self.ws();
        if self.i != self.s.len() {
            return self.err("text after the JSON value");
        }
        Ok(v)
    }

    fn value(&mut self) -> Result<V, JsonError> {
        self.ws();
        let Some(&c) = self.s.get(self.i) else {
            return self.err("unexpected end of JSON");
        };
        match c {
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth > 64 {
                    return self.err("JSON nested deeper than 64");
                }
                let v = if c == b'{' {
                    self.object()
                } else {
                    self.array()
                };
                self.depth -= 1;
                v
            }
            b'"' => Ok(V::Str(self.string()?)),
            b't' => self.lit(b"true", V::Bool(true)),
            b'f' => self.lit(b"false", V::Bool(false)),
            b'n' => self.lit(b"null", V::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => self.err("unexpected character"),
        }
    }

    fn lit(&mut self, w: &[u8], v: V) -> Result<V, JsonError> {
        if self.s[self.i..].starts_with(w) {
            self.i += w.len();
            Ok(v)
        } else {
            self.err("bad literal")
        }
    }

    fn number(&mut self) -> Result<V, JsonError> {
        let st = self.i;
        if self.s[self.i] == b'-' {
            self.i += 1;
        }
        let digits = |p: &mut Self| {
            let s = p.i;
            while p.i < p.s.len() && p.s[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i > s
        };
        if !digits(self) {
            return self.err("bad number");
        }
        if self.s.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !digits(self) {
                return self.err("bad number");
            }
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !digits(self) {
                return self.err("bad number");
            }
        }
        let t = core::str::from_utf8(&self.s[st..self.i]).map_err(|_| JsonError {
            at: st,
            msg: "bad number",
        })?;
        t.parse::<f64>().map(V::Num).map_err(|_| JsonError {
            at: st,
            msg: "bad number",
        })
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let Some(h) = self.s.get(self.i..self.i + 4) else {
            return self.err("bad \\u escape");
        };
        let mut v = 0u32;
        for &c in h {
            let d = (c as char).to_digit(16);
            match d {
                Some(d) => v = v * 16 + d,
                None => return self.err("bad \\u escape"),
            }
        }
        self.i += 4;
        Ok(v)
    }

    fn string(&mut self) -> Result<String, JsonError> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let st = self.i;
            while self.i < self.s.len()
                && self.s[self.i] != b'"'
                && self.s[self.i] != b'\\'
                && self.s[self.i] >= 0x20
            {
                self.i += 1;
            }
            let chunk = core::str::from_utf8(&self.s[st..self.i]).map_err(|_| JsonError {
                at: st,
                msg: "string is not UTF-8",
            })?;
            out.push_str(chunk);
            match self.s.get(self.i) {
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let Some(&e) = self.s.get(self.i) else {
                        return self.err("unexpected end of JSON");
                    };
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut c = self.hex4()?;
                            if (0xD800..0xDC00).contains(&c) && self.s[self.i..].starts_with(b"\\u")
                            {
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return self.err("bad surrogate pair");
                                }
                                c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            out.push(char::from_u32(c).unwrap_or('\u{fffd}'));
                        }
                        _ => return self.err("bad escape"),
                    }
                }
                Some(_) => return self.err("control character in string"),
                None => return self.err("unterminated string"),
            }
        }
    }

    fn array(&mut self) -> Result<V, JsonError> {
        self.i += 1;
        let mut v = Vec::new();
        self.ws();
        if self.s.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(V::Arr(v));
        }
        loop {
            v.push(self.value()?);
            self.ws();
            match self.s.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(V::Arr(v));
                }
                _ => return self.err("expected , or ]"),
            }
        }
    }

    fn object(&mut self) -> Result<V, JsonError> {
        self.i += 1;
        let mut m = Vec::new();
        self.ws();
        if self.s.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(V::Obj(m));
        }
        loop {
            self.ws();
            if self.s.get(self.i) != Some(&b'"') {
                return self.err("expected a key");
            }
            let k = self.string()?;
            self.ws();
            if self.s.get(self.i) != Some(&b':') {
                return self.err("expected :");
            }
            self.i += 1;
            let v = self.value()?;
            m.push((k, v));
            self.ws();
            match self.s.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(V::Obj(m));
                }
                _ => return self.err("expected , or }"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round() {
        assert_eq!(base64("AAEC/w==").unwrap(), [0, 1, 2, 255]);
        assert_eq!(base64("").unwrap(), []);
        assert!(base64("A*").is_none());
    }

    #[test]
    fn errors_not_panics() {
        for s in [
            "",
            "{",
            "[1,",
            "{\"pages\":3}",
            "{\"ops\":[{\"op\":\"x\"}],\"area\":1}",
            "\"\\ud800\\u0041\"",
            "[[[[[[[[[[",
        ] {
            assert!(paint_doc_from_json(s).is_err(), "{s}");
        }
        let deep = "[".repeat(200);
        assert!(paint_doc_from_json(&deep).is_err());
    }
}
