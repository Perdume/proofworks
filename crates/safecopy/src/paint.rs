//! A page's paint log for maskcheck, from pdftext (R9-01, `paint_log`).
//!
//! pdftext reads a page given as plain values ([`pdftext::PageInput`]); this
//! module fills those values from a pdfpages [`Doc`] the way
//! research/pdftext/dump.py fills them with pypdf (fonts flattened, form
//! XObjects with their own resources or `None` to inherit, image sizes,
//! the ExtGState parts the paint log reads), runs pdftext, and turns its
//! [`PaintOp`]s into maskcheck [`Op`]s. Images get their stream's object
//! number as id, found from the XObject name and the forms it was drawn
//! through, so the browser or [`crate::pdfcheck`] can decode their pixels.
//!
//! The glyphs' text never leaves the bundle: it is used to name the *kind*
//! of what is left behind (kpii) and to diff revisions, never shown.

use maskcheck::{BBox, Glyph, GlyphMode, ImageOp, Op, PaintLog};
use pdfpages::{Dict, Doc, Obj};
use pdftext::{Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, PaintOp, Resources, WItem};
use std::collections::{BTreeMap, BTreeSet};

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
    /// Image XObjects drawn: their streams' object numbers.
    pub images: Vec<u32>,
    /// A limit stopped the page early (pdftext's, or too many forms).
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

/// Deepest form XObject nesting read (as dump.py and pdftext).
const MAX_DEPTH: u32 = 8;
/// Most form XObjects read for one page (forms that draw forms that draw
/// forms can multiply; past this the page says it was cut short).
pub const MAX_FORMS: usize = 4096;
/// Inline images (and images whose object cannot be found) have no object
/// to decode; their ids count up from here, above any object number.
pub const NO_OBJECT: u32 = 1 << 31;

struct Reader<'a> {
    doc: &'a Doc,
    fonts: BTreeMap<u32, FontInput>,
    forms: usize,
    cut: bool,
}

fn nums(doc: &Doc, o: Option<&Obj>) -> Vec<f64> {
    match o.map(|x| doc.resolve(x)) {
        Some(Obj::Array(a)) => a.iter().filter_map(|x| doc.resolve(x).as_f64()).collect(),
        _ => Vec::new(),
    }
}

fn arr<const N: usize>(doc: &Doc, o: Option<&Obj>) -> Option<[f64; N]> {
    let v = nums(doc, o);
    (v.len() == N).then(|| core::array::from_fn(|i| v[i]))
}

