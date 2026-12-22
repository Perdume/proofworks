//! The content stream interpreter: graphics and text state, text showing,
//! paths, form XObjects, and the optional paint log.

use crate::cmap::Chars;
use crate::font::Font;
use crate::lex::{Lexer, Tok};
use crate::math::hypot;
use crate::{BBox, Glyph, GlyphMode, Options, PageInput, PageText, PaintOp, Resources, Seg};
use alloc::borrow::Cow;
use alloc::vec::Vec;

type M = [f64; 6];
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const INF: [f64; 4] = [-1e9, -1e9, 1e9, 1e9];

#[inline]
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

#[inline]
fn apply(m: &M, x: f64, y: f64) -> (f64, f64) {
    (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
}

fn isect(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

fn bbox_pts<'a>(it: impl Iterator<Item = &'a (f64, f64)>) -> Option<[f64; 4]> {
    let mut b: Option<[f64; 4]> = None;
    for &(x, y) in it {
        b = Some(match b {
            None => [x, y, x, y],
            Some(o) => [o[0].min(x), o[1].min(y), o[2].max(x), o[3].max(y)],
        });
    }
    b
}

/// An image's unit square on the page, as a box.
fn unit_square(c: &M) -> [f64; 4] {
    let corners = [
        apply(c, 0.0, 0.0),
        apply(c, 1.0, 0.0),
        apply(c, 0.0, 1.0),
        apply(c, 1.0, 1.0),
    ];
    bbox_pts(corners.iter()).unwrap_or([0.0; 4])
}

fn to_bbox(b: [f64; 4]) -> BBox {
    BBox {
        x0: b[0] as f32,
        y0: b[1] as f32,
        x1: b[2] as f32,
        y1: b[3] as f32,
    }
}

fn dir_of(dx: f64, dy: f64) -> u16 {
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 { 0 } else { 180 }
    } else if dy > 0.0 {
        90
    } else {
        270
    }
}

/// Graphics state (what `q`/`Q` save).
#[derive(Clone, Copy)]
struct G {
    ctm: M,
    font: Option<usize>,
    fs: f64,
    tc: f64,
    tw: f64,
    th: f64,
    tl: f64,
    rise: f64,
    tr: u8,
    ca: f32,
    normal: bool,
    clip: [f64; 4],
    tclip: bool,
    fill: [f32; 3],
}

impl G {
    fn new(ctm: M) -> G {
        G {
            ctm,
            font: None,
            fs: 0.0,
            tc: 0.0,
            tw: 0.0,
            th: 1.0,
            tl: 0.0,
            rise: 0.0,
            tr: 0,
            ca: 1.0,
            normal: true,
            clip: INF,
            tclip: false,
            fill: [0.0; 3],
        }
    }
}

