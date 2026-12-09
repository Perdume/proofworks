//! Pictures of a page: which image XObjects it uses (through its resources
//! and the form XObjects in them) and the size each is drawn at (following
//! only `q`, `Q`, `cm` and `Do` in the content streams).

use crate::doc::Doc;
use crate::obj::{Dict, Obj};
use crate::parse::{Lexer, Tok, is_regular, is_ws};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

/// One place a picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Page index (0-based).
    pub page: usize,
    /// Drawn width in points (the length of the picture's top edge on the page).
    pub width: f64,
    /// Drawn height in points.
    pub height: f64,
}

/// An image XObject.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    /// Object number (pass it to [`Doc::stream_raw`], [`Doc::stream_decoded`]
    /// and [`Doc::assemble_with_replacements`]).
    pub obj: u32,
    /// Generation.
    pub generation: u16,
    /// `/Width` in pixels.
    pub width: u32,
    /// `/Height` in pixels.
    pub height: u32,
    /// `/BitsPerComponent` (1 for an image mask, 0 when absent, as JPX allows).
    pub bpc: u8,
    /// `/ColorSpace`, resolved one level (`Null` for an image mask or JPX
    /// without one).
    pub color_space: Obj,
    /// Filter names in order, such as `DCTDecode`.
    pub filters: Vec<Vec<u8>>,
    /// `/DecodeParms` for each filter, resolved (`Null` where none).
    pub decode_parms: Vec<Obj>,
    /// The `/SMask` image's object number (soft mask, the alpha channel).
    pub smask: Option<u32>,
    /// `/ImageMask true`: a stencil mask painted in the current colour.
    pub image_mask: bool,
    /// Length of the stored (still encoded) data in bytes.
    pub length: usize,
    /// Pages whose resources reach it, ascending.
    pub pages: Vec<usize>,
    /// Where it is drawn. Empty when the content could not be followed (it
    /// may still be used, say as a pattern; the app then uses the pixel size).
    pub placed: Vec<Placed>,
}

