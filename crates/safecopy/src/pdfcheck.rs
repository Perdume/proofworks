//! "Is this PDF really masked?": every page's paint log judged by maskcheck,
//! the earlier revisions compared with the last, and for what is left
//! behind, how many glyphs and what kind of data (kpii), never the text.
//!
//! Two calls from the page: [`needs`] lists the JPEG pictures the browser
//! should decode (the bundle has no JPEG decoder); [`inspect`] takes their
//! grey pixels and judges. Pictures in other encodings are decoded here.

use crate::json::push_str;
use crate::standin::paintlog::{self, Page};
use maskcheck::{BBox, Finding, FindingKind, GrayBuf, ImageId, Op, Rect, Tier};
use pdfpages::{Doc, Obj};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A picture for the browser to decode.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    /// Its id in the paint log (object number).
    pub id: u32,
    /// The JPEG stream.
    pub jpeg: Vec<u8>,
}

/// Grey pixels of a picture, decoded by the browser.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its id.
    pub id: u32,
    /// Pixels.
    pub img: GrayBuf,
}

/// Why a PDF is not judged.
pub fn open(pdf: &[u8]) -> Result<Doc, String> {
    match Doc::open(pdf) {
        Ok(d) => Ok(d),
        Err(pdfpages::Error::Encrypted) => Err(String::from("encrypted")),
        Err(pdfpages::Error::NotPdf) => Err(String::from("not-pdf")),
        Err(e) => Err(String::from(e.code())),
    }
}

/// The JPEG pictures the pages draw.
pub fn needs(pdf: &[u8]) -> Result<Vec<Need>, String> {
    let doc = open(pdf)?;
    let pages = paintlog::record(&doc);
    let mut ids: Vec<u32> = pages.iter().flat_map(|p| p.images.iter().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids
        .into_iter()
        .filter(|&n| doc.stream_filters(n).last().is_some_and(|f| f == b"DCTDecode" || f == b"DCT"))
        .filter_map(|n| doc.stream_decoded(n).ok().map(|jpeg| Need { id: n, jpeg }))
        .collect())
}

/// One thing left behind, for the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    /// maskcheck's finding.
    pub f: Finding,
    /// What kind of data it looks like (kpii's Korean label), when it does.
    pub what: Option<&'static str>,
}

/// One page's verdict and the outline the page draws (no text, no pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct PageReport {
    /// Media box.
    pub media: [f64; 4],
    /// Findings.
    pub left: Vec<Left>,
    /// Glyph boxes (at most [`MAX_WIRE`]).
    pub glyphs: Vec<BBox>,
    /// Opaque cover boxes.
    pub covers: Vec<BBox>,
    /// Picture boxes.
    pub images: Vec<BBox>,
    /// The page had more operations than the recorder keeps.
    pub truncated: bool,
}

/// What [`inspect`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Pages.
    pub pages: Vec<PageReport>,
    /// Number of revisions (1 for a file saved once).
    pub revisions: usize,
    /// Text earlier revisions had that the last one does not.
    pub old: Vec<Left>,
    /// Pictures that could not be decoded (their findings are "check").
    pub undecoded: usize,
}

/// Outline boxes kept per page.
pub const MAX_WIRE: usize = 20_000;

