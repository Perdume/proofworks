//! One page of a PDF as the plain data pdftext takes: pdfpages reads the file (cross-reference,
//! object streams, filters, inherited page entries), this gives the page's content with the
//! fonts (encodings, CMaps, widths), form XObjects, pictures and graphics states it names.
//!
//! copycheck, doccompare and piscan hold the same file, and their gates compare the copies: they
//! cannot depend on one another, because each exports WASM functions of the same names.

use pdfpages::{Dict, Doc, Obj};
use pdftext::lex::{Lexer, Tok};
use pdftext::{Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, Resources, WItem};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Deepest form XObject nesting copied into a page (pdftext follows 8).
const DEPTH: usize = 8;

/// Most forms copied into a page: forms that draw one another grow with every level.
const FORMS: usize = 4096;

/// Makes one page into what pdftext takes.
pub struct Reader<'a> {
    pdf: &'a Doc,
    /// Forms copied so far.
    forms: usize,
    /// A stream of the page does not decode: what it draws is left out.
    pub damaged: bool,
    /// The page has more forms than [`FORMS`], or forms in forms deeper than [`DEPTH`]: the
    /// rest is left out.
    pub too_big: bool,
}

impl<'a> Reader<'a> {
    pub fn new(pdf: &'a Doc) -> Self {
        Reader { pdf, forms: 0, damaged: false, too_big: false }
    }

    /// Page `i`, counted from 0.
    pub fn page(&mut self, i: usize) -> PageInput {
        let info = self.pdf.page_info(i);
        let content = self.decoded(self.pdf.page_contents(i));
        let resources = match self.pdf.page_dict(i).get(b"Resources") {
            Some(r) => self.resources(r, &content, &[]),
            None => Resources::default(),
        };
        PageInput { media_box: info.media_box, rotate: i32::from(info.rotate), content, resources }
    }

    fn decoded(&mut self, data: Result<Vec<u8>, pdfpages::Error>) -> Vec<u8> {
        data.unwrap_or_else(|_| {
            self.damaged = true;
            Vec::new()
        })
    }

    /// The resources that `content` names, drawn through the forms `chain`. Not all there are:
    /// FPDF and TCPDF give every page the fonts and forms of the whole file.
    pub fn resources(&mut self, o: &Obj, content: &[u8], chain: &[u32]) -> Resources {
        let pdf = self.pdf;
        let mut r = Resources::default();
        let Some(d) = dict(pdf, o) else { return r };
        let entries = |k: &[u8]| d.get(k).and_then(|x| dict(pdf, x)).unwrap_or_default();
        let (fonts, xobjects, gstates) = (entries(b"Font"), entries(b"XObject"), entries(b"ExtGState"));
        let mut used = BTreeSet::new();
        let mut names = names(content);
        while let Some(k) = names.pop() {
            if !used.insert(k.clone()) {
                continue;
            }
            if let Some(f) = fonts.get(&k).and_then(|v| dict(pdf, v)) {
                r.fonts.push((k.clone(), font(pdf, &f)));
            }
            if let Some(g) = gstates.get(&k).and_then(|v| dict(pdf, v)) {
                r.gstates.push((k.clone(), gstate(pdf, &g)));
            }
            let Some((n, _)) = xobjects.get(&k).and_then(Obj::as_ref) else { continue };
            let Some(Obj::Stream(x)) = pdf.get(n) else { continue };
            if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Image")) {
                let w = num(pdf, x.get(b"Width")).unwrap_or(0.0) as u32;
                let h = num(pdf, x.get(b"Height")).unwrap_or(0.0) as u32;
                r.images.push((k, ImageInput { width: w, height: h }));
            } else if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Form")) && !chain.contains(&n) {
                if chain.len() == DEPTH || self.forms == FORMS {
                    self.too_big = true;
                    continue;
                }
                self.forms += 1;
                let m = nums(pdf, x.get(b"Matrix"));
                let matrix =
                    if m.len() == 6 { [m[0], m[1], m[2], m[3], m[4], m[5]] } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
                let b = nums(pdf, x.get(b"BBox"));
                let bbox = (b.len() == 4).then(|| [b[0], b[1], b[2], b[3]]);
                let content = self.decoded(pdf.stream_decoded(n));
                let resources = x.get(b"Resources").map(|own| self.resources(own, &content, &[chain, &[n]].concat()));
                if resources.is_none() {
                    // it draws with these
                    names.extend(self::names(&content));
                }
                r.forms.push((k, FormInput { matrix, bbox, content, resources }));
            }
        }
        r
    }
}

/// The names in a content stream, each once: all it can ask its resources for.
fn names(content: &[u8]) -> Vec<Vec<u8>> {
    let names = Lexer::new(content).filter_map(|t| if let Tok::Name(n) = t { Some(n) } else { None });
    names.collect::<BTreeSet<_>>().into_iter().map(Cow::into_owned).collect()
}

pub fn dict(pdf: &Doc, o: &Obj) -> Option<Dict> {
    match pdf.resolve(o) {
        Obj::Dict(d) | Obj::Stream(d) => Some(d),
        _ => None,
    }
}