type M = [f64; 6];
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m × n` (PDF row-vector convention: `cm` sets CTM = m × CTM).
fn mul(m: &M, n: &M) -> M {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

/// Square root without `std` (Newton's method from a power-of-two guess).
pub(crate) fn sqrt(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 || !x.is_finite() {
        return if x == f64::INFINITY { x } else { 0.0 };
    }
    let mut g = f64::from_bits(((x.to_bits() >> 1) + (1023u64 << 51)) & 0x7fff_ffff_ffff_ffff);
    for _ in 0..8 {
        g = 0.5 * (g + x / g);
    }
    g
}

fn matrix(o: Option<&Obj>, doc: &Doc) -> M {
    let Some(a) = o.map(|x| doc.res(x)).and_then(Obj::as_array) else {
        return ID;
    };
    if a.len() != 6 {
        return ID;
    }
    let mut m = ID;
    for (k, x) in a.iter().enumerate() {
        match doc.res(x).as_f64() {
            Some(v) => m[k] = v,
            None => return ID,
        }
    }
    m
}

/// Most form XObjects followed per page (each `Do` of a form counts).
const MAX_FORM_CALLS: usize = 4096;
/// Deepest nesting of form XObjects followed.
const MAX_FORM_DEPTH: usize = 12;

struct Walk<'a> {
    doc: &'a Doc,
    forms: Vec<u32>,
    calls: usize,
    found: Vec<(u32, M)>,
}

impl Walk<'_> {
    fn xobject(&self, res: Option<&Dict>, name: &[u8]) -> Option<u32> {
        let x = self.doc.res(res?.get(b"XObject")?).as_dict()?;
        x.get(name)?.as_ref().map(|r| r.0)
    }

    fn run(&mut self, content: &[u8], res: Option<&Dict>, ctm: M) {
        let mut lx = Lexer::new(content, 0);
        let mut ops: Vec<Obj> = Vec::new();
        let mut stack: Vec<M> = Vec::new();
        let mut ctm = ctm;
        loop {
            match lx.token(false, 0) {
                None => break,
                Some(Err(())) => ops.clear(),
                Some(Ok(Tok::Obj(o))) => {
                    if ops.len() < 64 {
                        ops.push(o);
                    }
                }
                Some(Ok(Tok::Kw(k))) => {
                    match k {
                        b"q" => {
                            if stack.len() < 1024 {
                                stack.push(ctm);
                            }
                        }
                        b"Q" => {
                            if let Some(m) = stack.pop() {
                                ctm = m;
                            }
                        }
                        b"cm" if ops.len() >= 6 => {
                            let v: Vec<f64> = ops[ops.len() - 6..]
                                .iter()
                                .filter_map(Obj::as_f64)
                                .collect();
                            if v.len() == 6 {
                                ctm = mul(&[v[0], v[1], v[2], v[3], v[4], v[5]], &ctm);
                            }
                        }
                        b"Do" => {
                            if let Some(Obj::Name(n)) = ops.last() {
                                if let Some(num) = self.xobject(res, n) {
                                    self.draw(num, ctm, res);
                                }
                            }
                        }
                        b"BI" => skip_inline(&mut lx),
                        _ => {}
                    }
                    ops.clear();
                }
            }
        }
    }

    fn draw(&mut self, num: u32, ctm: M, parent_res: Option<&Dict>) {
        let doc = self.doc;
        let Some(Obj::Stream(d)) = doc.get(num) else {
            return;
        };
        match d.get(b"Subtype").map(|s| doc.res(s)) {
            Some(s) if s.is_name(b"Image") => self.found.push((num, ctm)),
            Some(s) if s.is_name(b"Form") => {
                if self.forms.len() >= MAX_FORM_DEPTH
                    || self.forms.contains(&num)
                    || self.calls >= MAX_FORM_CALLS
                {
                    return;
                }
                self.calls += 1;
                let Ok(content) = doc.stream_decoded(num) else {
                    return;
                };
                let m = mul(&matrix(d.get(b"Matrix"), doc), &ctm);
                let own = d
                    .get(b"Resources")
                    .map(|r| doc.res(r))
                    .and_then(Obj::as_dict);
                self.forms.push(num);
                self.run(&content, own.or(parent_res), m);
                self.forms.pop();
            }
            _ => {}
        }
    }
}

/// After `BI`: skip the inline image's dictionary and data, through `EI`.
fn skip_inline(lx: &mut Lexer) {
    loop {
        match lx.token(false, 0) {
            None => return,
            Some(Ok(Tok::Kw(b"ID"))) => break,
            _ => {}
        }
    }
    let s = lx.s;
    let mut i = lx.i + 1;
    while i + 2 <= s.len() {
        if &s[i..i + 2] == b"EI" && is_ws(s[i - 1]) && s.get(i + 2).is_none_or(|&c| !is_regular(c))
        {
            lx.i = i + 2;
            return;
        }
        i += 1;
    }
    lx.i = s.len();
}

impl Doc {
    /// Facts of image XObject `num` (`None` when it is not one). `pages` and
    /// `placed` are left empty; [`Doc::images`] fills them.
    pub fn image_info(&self, num: u32) -> Option<ImageInfo> {
        let Some(Obj::Stream(d)) = self.get(num) else {
            return None;
        };
        if !d
            .get(b"Subtype")
            .is_some_and(|s| self.res(s).is_name(b"Image"))
        {
            return None;
        }
        let int = |k: &[u8]| d.get(k).map(|v| self.res(v)).and_then(Obj::as_int);
        let image_mask = matches!(
            d.get(b"ImageMask").map(|v| self.res(v)),
            Some(Obj::Bool(true))
        );
        let filters = self.stream_filters(num);
        let parms = d.get(b"DecodeParms").map(|p| self.resolve(p));
        let decode_parms = (0..filters.len())
            .map(|i| match &parms {
                Some(Obj::Array(a)) => a.get(i).map(|x| self.resolve(x)).unwrap_or(Obj::Null),
                Some(p @ Obj::Dict(_)) if i == 0 => p.clone(),
                _ => Obj::Null,
            })
            .collect();
        Some(ImageInfo {
            obj: num,
            generation: self.objs.get(&num).map_or(0, |s| s.generation),
            width: int(b"Width").unwrap_or(0).clamp(0, u32::MAX as i64) as u32,
            height: int(b"Height").unwrap_or(0).clamp(0, u32::MAX as i64) as u32,
            bpc: if image_mask {
                1
            } else {
                int(b"BitsPerComponent").unwrap_or(0).clamp(0, 255) as u8
            },
            color_space: d
                .get(b"ColorSpace")
                .map(|c| self.resolve(c))
                .unwrap_or(Obj::Null),
            filters,
            decode_parms,
            smask: d.get(b"SMask").and_then(Obj::as_ref).map(|r| r.0),
            image_mask,
            length: self.stream_raw(num).map_or(0, <[u8]>::len),
            pages: Vec::new(),
            placed: Vec::new(),
        })
    }

    /// Every image XObject the pages use, in the order first met (page by
    /// page, resources in file order), with the pages that use it and the
    /// size it is drawn at. Inline images are not listed (they live inside
    /// the content stream).
    pub fn images(&self) -> Vec<ImageInfo> {
        let mut order: Vec<u32> = Vec::new();
        let mut info: BTreeMap<u32, ImageInfo> = BTreeMap::new();
        for p in 0..self.page_count() {
            let res = self.page_entry(p, b"Resources").and_then(Obj::as_dict);
            // what the resources reach
            let mut seen_forms = BTreeSet::new();
            let mut todo: Vec<(&Dict, usize)> = res.into_iter().map(|r| (r, 0)).collect();
            while let Some((r, depth)) = todo.pop() {
                let Some(x) = r
                    .get(b"XObject")
                    .map(|x| self.res(x))
                    .and_then(Obj::as_dict)
                else {
                    continue;
                };
                for (_, v) in x.iter() {
                    let Some((n, _)) = v.as_ref() else { continue };
                    if let Some(ii) = info.get_mut(&n) {
                        if ii.pages.last() != Some(&p) {
                            ii.pages.push(p);
                        }
                        continue;
                    }
                    if let Some(mut ii) = self.image_info(n) {
                        ii.pages.push(p);
                        order.push(n);
                        info.insert(n, ii);
                        continue;
                    }
                    if let Some(Obj::Stream(fd)) = self.get(n) {
                        if depth < MAX_FORM_DEPTH && seen_forms.insert(n) {
                            if let Some(fr) = fd
                                .get(b"Resources")
                                .map(|r| self.res(r))
                                .and_then(Obj::as_dict)
                            {
                                todo.push((fr, depth + 1));
                            }
                        }
                    }
                }
            }
            // where they are drawn
            let Ok(content) = self.page_contents(p) else {
                continue;
            };
            let mut w = Walk {
                doc: self,
                forms: Vec::new(),
                calls: 0,
                found: Vec::new(),
            };
            w.run(&content, res, ID);
            for (n, m) in w.found {
                if let alloc::collections::btree_map::Entry::Vacant(e) = info.entry(n) {
                    if let Some(ii) = self.image_info(n) {
                        order.push(n);
                        e.insert(ii);
                    }
                }
                if let Some(ii) = info.get_mut(&n) {
                    if !ii.pages.contains(&p) {
                        ii.pages.push(p);
                        ii.pages.sort_unstable();
                    }
                    ii.placed.push(Placed {
                        page: p,
                        width: sqrt(m[0] * m[0] + m[1] * m[1]),
                        height: sqrt(m[2] * m[2] + m[3] * m[3]),
                    });
                }
            }
        }
        order.into_iter().filter_map(|n| info.remove(&n)).collect()
    }
}