/// Grey pixels of an image XObject the bundle can decode itself (8-bit
/// Gray / RGB / CMYK / ICC / Indexed, after Flate and the other filters).
fn decode(doc: &Doc, n: u32) -> Option<GrayBuf> {
    let Some(Obj::Stream(d)) = doc.get(n) else { return None };
    if d.get(b"ImageMask").is_some_and(|x| matches!(x, Obj::Bool(true))) {
        return None;
    }
    let num = |k: &[u8]| d.get(k).and_then(|x| doc.resolve(x).as_f64());
    let (w, h) = (num(b"Width")? as usize, num(b"Height")? as usize);
    let bpc = num(b"BitsPerComponent").unwrap_or(8.0) as usize;
    if w == 0 || h == 0 || w.checked_mul(h)? > 64 << 20 || bpc != 8 {
        return None;
    }
    if doc
        .stream_filters(n)
        .last()
        .is_some_and(|f| matches!(f.as_slice(), b"DCTDecode" | b"DCT" | b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode"))
    {
        return None;
    }
    let data = doc.stream_decoded(n).ok()?;
    enum Cs {
        Comps(usize),
        Indexed(usize, Vec<u8>),
    }
    let comps_of = |o: &Obj| -> Option<usize> {
        match doc.resolve(o) {
            Obj::Name(x) => match x.as_slice() {
                b"DeviceGray" | b"CalGray" | b"G" => Some(1),
                b"DeviceRGB" | b"CalRGB" | b"RGB" => Some(3),
                b"DeviceCMYK" | b"CMYK" => Some(4),
                _ => None,
            },
            Obj::Array(a) => match a.first().and_then(|x| x.as_name()) {
                Some(b"ICCBased") => {
                    let (r, _) = a.get(1)?.as_ref()?;
                    match doc.get(r) {
                        Some(Obj::Stream(sd)) => sd.get(b"N").and_then(|x| doc.resolve(x).as_int()).map(|v| v as usize),
                        _ => None,
                    }
                }
                Some(b"CalGray") => Some(1),
                Some(b"CalRGB") => Some(3),
                _ => None,
            },
            _ => None,
        }
    };
    let cs_obj = doc.resolve(d.get(b"ColorSpace")?);
    let cs = match &cs_obj {
        Obj::Array(a) if a.first().is_some_and(|x| x.is_name(b"Indexed") || x.is_name(b"I")) => {
            let base = comps_of(a.get(1)?)?;
            let lookup = match a.get(3) {
                Some(Obj::Ref(r, _)) => match doc.get(*r) {
                    Some(Obj::Stream(_)) => doc.stream_decoded(*r).ok()?,
                    Some(Obj::Str(s)) => s.clone(),
                    _ => return None,
                },
                Some(Obj::Str(s)) => s.clone(),
                _ => return None,
            };
            Cs::Indexed(base, lookup)
        }
        o => Cs::Comps(comps_of(o)?),
    };
    let luma = |c: &[u8]| -> u8 {
        match c.len() {
            1 => c[0],
            3 => ((c[0] as u32 * 19595 + c[1] as u32 * 38470 + c[2] as u32 * 7471 + 0x8000) >> 16) as u8,
            4 => {
                let k = c[3] as u32;
                let ch = |x: u8| 255 - (x as u32 + k).min(255);
                ((ch(c[0]) * 19595 + ch(c[1]) * 38470 + ch(c[2]) * 7471 + 0x8000) >> 16) as u8
            }
            _ => 0,
        }
    };
    let mut px = Vec::with_capacity(w * h);
    match cs {
        Cs::Comps(k) => {
            if data.len() < w * h * k {
                return None;
            }
            for c in data.chunks_exact(k).take(w * h) {
                px.push(luma(c));
            }
        }
        Cs::Indexed(k, lut) => {
            if data.len() < w * h {
                return None;
            }
            for &i in &data[..w * h] {
                let o = i as usize * k;
                px.push(lut.get(o..o + k).map_or(0, &luma));
            }
        }
    }
    Some(GrayBuf { w, h, px })
}

fn region(img: &GrayBuf, r: Rect) -> Option<GrayBuf> {
    let (x0, y0) = (r.x as usize, r.y as usize);
    let (x1, y1) = (x0.checked_add(r.w as usize)?, y0.checked_add(r.h as usize)?);
    if x1 > img.w || y1 > img.h || x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut px = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        px.extend_from_slice(&img.px[y * img.w + x0..y * img.w + x1]);
    }
    Some(GrayBuf { w: x1 - x0, h: y1 - y0, px })
}

/// kpii's label for the data at `range` of `text` (looking at the text
/// around it, as a label or the first half of a number tells what it is).
fn kind_of(text: &str, range: std::ops::Range<usize>) -> Option<&'static str> {
    let mut a = range.start;
    let mut k = 0;
    while a > 0 && k < 40 {
        a -= 1;
        while !text.is_char_boundary(a) {
            a -= 1;
        }
        k += 1;
    }
    let mut b = range.end;
    k = 0;
    while b < text.len() && k < 40 {
        b += 1;
        while !text.is_char_boundary(b) {
            b += 1;
        }
        k += 1;
    }
    let ctx = &text[a..b];
    let opts = kpii::Options { kinds: kpii::KindSet::all(), min_confidence: kpii::Confidence::Low, latest_birth_year: 2099 };
    let (lo, hi) = (range.start - a, range.end - a);
    kpii::scan(ctx, &opts).into_iter().find(|f| f.start < hi && f.end > lo).map(|f| f.kind.label())
}