impl Reader<'_> {
    fn dict(&self, o: Option<&Obj>) -> Option<Dict> {
        match o.map(|o| self.doc.resolve(o)) {
            Some(Obj::Dict(d)) | Some(Obj::Stream(d)) => Some(d),
            _ => None,
        }
    }
    fn num(&self, o: Option<&Obj>) -> Option<f64> {
        o.and_then(|o| self.doc.resolve(o).as_f64())
    }
    fn name(&self, o: Option<&Obj>) -> Option<Vec<u8>> {
        match o.map(|o| self.doc.resolve(o)) {
            Some(Obj::Name(n)) => Some(n),
            _ => None,
        }
    }
    fn stream(&self, o: Option<&Obj>) -> Option<Vec<u8>> {
        let (n, _) = o?.as_ref()?;
        matches!(self.doc.get(n), Some(Obj::Stream(_))).then(|| self.doc.stream_decoded(n).ok()).flatten()
    }

    fn font(&mut self, o: &Obj) -> Option<FontInput> {
        let key = o.as_ref().map(|r| r.0);
        if let Some(f) = key.and_then(|k| self.fonts.get(&k)) {
            return Some(f.clone());
        }
        let d = match self.doc.resolve(o) {
            Obj::Dict(d) => d,
            _ => return None,
        };
        let f = self.load_font(&d);
        if let Some(k) = key {
            self.fonts.insert(k, f.clone());
        }
        Some(f)
    }

    fn load_font(&self, d: &Dict) -> FontInput {
        let subtype = match self.name(d.get(b"Subtype")).as_deref() {
            Some(b"Type0") => FontKind::Type0,
            Some(b"TrueType") => FontKind::TrueType,
            Some(b"Type1") => FontKind::Type1,
            Some(b"Type3") => FontKind::Type3,
            Some(b"MMType1") => FontKind::MMType1,
            _ => FontKind::Other,
        };
        let mut f = FontInput {
            subtype,
            base_font: self.name(d.get(b"BaseFont")).unwrap_or_default(),
            to_unicode: self.stream(d.get(b"ToUnicode")),
            ..FontInput::default()
        };
        let enc = d.get(b"Encoding");
        if subtype == FontKind::Type0 {
            f.encoding = match enc.map(|e| self.doc.resolve(e)) {
                Some(Obj::Stream(_)) => self.stream(enc).map_or(Encoding::None, Encoding::EmbeddedCMap),
                Some(Obj::Name(n)) => Encoding::CMapName(n),
                _ => Encoding::None,
            };
            let desc = match d.get(b"DescendantFonts").map(|x| self.doc.resolve(x)) {
                Some(Obj::Array(a)) => a.first().and_then(|x| self.dict(Some(x))),
                _ => None,
            };
            if let Some(df) = desc {
                if let Some(Obj::Array(w)) = df.get(b"W").map(|x| self.doc.resolve(x)) {
                    for x in &w {
                        match self.doc.resolve(x) {
                            Obj::Array(_) => f.cid_widths.push(WItem::List(nums(self.doc, Some(x)))),
                            o => {
                                if let Some(v) = o.as_f64() {
                                    f.cid_widths.push(WItem::Num(v));
                                }
                            }
                        }
                    }
                }
                f.dw = self.num(df.get(b"DW"));
                if let Some(c) = self.dict(df.get(b"CIDSystemInfo")) {
                    let s = |k: &[u8]| match c.get(k).map(|x| self.doc.resolve(x)) {
                        Some(Obj::Str(s)) => s,
                        _ => Vec::new(),
                    };
                    let sup = self.num(c.get(b"Supplement")).unwrap_or(0.0) as i32;
                    f.cid_system_info = Some((s(b"Registry"), s(b"Ordering"), sup));
                }
            }
            return f;
        }
        f.encoding = match enc.map(|e| self.doc.resolve(e)) {
            Some(Obj::Dict(e)) => {
                let base = self.name(e.get(b"BaseEncoding"));
                let mut diffs = Vec::new();
                let mut code: i64 = 0;
                if let Some(Obj::Array(a)) = e.get(b"Differences").map(|x| self.doc.resolve(x)) {
                    for x in &a {
                        match self.doc.resolve(x) {
                            Obj::Name(n) => {
                                if (0..256).contains(&code) {
                                    diffs.push((code as u32, n));
                                }
                                code += 1;
                            }
                            o => {
                                if let Some(v) = o.as_f64() {
                                    code = v as i64;
                                }
                            }
                        }
                    }
                }
                Encoding::Differences { base, diffs }
            }
            Some(Obj::Name(n)) => Encoding::Named(n),
            _ => Encoding::None,
        };
        f.first_char = self.num(d.get(b"FirstChar")).filter(|v| *v >= 0.0 && *v < 1e9).map_or(0, |v| v as u32);
        f.widths = nums(self.doc, d.get(b"Widths"));
        f.font_matrix = arr(self.doc, d.get(b"FontMatrix"));
        if let Some(fd) = self.dict(d.get(b"FontDescriptor")) {
            f.missing_width = self.num(fd.get(b"MissingWidth"));
            f.symbolic = self.num(fd.get(b"Flags")).is_some_and(|v| (v as i64) & 4 != 0);
        }
        f
    }

    fn resources(&mut self, r: Option<&Dict>, depth: u32, seen: &BTreeSet<u32>) -> Resources {
        let mut out = Resources::default();
        let Some(r) = r else { return out };
        if let Some(fd) = self.dict(r.get(b"Font")) {
            for (k, v) in fd.iter() {
                if let Some(f) = self.font(v) {
                    out.fonts.push((k.to_vec(), f));
                }
            }
        }
        if let Some(xd) = self.dict(r.get(b"XObject")) {
            for (k, v) in xd.iter() {
                let Some((n, _)) = v.as_ref() else { continue };
                let Some(Obj::Stream(x)) = self.doc.get(n) else { continue };
                match self.name(x.get(b"Subtype")).as_deref() {
                    Some(b"Image") => {
                        let px = |key: &[u8]| self.num(x.get(key)).filter(|v| *v >= 0.0 && *v < 4e9).map_or(0, |v| v as u32);
                        out.images.push((k.to_vec(), ImageInput { width: px(b"Width"), height: px(b"Height") }));
                    }
                    Some(b"Form") if depth < MAX_DEPTH && !seen.contains(&n) => {
                        if self.forms >= MAX_FORMS {
                            self.cut = true;
                            continue;
                        }
                        self.forms += 1;
                        let x = x.clone();
                        let resources = match self.dict(x.get(b"Resources")) {
                            Some(fr) => {
                                let mut s = seen.clone();
                                s.insert(n);
                                Some(self.resources(Some(&fr), depth + 1, &s))
                            }
                            None => None,
                        };
                        out.forms.push((
                            k.to_vec(),
                            FormInput {
                                matrix: arr(self.doc, x.get(b"Matrix")).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                                bbox: arr(self.doc, x.get(b"BBox")),
                                content: self.doc.stream_decoded(n).unwrap_or_default(),
                                resources,
                            },
                        ));
                    }
                    _ => {}
                }
            }
        }
        if let Some(gd) = self.dict(r.get(b"ExtGState")) {
            for (k, v) in gd.iter() {
                let Some(g) = self.dict(Some(v)) else { continue };
                let blend = match g.get(b"BM").map(|x| self.doc.resolve(x)) {
                    Some(Obj::Name(n)) => Some(n),
                    Some(Obj::Array(a)) => a.first().and_then(|x| self.name(Some(x))),
                    _ => None,
                };
                let smask = g.get(b"SMask").is_some_and(|s| !self.doc.resolve(s).is_name(b"None"));
                out.gstates.push((k.to_vec(), GState { ca: self.num(g.get(b"ca")), blend, smask }));
            }
        }
        out
    }

    /// The object number of image `name` drawn through the forms `path`
    /// (outermost first), starting from the page's resources `res`.
    fn image_num(&self, res: Option<&Dict>, path: &[Vec<u8>], name: &[u8]) -> Option<u32> {
        let mut cur = res.cloned();
        for f in path {
            let xo = self.dict(cur.as_ref()?.get(b"XObject"))?;
            let form = self.dict(xo.get(f))?;
            if let Some(r) = self.dict(form.get(b"Resources")) {
                cur = Some(r);
            }
        }
        let xo = self.dict(cur.as_ref()?.get(b"XObject"))?;
        let (n, _) = xo.get(name)?.as_ref()?;
        matches!(self.doc.get(n), Some(Obj::Stream(_))).then_some(n)
    }
}