/// An operand.
enum Opnd<'a> {
    Num(f64),
    Str(Cow<'a, [u8]>),
    Name(Cow<'a, [u8]>),
    Arr(Vec<Opnd<'a>>),
    Other,
}

struct Sub {
    pts: Vec<(f64, f64)>,
    /// Per point: reached by a curve.
    curve: Vec<bool>,
    curved: bool,
    closed: bool,
}

/// A raw glyph before duplicates are dropped; paint ops point at these.
pub(crate) struct Run<'p> {
    o: &'p Options,
    pub(crate) out: PageText,
    fonts: Vec<(usize, Font)>,
    ops: u64,
    chars: Chars,
    form_path: Vec<Vec<u8>>,
    /// What images cover of the page: a 32 x 32 grid, a bit per square.
    cover: [u32; 32],
    stop: bool,
}

pub(crate) fn run_page(p: &PageInput, o: &Options) -> PageText {
    let mut r = Run {
        o,
        out: PageText::default(),
        fonts: Vec::new(),
        ops: 0,
        chars: Chars::default(),
        form_path: Vec::new(),
        cover: [0; 32],
        stop: false,
    };
    r.out.rotate = p.rotate.rem_euclid(360) / 90 * 90;
    r.out.media_box = [
        p.media_box[0] as f32,
        p.media_box[1] as f32,
        p.media_box[2] as f32,
        p.media_box[3] as f32,
    ];
    r.content(&p.content, &p.resources, G::new(ID), 0);
    r.out.scanned = r.out.glyphs.is_empty() && r.out.images > 0;
    let covered: u32 = r.cover.iter().map(|row| row.count_ones()).sum();
    r.out.image_cover = covered as f32 / 1024.0;
    r.out
}

fn nums<const N: usize>(a: &[Opnd<'_>]) -> Option<[f64; N]> {
    if a.len() < N {
        return None;
    }
    let mut v = [0.0; N];
    for (k, x) in a[a.len() - N..].iter().enumerate() {
        match x {
            Opnd::Num(n) if n.is_finite() => v[k] = *n,
            _ => return None,
        }
    }
    Some(v)
}

fn last_name<'b>(a: &'b [Opnd<'_>]) -> Option<&'b [u8]> {
    match a.last() {
        Some(Opnd::Name(n)) => Some(n),
        _ => None,
    }
}

fn last_str<'b>(a: &'b [Opnd<'_>]) -> Option<&'b [u8]> {
    match a.last() {
        Some(Opnd::Str(s)) => Some(s),
        _ => None,
    }
}

impl<'p> Run<'p> {
    fn font_index(&mut self, res: &Resources, name: &[u8]) -> Option<usize> {
        let fi = &res.fonts.iter().rev().find(|(n, _)| n == name)?.1;
        let key = fi as *const crate::FontInput as usize;
        if let Some(i) = self.fonts.iter().position(|(k, _)| *k == key) {
            return Some(i);
        }
        self.fonts.push((key, Font::new(fi)));
        Some(self.fonts.len() - 1)
    }

    /// Shows a string; returns the updated text matrix.
    fn show(&mut self, s: &[u8], g: &G, tm: &mut M, clipboxes: &mut Vec<[f64; 4]>) {
        let Some(fi) = g.font else { return };
        let mut i = 0;
        while i < s.len() {
            if self.out.glyphs.len() >= self.o.max_glyphs {
                self.out.truncated = true;
                self.stop = true;
                return;
            }
            let font = &self.fonts[fi].1;
            let n = font.code_len(&s[i..]).min(s.len() - i);
            let c = &s[i..i + n];
            i += n;
            let mapped = font.text(c, &mut self.chars);
            let first = self.chars.as_slice().first().copied();
            let w = font.width(c, first) * font.fm_x;
            let space = n == 1 && c[0] == b' ';
            let m = mul(tm, &g.ctm);
            let vertical = font.vertical;
            // glyph geometry in device space
            let (ox, oy, ddx, ddy, adv, size, corners);
            if !vertical {
                let tx = (w * g.fs + g.tc + if space { g.tw } else { 0.0 }) * g.th;
                let (x, y) = apply(&m, 0.0, g.rise);
                ox = x;
                oy = y;
                let sgn = if g.fs * g.th < 0.0 { -1.0 } else { 1.0 };
                ddx = m[0] * sgn;
                ddy = m[1] * sgn;
                adv = (tx * hypot(m[0], m[1])).abs();
                size = (g.fs * hypot(m[2], m[3])).abs();
                // trm = [fs*th, 0, 0, fs, 0, rise] x m
                let trm = mul(&[g.fs * g.th, 0.0, 0.0, g.fs, 0.0, g.rise], &m);
                corners = [
                    (trm[4] - 0.2 * trm[2], trm[5] - 0.2 * trm[3]),
                    (
                        trm[4] + w * trm[0] - 0.2 * trm[2],
                        trm[5] + w * trm[1] - 0.2 * trm[3],
                    ),
                    (trm[4] + 0.8 * trm[2], trm[5] + 0.8 * trm[3]),
                    (
                        trm[4] + w * trm[0] + 0.8 * trm[2],
                        trm[5] + w * trm[1] + 0.8 * trm[3],
                    ),
                ];
                tm[4] += tx * tm[0];
                tm[5] += tx * tm[1];
            } else {
                let ty = -g.fs + g.tc + if space { g.tw } else { 0.0 };
                let (x, y) = apply(&m, 0.0, 0.0);
                ox = x;
                oy = y;
                ddx = -m[2] * g.fs.signum();
                ddy = -m[3] * g.fs.signum();
                adv = (ty * hypot(m[2], m[3])).abs();
                size = (g.fs * hypot(m[0], m[1])).abs();
                let trm = mul(&[g.fs, 0.0, 0.0, g.fs, 0.0, 0.0], &m);
                let h = w * 0.5;
                corners = [
                    (
                        trm[4] - h * trm[0] - 0.88 * trm[2],
                        trm[5] - h * trm[1] - 0.88 * trm[3],
                    ),
                    (
                        trm[4] + h * trm[0] - 0.88 * trm[2],
                        trm[5] + h * trm[1] - 0.88 * trm[3],
                    ),
                    (
                        trm[4] - h * trm[0] + 0.12 * trm[2],
                        trm[5] - h * trm[1] + 0.12 * trm[3],
                    ),
                    (
                        trm[4] + h * trm[0] + 0.12 * trm[2],
                        trm[5] + h * trm[1] + 0.12 * trm[3],
                    ),
                ];
                tm[4] += ty * tm[2];
                tm[5] += ty * tm[3];
            }
            let dir = dir_of(ddx, ddy);
            // drop control characters
            let mut kept = [' '; crate::cmap::MAX_CHARS];
            let mut nk = 0;
            for &ch in self.chars.as_slice() {
                if (ch as u32) >= 0x20 && !(0x7F..0xA0).contains(&(ch as u32)) {
                    kept[nk] = ch;
                    nk += 1;
                }
            }
            if !mapped {
                self.out.unmapped += 1;
            }
            let first_index = self.out.glyphs.len() as u32;
            if nk > 0 {
                let l = hypot(ddx, ddy);
                let (ux, uy) = if l > 0.0 {
                    (ddx / l, ddy / l)
                } else {
                    (1.0, 0.0)
                };
                let step = adv / nk as f64;
                for (k, &ch) in kept[..nk].iter().enumerate() {
                    let off = step * k as f64;
                    self.out.glyphs.push(Glyph {
                        ch,
                        x: (ox + ux * off) as f32,
                        y: (oy + uy * off) as f32,
                        size: size as f32,
                        dir,
                        adv: step as f32,
                    });
                }
            }
            let ink = !mapped || kept[..nk].iter().any(|c| !c.is_whitespace());
            if ink && (self.o.paint_log || g.tr >= 4) {
                let bb = bbox_pts(corners.iter()).unwrap_or([ox, oy, ox, oy]);
                if g.tr >= 4 {
                    clipboxes.push(bb);
                }
                if self.o.paint_log && g.tr != 7 {
                    self.out.paint.push(PaintOp::Glyph {
                        bbox: to_bbox(bb),
                        glyph_index: if nk > 0 { Some(first_index) } else { None },
                        mode: if g.tr == 3 {
                            GlyphMode::Invisible
                        } else {
                            GlyphMode::Visible
                        },
                    });
                }
            }
        }
    }

    /// Ruling segments of a painted path: every straight edge of a stroked
    /// path; of a path that is only filled, the edges of thin subpaths (a
    /// side at most 2 pt: rules drawn as filled bars). Filled areas (cell
    /// shading, backgrounds, gradient steps) are not lines.
    fn segments(&mut self, path: &[Sub], fill: bool, stroke: bool) {
        for sp in path {
            let n = sp.pts.len();
            if n < 2 {
                continue;
            }
            if !stroke {
                if let Some(b) = bbox_pts(sp.pts.iter()) {
                    if (b[2] - b[0]).min(b[3] - b[1]) > 2.0 {
                        continue;
                    }
                }
            }
            for k in 1..n {
                if !sp.curve[k] {
                    self.seg(sp.pts[k - 1], sp.pts[k], stroke);
                }
            }
            if (sp.closed || fill) && n >= 3 {
                self.seg(sp.pts[n - 1], sp.pts[0], stroke);
            }
        }
    }

    fn seg(&mut self, a: (f64, f64), b: (f64, f64), stroke: bool) {
        if self.out.segments.len() >= self.o.max_segments {
            self.out.truncated = true;
            return;
        }
        if a == b {
            return;
        }
        self.out.segments.push(Seg {
            x0: a.0 as f32,
            y0: a.1 as f32,
            x1: b.0 as f32,
            y1: b.1 as f32,
            stroke,
        });
    }

    /// The paint log's fills for one filled path (P33's cover rules).
    fn fills(&mut self, path: &[Sub], g: &G) {
        if g.tclip {
            return;
        }
        let boxes: Vec<Option<[f64; 4]>> = path.iter().map(|s| bbox_pts(s.pts.iter())).collect();
        for (k, sp) in path.iter().enumerate() {
            let Some(b) = boxes[k] else { continue };
            let frame = boxes.iter().enumerate().any(|(k2, o)| {
                k2 != k
                    && o.is_some_and(|o| {
                        b != o
                            && b[0] <= o[0] + 0.1
                            && b[1] <= o[1] + 0.1
                            && b[2] >= o[2] - 0.1
                            && b[3] >= o[3] - 0.1
                    })
            });
            if frame {
                continue;
            }
            let bb = isect(g.clip, b);
            if bb[2] - bb[0] < 2.0 || bb[3] - bb[1] < 2.0 {
                continue;
            }
            let rect = !sp.curved && is_rect(&sp.pts, &b);
            self.out.paint.push(PaintOp::Fill {
                bbox: to_bbox(bb),
                alpha: g.ca,
                normal_blend: g.normal,
                neutral: neutral(g.fill),
                rect,
            });
        }
    }

    fn content(&mut self, data: &[u8], res: &Resources, mut g: G, depth: u32) {
        let mut gs: Vec<G> = Vec::new();
        let mut tm: M = ID;
        let mut tlm: M = ID;
        let mut stack: Vec<Opnd<'_>> = Vec::with_capacity(16);
        let mut arrs: Vec<usize> = Vec::new();
        let mut path: Vec<Sub> = Vec::new();
        let mut wpend = false;
        let mut clipboxes: Vec<[f64; 4]> = Vec::new();
        let mut lx = Lexer::new(data);
        while let Some(t) = lx.next() {
            if self.stop {
                return;
            }
            let op: &[u8] = match t {
                Tok::Num(v) => {
                    stack.push(Opnd::Num(v));
                    continue;
                }
                Tok::Str(s) => {
                    stack.push(Opnd::Str(s));
                    continue;
                }
                Tok::Name(n) => {
                    stack.push(Opnd::Name(n));
                    continue;
                }
                Tok::ArrOpen => {
                    if arrs.len() < 32 {
                        arrs.push(stack.len());
                    }
                    continue;
                }
                Tok::ArrClose => {
                    if let Some(p) = arrs.pop() {
                        let items: Vec<Opnd<'_>> = stack.drain(p.min(stack.len())..).collect();
                        stack.push(Opnd::Arr(items));
                    }
                    continue;
                }
                Tok::DictOpen => {
                    // an inline dictionary operand (BDC, DP): read and keep as one operand
                    let _ = crate::obj::read(Tok::DictOpen, &mut lx, 1);
                    stack.push(Opnd::Other);
                    continue;
                }
                Tok::DictClose => continue,
                Tok::InlineImage(iw, ih) => {
                    self.image(&g);
                    if self.o.paint_log {
                        self.out.paint.push(PaintOp::Image {
                            bbox: to_bbox(unit_square(&g.ctm)),
                            w: iw,
                            h: ih,
                            name: Vec::new(),
                            form_path: self.form_path.clone(),
                        });
                    }
                    stack.clear();
                    continue;
                }
                Tok::Op(o) => o,
            };
            self.ops += 1;
            if self.ops > self.o.max_ops {
                self.out.truncated = true;
                self.stop = true;
                return;
            }
            arrs.clear();
            let a = &stack[..];
            match op {
                b"q" => {
                    if gs.len() < 4096 {
                        gs.push(g);
                    }
                }
                b"Q" => {
                    if let Some(s) = gs.pop() {
                        g = s;
                    }
                }
                b"cm" => {
                    if let Some(v) = nums::<6>(a) {
                        g.ctm = mul(&v, &g.ctm);
                    }
                }
                b"BT" => {
                    tm = ID;
                    tlm = ID;
                    clipboxes.clear();
                }
                b"ET" => {
                    if let Some(b) = bbox_pts(
                        clipboxes
                            .iter()
                            .flat_map(|b| [(b[0], b[1]), (b[2], b[3])])
                            .collect::<Vec<_>>()
                            .iter(),
                    ) {
                        g.clip = isect(g.clip, b);
                        g.tclip = true;
                    }
                    clipboxes.clear();
                }
                b"Tf" => {
                    if a.len() >= 2 {
                        if let (Opnd::Name(n), Opnd::Num(s)) = (&a[a.len() - 2], &a[a.len() - 1]) {
                            if s.is_finite() {
                                g.fs = *s;
                                g.font = self.font_index(res, n);
                            }
                        }
                    }
                }
                b"Tc" => {
                    if let Some([v]) = nums::<1>(a) {
                        g.tc = v;
                    }
                }
                b"Tw" => {
                    if let Some([v]) = nums::<1>(a) {
                        g.tw = v;
                    }
                }
                b"Tz" => {
                    if let Some([v]) = nums::<1>(a) {
                        g.th = v / 100.0;
                    }
                }
                b"TL" => {
                    if let Some([v]) = nums::<1>(a) {
                        g.tl = v;
                    }
                }
                b"Ts" => {
                    if let Some([v]) = nums::<1>(a) {
                        g.rise = v;
                    }
                }
                b"Tr" => {
                    if let Some([v]) = nums::<1>(a) {
                        if (0.0..=7.0).contains(&v) {
                            g.tr = v as u8;
                        }
                    }
                }
                b"Td" | b"TD" => {
                    if let Some([x, y]) = nums::<2>(a) {
                        if op == b"TD" {
                            g.tl = -y;
                        }
                        tlm = mul(&[1.0, 0.0, 0.0, 1.0, x, y], &tlm);
                        tm = tlm;
                    }
                }
                b"Tm" => {
                    if let Some(v) = nums::<6>(a) {
                        tlm = v;
                        tm = v;
                    }
                }
                b"T*" => {
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -g.tl], &tlm);
                    tm = tlm;
                }
                b"'" => {
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -g.tl], &tlm);
                    tm = tlm;
                    if let Some(s) = last_str(a) {
                        self.show(s, &g, &mut tm, &mut clipboxes);
                    }
                }
                b"\"" => {
                    if a.len() >= 3 {
                        if let (Opnd::Num(aw), Opnd::Num(ac)) = (&a[a.len() - 3], &a[a.len() - 2]) {
                            g.tw = *aw;
                            g.tc = *ac;
                        }
                    }
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -g.tl], &tlm);
                    tm = tlm;
                    if let Some(s) = last_str(a) {
                        self.show(s, &g, &mut tm, &mut clipboxes);
                    }
                }
                b"Tj" => {
                    if let Some(s) = last_str(a) {
                        self.show(s, &g, &mut tm, &mut clipboxes);
                    }
                }
                b"TJ" => {
                    if let Some(Opnd::Arr(items)) = a.last() {
                        let vertical = g.font.is_some_and(|f| self.fonts[f].1.vertical);
                        for it in items {
                            match it {
                                Opnd::Str(s) => self.show(s, &g, &mut tm, &mut clipboxes),
                                Opnd::Num(v) if v.is_finite() => {
                                    if vertical {
                                        let ty = -v / 1000.0 * g.fs;
                                        tm[4] += ty * tm[2];
                                        tm[5] += ty * tm[3];
                                    } else {
                                        let tx = -v / 1000.0 * g.fs * g.th;
                                        tm[4] += tx * tm[0];
                                        tm[5] += tx * tm[1];
                                    }
                                }
                                _ => {}
                            }
                            if self.stop {
                                return;
                            }
                        }
                    }
                }
                b"g" | b"rg" | b"k" | b"sc" | b"scn" => {
                    let v: Vec<f64> = match op {
                        b"g" => nums::<1>(a).map(|x| x.to_vec()),
                        b"rg" => nums::<3>(a).map(|x| x.to_vec()),
                        b"k" => nums::<4>(a).map(|x| x.to_vec()),
                        _ => {
                            let all: Vec<f64> = a
                                .iter()
                                .filter_map(|x| if let Opnd::Num(n) = x { Some(*n) } else { None })
                                .collect();
                            Some(all[all.len().saturating_sub(4)..].to_vec())
                        }
                    }
                    .unwrap_or_default();
                    match v.len() {
                        1 => g.fill = [v[0] as f32; 3],
                        3 => g.fill = [v[0] as f32, v[1] as f32, v[2] as f32],
                        4 => {
                            let kk = v[3];
                            g.fill = [
                                (1.0 - (v[0] + kk).min(1.0)) as f32,
                                (1.0 - (v[1] + kk).min(1.0)) as f32,
                                (1.0 - (v[2] + kk).min(1.0)) as f32,
                            ];
                        }
                        _ => {}
                    }
                }
                b"gs" => {
                    if let Some(n) = last_name(a) {
                        if let Some((_, st)) = res.gstates.iter().rev().find(|(k, _)| k == n) {
                            if let Some(ca) = st.ca {
                                g.ca = ca as f32;
                            }
                            if let Some(bm) = &st.blend {
                                g.normal = bm == b"Normal" || bm == b"Compatible";
                            }
                            if st.smask {
                                g.ca = g.ca.min(0.5);
                            }
                        }
                    }
                }
                b"m" => {
                    if let Some([x, y]) = nums::<2>(a) {
                        let p = apply(&g.ctm, x, y);
                        if path.len() < 100_000 {
                            path.push(Sub {
                                pts: alloc::vec![p],
                                curve: alloc::vec![false],
                                curved: false,
                                closed: false,
                            });
                        }
                    }
                }
                b"l" | b"c" | b"v" | b"y" => {
                    let end = match op {
                        b"l" => nums::<2>(a),
                        b"c" => nums::<6>(a).map(|v| [v[4], v[5]]),
                        _ => nums::<4>(a).map(|v| [v[2], v[3]]),
                    };
                    if let Some([x, y]) = end {
                        let p = apply(&g.ctm, x, y);
                        let curve = op != b"l";
                        if let Some(sp) = path.last_mut() {
                            if sp.closed {
                                let start = sp.pts[0];
                                path.push(Sub {
                                    pts: alloc::vec![start],
                                    curve: alloc::vec![false],
                                    curved: false,
                                    closed: false,
                                });
                            }
                        }
                        if let Some(sp) = path.last_mut() {
                            if sp.pts.len() < 1_000_000 {
                                sp.pts.push(p);
                                sp.curve.push(curve);
                                sp.curved |= curve;
                            }
                        }
                    }
                }
                b"re" => {
                    if let Some([x, y, w, h]) = nums::<4>(a) {
                        if path.len() < 100_000 {
                            let c = &g.ctm;
                            path.push(Sub {
                                pts: alloc::vec![
                                    apply(c, x, y),
                                    apply(c, x + w, y),
                                    apply(c, x + w, y + h),
                                    apply(c, x, y + h)
                                ],
                                curve: alloc::vec![false; 4],
                                curved: false,
                                closed: true,
                            });
                        }
                    }
                }
                b"h" => {
                    if let Some(sp) = path.last_mut() {
                        sp.closed = true;
                    }
                }
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                    if op != b"n" {
                        let fill = !matches!(op, b"S" | b"s");
                        let stroke = matches!(op, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*");
                        if matches!(op, b"s" | b"b" | b"b*") {
                            if let Some(sp) = path.last_mut() {
                                sp.closed = true;
                            }
                        }
                        self.segments(&path, fill, stroke);
                        if fill && self.o.paint_log {
                            self.fills(&path, &g);
                        }
                    }
                    if wpend {
                        if let Some(b) = bbox_pts(path.iter().flat_map(|s| s.pts.iter())) {
                            g.clip = isect(g.clip, b);
                        }
                    }
                    path.clear();
                    wpend = false;
                }
                b"W" | b"W*" => wpend = true,
                b"Do" => {
                    if let Some(n) = last_name(a) {
                        let n = n.to_vec();
                        self.draw(&n, res, &g, depth);
                    }
                }
                _ => {}
            }
            stack.clear();
        }
    }

    /// Counts an image and marks the squares of the page whose centre it covers (its box, cut
    /// to the clip box).
    fn image(&mut self, g: &G) {
        self.out.images += 1;
        let b = isect(unit_square(&g.ctm), g.clip);
        let m = self.out.media_box.map(f64::from);
        let on = |i: usize, (p, q): (f64, f64), (lo, hi): (f64, f64)| {
            let centre = p.min(q) + (i as f64 + 0.5) * (q - p).abs() / 32.0;
            p != q && lo <= centre && centre <= hi
        };
        let across = (0..32)
            .filter(|&i| on(i, (m[0], m[2]), (b[0], b[2])))
            .fold(0u32, |row, i| row | 1 << i);
        for (i, row) in self.cover.iter_mut().enumerate() {
            if on(i, (m[1], m[3]), (b[1], b[3])) {
                *row |= across;
            }
        }
    }

    fn draw(&mut self, name: &[u8], res: &Resources, g: &G, depth: u32) {
        if let Some((_, f)) = res.forms.iter().rev().find(|(k, _)| k == name) {
            if depth >= self.o.max_depth {
                return;
            }
            let m = if f.matrix == [0.0; 6] { ID } else { f.matrix };
            let mut g2 = *g;
            g2.ctm = mul(&m, &g.ctm);
            if let Some(b) = f.bbox {
                let c = &g2.ctm;
                if let Some(bb) = bbox_pts(
                    [
                        apply(c, b[0], b[1]),
                        apply(c, b[2], b[1]),
                        apply(c, b[0], b[3]),
                        apply(c, b[2], b[3]),
                    ]
                    .iter(),
                ) {
                    g2.clip = isect(g2.clip, bb);
                }
            }
            let r = f.resources.as_ref().unwrap_or(res);
            self.form_path.push(name.to_vec());
            self.content(&f.content, r, g2, depth + 1);
            self.form_path.pop();
            return;
        }
        if let Some((_, im)) = res.images.iter().find(|(k, _)| k == name) {
            self.image(g);
            if self.o.paint_log {
                let (w, h) = (im.width, im.height);
                self.out.paint.push(PaintOp::Image {
                    bbox: to_bbox(unit_square(&g.ctm)),
                    w,
                    h,
                    name: name.to_vec(),
                    form_path: self.form_path.clone(),
                });
            }
        }
    }
}

fn neutral(c: [f32; 3]) -> bool {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    mx - mn < 0.08
}

/// Edges all horizontal or vertical (closing edge included, 0.5 pt slack)
/// and shoelace area at least 98 % of the box (P33 `rect`).
fn is_rect(q: &[(f64, f64)], b: &[f64; 4]) -> bool {
    let n = q.len();
    if n == 0 {
        return false;
    }
    let mut ar = 0.0;
    for i in 0..n {
        let (a, c) = (q[i], q[(i + 1) % n]);
        ar += a.0 * c.1 - c.0 * a.1;
        if (a.0 - c.0).abs() >= 0.5 && (a.1 - c.1).abs() >= 0.5 {
            return false;
        }
    }
    let area = (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0);
    ar.abs() / 2.0 >= 0.98 * area
}