/// The page's plain text with each glyph op's byte range in it.
fn text_map(p: &Page) -> (String, BTreeMap<usize, std::ops::Range<usize>>) {
    let mut s = String::new();
    let mut at = BTreeMap::new();
    for (i, op) in p.log.ops.iter().enumerate() {
        match op {
            Op::Glyph(_) => {
                let t = p.text.get(&i).map_or("\u{FFFD}", |t| t.as_str());
                let st = s.len();
                s.push_str(t);
                at.insert(i, st..s.len());
            }
            _ => s.push(' '),
        }
    }
    (s, at)
}

fn center_in(g: &BBox, a: &BBox) -> bool {
    let (cx, cy) = ((g.x0 + g.x1) / 2.0, (g.y0 + g.y1) / 2.0);
    cx >= a.x0 - 0.5 && cx <= a.x1 + 0.5 && cy >= a.y0 - 0.5 && cy <= a.y1 + 0.5
}

/// Judges every page and every revision of `pdf`; `tiles` are the browser's
/// decodings of [`needs`].
pub fn inspect(pdf: &[u8], tiles: &[Tile]) -> Result<Report, String> {
    let doc = open(pdf)?;
    let pages = paintlog::record(&doc);
    let cache: RefCell<BTreeMap<u32, Option<GrayBuf>>> = RefCell::new(BTreeMap::new());
    let undecoded = RefCell::new(0usize);
    let px = |id: ImageId, r: Rect| -> Option<GrayBuf> {
        if let Some(t) = tiles.iter().find(|t| t.id == id) {
            return region(&t.img, r);
        }
        let mut c = cache.borrow_mut();
        let img = c.entry(id).or_insert_with(|| {
            let d = decode(&doc, id);
            if d.is_none() {
                *undecoded.borrow_mut() += 1;
            }
            d
        });
        img.as_ref().and_then(|i| region(i, r))
    };
    let mut out = Vec::with_capacity(pages.len());
    for (i, p) in pages.iter().enumerate() {
        let annots = paintlog::annots(&doc, i);
        let m = p.media;
        let area = ((m[2] - m[0]) * (m[3] - m[1])) as f32;
        let found = maskcheck::pdf_page(&p.log, &annots, &px, area);
        let (text, at) = text_map(p);
        let mut left = Vec::new();
        for f in found {
            let what = match f.kind {
                FindingKind::CoveredText | FindingKind::SemiCover | FindingKind::UnappliedRedact | FindingKind::InvisibleText => {
                    let hit: Vec<&std::ops::Range<usize>> = p
                        .log
                        .ops
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| matches!(o, Op::Glyph(g) if center_in(&g.bbox, &f.at)))
                        .filter_map(|(k, _)| at.get(&k))
                        .collect();
                    match (hit.iter().map(|r| r.start).min(), hit.iter().map(|r| r.end).max()) {
                        (Some(a), Some(b)) => kind_of(&text, a..b),
                        _ => None,
                    }
                }
                _ => None,
            };
            left.push(Left { f, what });
        }
        let mut glyphs = Vec::new();
        let mut covers = Vec::new();
        let mut images = Vec::new();
        for op in &p.log.ops {
            match op {
                Op::Glyph(g) if glyphs.len() < MAX_WIRE && g.mode == maskcheck::GlyphMode::Visible => glyphs.push(g.bbox),
                Op::Fill(f) if covers.len() < MAX_WIRE && f.rect && f.alpha >= 0.99 => covers.push(f.bbox),
                Op::Image(im) if images.len() < MAX_WIRE => images.push(im.bbox),
                _ => {}
            }
        }
        for a in &annots {
            if matches!(a.subtype, maskcheck::AnnotKind::Square | maskcheck::AnnotKind::Polygon)
                && a.interior.is_some()
                && covers.len() < MAX_WIRE
            {
                covers.push(a.rect);
            }
        }
        out.push(PageReport { media: m, left, glyphs, covers, images, truncated: p.truncated });
    }
    // earlier revisions
    let revs = pdfpages::revisions(pdf);
    let mut old = Vec::new();
    if revs.len() > 1 {
        let last: String = pages.iter().map(Page::plain).collect::<Vec<_>>().join(" ");
        for r in &revs[..revs.len() - 1] {
            let Ok(d) = Doc::open(&pdf[..r.end.min(pdf.len())]) else { continue };
            let text: String = paintlog::record(&d).iter().map(Page::plain).collect::<Vec<_>>().join(" ");
            let ranges = maskcheck::revision_diff(&text, &last);
            if ranges.is_empty() {
                continue;
            }
            let n: usize = ranges.iter().map(|g| text[g.clone()].chars().filter(|c| !c.is_whitespace()).count()).sum();
            let what = ranges.iter().find_map(|g| kind_of(&text, g.clone()));
            old.push(Left { f: Finding { kind: FindingKind::OldRevision, tier: Tier::Sure, at: BBox::ZERO, glyphs: n as u32 }, what });
        }
    }
    let undecoded = *undecoded.borrow();
    Ok(Report { pages: out, revisions: revs.len().max(1), old, undecoded })
}