fn num(pdf: &Doc, o: Option<&Obj>) -> Option<f64> {
    pdf.resolve(o?).as_f64().filter(|v| v.is_finite())
}

fn nums(pdf: &Doc, o: Option<&Obj>) -> Vec<f64> {
    match o.map(|o| pdf.resolve(o)) {
        Some(Obj::Array(a)) => a.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect(),
        _ => Vec::new(),
    }
}

fn name(pdf: &Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    pdf.resolve(o?).as_name().map(<[u8]>::to_vec)
}

/// The decoded data of a stream given by reference.
pub fn stream(pdf: &Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    let (n, _) = o?.as_ref()?;
    pdf.stream_decoded(n).ok()
}

fn gstate(pdf: &Doc, g: &Dict) -> GState {
    let blend = match g.get(b"BM").map(|b| pdf.resolve(b)) {
        Some(Obj::Name(n)) => Some(n),
        Some(Obj::Array(a)) => a.first().and_then(|x| pdf.resolve(x).as_name().map(<[u8]>::to_vec)),
        _ => None,
    };
    let smask = g.get(b"SMask").is_some_and(|s| !pdf.resolve(s).is_name(b"None"));
    GState { ca: num(pdf, g.get(b"ca")), blend, smask }
}

fn font(pdf: &Doc, d: &Dict) -> FontInput {
    let subtype = match name(pdf, d.get(b"Subtype")).as_deref() {
        Some(b"Type0") => FontKind::Type0,
        Some(b"TrueType") => FontKind::TrueType,
        Some(b"Type1") => FontKind::Type1,
        Some(b"Type3") => FontKind::Type3,
        Some(b"MMType1") => FontKind::MMType1,
        _ => FontKind::Other,
    };
    let mut f = FontInput {
        subtype,
        base_font: name(pdf, d.get(b"BaseFont")).unwrap_or_default(),
        to_unicode: stream(pdf, d.get(b"ToUnicode")),
        ..FontInput::default()
    };
    let enc = d.get(b"Encoding");
    if subtype == FontKind::Type0 {
        f.encoding = match enc.map(|e| (e, pdf.resolve(e))) {
            Some((_, Obj::Name(n))) => Encoding::CMapName(n),
            Some((e, Obj::Stream(_))) => stream(pdf, Some(e)).map_or(Encoding::None, Encoding::EmbeddedCMap),
            _ => Encoding::None,
        };
        let desc = match d.get(b"DescendantFonts").map(|x| pdf.resolve(x)) {
            Some(Obj::Array(a)) => a.first().and_then(|x| dict(pdf, x)),
            _ => None,
        };
        if let Some(df) = desc {
            if let Some(Obj::Array(w)) = df.get(b"W").map(|w| pdf.resolve(w)) {
                for item in &w {
                    match pdf.resolve(item) {
                        Obj::Array(l) => {
                            f.cid_widths.push(WItem::List(l.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect()))
                        }
                        o => f.cid_widths.push(WItem::Num(o.as_f64().unwrap_or(0.0))),
                    }
                }
            }
            f.dw = num(pdf, df.get(b"DW"));
            if let Some(c) = df.get(b"CIDSystemInfo").and_then(|c| dict(pdf, c)) {
                let s =
                    |k: &[u8]| c.get(k).and_then(|v| pdf.resolve(v).as_str().map(<[u8]>::to_vec)).unwrap_or_default();
                let sup = num(pdf, c.get(b"Supplement")).unwrap_or(0.0) as i32;
                f.cid_system_info = Some((s(b"Registry"), s(b"Ordering"), sup));
            }
        }
    } else {
        f.encoding = match enc.map(|e| pdf.resolve(e)) {
            Some(Obj::Name(n)) => Encoding::Named(n),
            Some(Obj::Dict(e)) => {
                let mut diffs = Vec::new();
                let mut code = 0u32;
                if let Some(Obj::Array(a)) = e.get(b"Differences").map(|x| pdf.resolve(x)) {
                    for x in &a {
                        match pdf.resolve(x) {
                            Obj::Name(n) => {
                                diffs.push((code, n));
                                code = code.saturating_add(1);
                            }
                            o => code = o.as_f64().unwrap_or(0.0).max(0.0) as u32,
                        }
                    }
                }
                Encoding::Differences { base: name(pdf, e.get(b"BaseEncoding")), diffs }
            }
            _ => Encoding::None,
        };
        f.first_char = num(pdf, d.get(b"FirstChar")).unwrap_or(0.0).max(0.0) as u32;
        f.widths = nums(pdf, d.get(b"Widths"));
        let m = nums(pdf, d.get(b"FontMatrix"));
        f.font_matrix = (m.len() == 6).then(|| [m[0], m[1], m[2], m[3], m[4], m[5]]);
        if let Some(fd) = d.get(b"FontDescriptor").and_then(|x| dict(pdf, x)) {
            f.missing_width = num(pdf, fd.get(b"MissingWidth"));
            f.symbolic = num(pdf, fd.get(b"Flags")).is_some_and(|v| (v as i64) & 4 != 0);
        }
    }
    f
}