fn bb(b: &pdftext::BBox) -> BBox {
    BBox::new(b.x0, b.y0, b.x1, b.y1)
}

/// Records every page of `doc`.
pub fn record(doc: &Doc) -> Vec<Page> {
    let mut rd = Reader { doc, fonts: BTreeMap::new(), forms: 0, cut: false };
    // dedupe off: glyph indices then run in paint order, so a code's text is
    // its glyphs up to the next glyph op's (a ligature's several characters)
    let opts = pdftext::Options { paint_log: true, dedupe: false, ..pdftext::Options::default() };
    let mut out = Vec::with_capacity(doc.page_count());
    for i in 0..doc.page_count() {
        let pd = doc.page_dict(i);
        let res = rd.dict(pd.get(b"Resources"));
        let info = doc.page_info(i);
        rd.forms = 0;
        rd.cut = false;
        let input = PageInput {
            media_box: info.media_box,
            rotate: info.rotate as i32,
            content: doc.page_contents(i).unwrap_or_default(),
            resources: rd.resources(res.as_ref(), 0, &BTreeSet::new()),
        };
        let t = pdftext::page(&input, &opts);
        drop(input);
        let mut page = Page { media: info.media_box, truncated: t.truncated || rd.cut, ..Page::default() };
        let starts: Vec<Option<u32>> = t
            .paint
            .iter()
            .filter_map(|op| match op {
                PaintOp::Glyph { glyph_index, .. } => Some(*glyph_index),
                _ => None,
            })
            .collect();
        let mut gk = 0;
        let mut inline = NO_OBJECT;
        let mut ops = Vec::with_capacity(t.paint.len());
        for op in &t.paint {
            match op {
                PaintOp::Glyph { bbox, glyph_index, mode } => {
                    let mode = if *mode == pdftext::GlyphMode::Invisible { GlyphMode::Invisible } else { GlyphMode::Visible };
                    let text = glyph_index.map(|a| {
                        let n = t.glyphs.len();
                        let a = (a as usize).min(n);
                        let b = starts[gk + 1..].iter().find_map(|s| *s).map_or(n, |s| s as usize).clamp(a, n);
                        let s: String = t.glyphs[a..b].iter().map(|g| g.ch).collect();
                        String::from(s.trim_end())
                    });
                    gk += 1;
                    if let Some(s) = text.filter(|s| !s.is_empty()) {
                        page.text.insert(ops.len(), s);
                    }
                    ops.push(Op::Glyph(Glyph { bbox: bb(bbox), mode }));
                }
                PaintOp::Fill { bbox, alpha, normal_blend, neutral, rect } => ops.push(Op::Fill(maskcheck::Fill {
                    bbox: bb(bbox),
                    alpha: *alpha,
                    normal_blend: *normal_blend,
                    neutral: *neutral,
                    rect: *rect,
                })),
                PaintOp::Image { bbox, w, h, name, form_path } => {
                    let num = if name.is_empty() { None } else { rd.image_num(res.as_ref(), form_path, name) };
                    let id = match num {
                        Some(n) if n < NO_OBJECT => {
                            page.images.push(n);
                            n
                        }
                        _ => {
                            inline = inline.saturating_add(1);
                            inline
                        }
                    };
                    ops.push(Op::Image(ImageOp { bbox: bb(bbox), id, w: *w, h: *h }));
                }
            }
        }
        page.log = PaintLog { ops };
        out.push(page);
    }
    out
}

/// The annotations of page `i` maskcheck looks at (pdftext reads content
/// streams only).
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
        let r = nums(doc, d.get(b"Rect"));
        if r.len() != 4 {
            continue;
        }
        let ic = nums(doc, d.get(b"IC"));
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