/// The name a finding kind goes by in JSON, the CLI and the page.
pub fn kind_id(k: FindingKind) -> &'static str {
    match k {
        FindingKind::CoveredText => "covered-text",
        FindingKind::SemiCover => "semi-cover",
        FindingKind::ImageUnderCover => "image-under-cover",
        FindingKind::InvisibleText => "invisible-text",
        FindingKind::UnappliedRedact => "unapplied-redact",
        FindingKind::OldRevision => "old-revision",
        FindingKind::ThumbnailLeak => "thumbnail-leak",
    }
}

fn left_json(s: &mut String, l: &Left) {
    let f = &l.f;
    let _ = write!(
        s,
        "{{\"kind\":\"{}\",\"tier\":\"{}\",\"at\":[{:.2},{:.2},{:.2},{:.2}],\"glyphs\":{},\"what\":",
        kind_id(f.kind),
        if f.tier == Tier::Sure { "sure" } else { "check" },
        f.at.x0,
        f.at.y0,
        f.at.x1,
        f.at.y1,
        f.glyphs
    );
    match l.what {
        Some(w) => push_str(s, w),
        None => s.push_str("null"),
    }
    s.push('}');
}

fn boxes_json(s: &mut String, v: &[BBox]) {
    s.push('[');
    for (k, b) in v.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        let _ = write!(s, "[{:.1},{:.1},{:.1},{:.1}]", b.x0, b.y0, b.x1, b.y1);
    }
    s.push(']');
}

impl Report {
    /// Any finding at all.
    pub fn leaks(&self) -> usize {
        self.pages.iter().map(|p| p.left.len()).sum::<usize>() + self.old.len()
    }

    /// The report as JSON for the page: places, counts and kinds, no text.
    pub fn to_json(&self) -> String {
        let mut s = format!("{{\"ok\":{},\"revisions\":{},\"undecoded\":{},\"pages\":[", self.leaks() == 0, self.revisions, self.undecoded);
        for (k, p) in self.pages.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            let m = p.media;
            let _ = write!(s, "{{\"media\":[{:.2},{:.2},{:.2},{:.2}],\"truncated\":{},\"left\":[", m[0], m[1], m[2], m[3], p.truncated);
            for (j, l) in p.left.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                left_json(&mut s, l);
            }
            s.push_str("],\"glyphs\":");
            boxes_json(&mut s, &p.glyphs);
            s.push_str(",\"covers\":");
            boxes_json(&mut s, &p.covers);
            s.push_str(",\"images\":");
            boxes_json(&mut s, &p.images);
            s.push('}');
        }
        s.push_str("],\"old\":[");
        for (j, l) in self.old.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            left_json(&mut s, l);
        }
        s.push_str("]}");
        s
    }
}
