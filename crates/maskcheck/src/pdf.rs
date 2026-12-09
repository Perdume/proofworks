//! PDF pages: what a cover leaves behind, judged from the page's paint log.

use crate::image::{GrayBuf, Rect};
use crate::math::{ceil, floor, sqrt};
use alloc::vec::Vec;

/// An image's number in the caller's paint log (the same picture drawn
/// twice keeps its number).
pub type ImageId = u32;

/// A box on the page, in PDF points, y up.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BBox {
    /// Left.
    pub x0: f32,
    /// Bottom.
    pub y0: f32,
    /// Right.
    pub x1: f32,
    /// Top.
    pub y1: f32,
}

impl BBox {
    /// The empty box at the origin (findings that have no place on a page).
    pub const ZERO: BBox = BBox {
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    };

    /// A box from its corners in any order.
    pub fn new(a: f32, b: f32, c: f32, d: f32) -> BBox {
        BBox {
            x0: a.min(c),
            y0: b.min(d),
            x1: a.max(c),
            y1: b.max(d),
        }
    }

    fn w(&self) -> f64 {
        (self.x1 - self.x0).max(0.0) as f64
    }

    fn h(&self) -> f64 {
        (self.y1 - self.y0).max(0.0) as f64
    }

    fn area(&self) -> f64 {
        self.w() * self.h()
    }

    fn isect(&self, o: &BBox) -> BBox {
        BBox {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        }
    }

    fn inter(&self, o: &BBox) -> f64 {
        self.isect(o).area()
    }

    fn union(&self, o: &BBox) -> BBox {
        BBox {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// `self` holds `o` (0.1 pt slack) and is not the same box.
    fn contains(&self, o: &BBox) -> bool {
        self != o
            && self.x0 <= o.x0 + 0.1
            && self.y0 <= o.y0 + 0.1
            && self.x1 >= o.x1 - 0.1
            && self.y1 >= o.y1 - 0.1
    }

    fn shrink(&self, f: f32) -> BBox {
        let dx = (self.x1 - self.x0) * f;
        let dy = (self.y1 - self.y0) * f;
        BBox {
            x0: self.x0 + dx,
            y0: self.y0 + dy,
            x1: self.x1 - dx,
            y1: self.y1 - dy,
        }
    }

    fn finite(&self) -> bool {
        self.x0.is_finite() && self.y0.is_finite() && self.x1.is_finite() && self.y1.is_finite()
    }
}

/// Whether a glyph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphMode {
    /// Filled, stroked, or both (text render modes 0-2 and 4-6).
    Visible,
    /// Text render mode 3: there for search and copy, never drawn (the text
    /// layer an OCR program puts over a scan).
    Invisible,
}

/// One glyph: where it is and whether it is drawn. Never what it says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Glyph box in page space (advance width × the font's -0.2..0.8 em).
    pub bbox: BBox,
    /// Drawn or not.
    pub mode: GlyphMode,
}

/// One filled area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    /// Its box on the page, already cut to the clip (`W`/`W*`) in force.
    pub bbox: BBox,
    /// Fill opacity (`/ca`; a soft mask makes it at most 0.5).
    pub alpha: f32,
    /// Blend mode Normal (or Compatible).
    pub normal_blend: bool,
    /// Black, white or grey (RGB channels within 0.08 of each other).
    pub neutral: bool,
    /// The area is a rectangle that can hide something: see
    /// [`fills_from_path`]. Only these count as covers.
    pub rect: bool,
}

/// An image drawn on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageOp {
    /// Where the image's unit square lands on the page.
    pub bbox: BBox,
    /// The caller's number for the image, passed back to the pixel callback.
    pub id: ImageId,
    /// Width in pixels.
    pub w: u32,
    /// Height in pixels.
    pub h: u32,
}

/// One painting operation, in the order the page paints them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// A glyph.
    Glyph(Glyph),
    /// A filled area.
    Fill(Fill),
    /// An image.
    Image(ImageOp),
}

/// A page's paint log: glyphs, fills and images in paint order (form
/// XObjects flattened in place). What pdftext's paint-log output gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaintLog {
    /// The operations, first painted first.
    pub ops: Vec<Op>,
}

/// One subpath of a filled path, in page space.
#[derive(Clone, Debug, PartialEq)]
pub struct SubPath {
    /// Its points (`re` gives four, `m`/`l` give theirs; a curve adds its end point).
    pub pts: Vec<(f32, f32)>,
    /// A Bézier segment (`c`, `v`, `y`) is part of it.
    pub curved: bool,
}

/// The annotation types the checker looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotKind {
    /// Rectangle: a cover when it has an interior colour.
    Square,
    /// Polygon: a cover when it has an interior colour.
    Polygon,
    /// A redaction mark: only marks the area until it is applied.
    Redact,
    /// A highlighter: never a cover.
    Highlight,
    /// Anything else.
    Other,
}

/// One annotation of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Annot {
    /// `/Subtype`.
    pub subtype: AnnotKind,
    /// `/Rect`.
    pub rect: BBox,
    /// `/IC` as RGB (grey and CMYK converted); `None` when absent or empty.
    pub interior: Option<[f32; 3]>,
    /// `/CA`.
    pub ca: f32,
}

/// What was left behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FindingKind {
    /// Glyphs under an opaque cover painted after them: hidden on screen,
    /// still in the file for copy, search and text extraction.
    CoveredText,
    /// Glyphs under a semi-transparent cover: visible and extractable.
    SemiCover,
    /// An opaque rectangle over an image whose pixels under it are not one
    /// colour: the picture is still there.
    ImageUnderCover,
    /// Invisible glyphs (an OCR layer) over image pixels that were masked:
    /// the picture was cleaned, the text layer was not.
    InvisibleText,
    /// A Redact annotation that was never applied.
    UnappliedRedact,
    /// Text an earlier revision had and the last one does not.
    OldRevision,
    /// An EXIF thumbnail that shows what a cover hides.
    ThumbnailLeak,
}

/// How sure a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tier {
    /// The leak is certain.
    Sure,
    /// Likely, but a person should look (a coloured cover, a label on top,
    /// a background picture, pixels the caller could not decode).
    Check,
}

/// One finding: where and how many glyphs, never which.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finding {
    /// What was left behind.
    pub kind: FindingKind,
    /// How sure.
    pub tier: Tier,
    /// Where: the glyphs' box (text kinds), the cover over the image
    /// ([`FindingKind::ImageUnderCover`]), the annotation's rectangle
    /// ([`FindingKind::UnappliedRedact`]), or [`BBox::ZERO`].
    pub at: BBox,
    /// How many glyphs (0 for pixels).
    pub glyphs: u32,
}

/// The fills of one filled path, one per subpath, judged as P33 judges
/// covers. A subpath is a `rect` cover when its edges are all horizontal
/// or vertical (closing edge included, 0.5 pt slack), its shoelace area is
/// at least 98 % of its box (LibreOffice draws a rectangle as six points
/// from the middle of the bottom edge), it has no curve, it does not hold
/// another subpath of the same path (a frame: outer and inner rectangle),
/// and its box cut to `clip` is at least 2 pt each way. Inside a glyph clip
/// (text render modes 4-7: Hancom's gradient text and bands) nothing is a
/// cover, so the result is empty.
pub fn fills_from_path(
    subpaths: &[SubPath],
    clip: Option<BBox>,
    text_clip: bool,
    alpha: f32,
    normal_blend: bool,
    neutral: bool,
) -> Vec<Fill> {
    let mut out = Vec::new();
    if text_clip {
        return out;
    }
    let boxes: Vec<Option<BBox>> = subpaths.iter().map(|s| pts_box(&s.pts)).collect();
    for (k, s) in subpaths.iter().enumerate() {
        let Some(b) = boxes[k] else { continue };
        let bb = clip.map_or(b, |c| c.isect(&b));
        let frame = boxes
            .iter()
            .enumerate()
            .any(|(k2, o)| k2 != k && o.is_some_and(|o| b.contains(&o)));
        let rect = !s.curved && !frame && is_rect(&s.pts, &b) && bb.w() >= 2.0 && bb.h() >= 2.0;
        if bb.w() > 0.0 && bb.h() > 0.0 {
            out.push(Fill {
                bbox: bb,
                alpha,
                normal_blend,
                neutral,
                rect,
            });
        }
    }
    out
}

fn pts_box(p: &[(f32, f32)]) -> Option<BBox> {
    let first = p.first()?;
    let mut b = BBox {
        x0: first.0,
        y0: first.1,
        x1: first.0,
        y1: first.1,
    };
    for &(x, y) in p {
        b.x0 = b.x0.min(x);
        b.y0 = b.y0.min(y);
        b.x1 = b.x1.max(x);
        b.y1 = b.y1.max(y);
    }
    b.finite().then_some(b)
}

fn is_rect(p: &[(f32, f32)], b: &BBox) -> bool {
    let n = p.len();
    let mut twice = 0f64;
    for i in 0..n {
        let (a, c) = (p[i], p[(i + 1) % n]);
        if (a.0 - c.0).abs() >= 0.5 && (a.1 - c.1).abs() >= 0.5 {
            return false;
        }
        twice += a.0 as f64 * c.1 as f64 - c.0 as f64 * a.1 as f64;
    }
    crate::math::abs(twice) / 2.0 >= 0.98 * b.area()
}

/// A cover: a fill or a filled annotation, with when it was painted.
#[derive(Clone, Copy)]
struct Cover {
    order: usize,
    bbox: BBox,
    opaque: bool,
    semi: bool,
    neutral: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Cover(usize),
    Annot(usize),
    Image(usize),
}

/// The findings of one page. `px(id, rect)` returns the grey pixels of an
/// image's region (`rect` in the image's own pixels, top-left origin), or
/// `None` when the caller cannot decode that image; `page_area` is the
/// page's area in square points. The rules are P33's, fixed by the gate:
///
/// - a visible glyph with more than 60 % of its box under opaque fills
///   (alpha ≥ 0.99, Normal blend; filled Square/Polygon annotations count,
///   painted after everything) painted *after* it is [`FindingKind::CoveredText`]
///   (sure when the cover is black, white or grey); under semi-transparent
///   ones, [`FindingKind::SemiCover`]; under a Redact annotation,
///   [`FindingKind::UnappliedRedact`]. Highlight annotations are not covers.
/// - an opaque rectangle 90 % of which lies on an image (and that is less
///   than 90 % of it), over pixels that are not one colour (standard
///   deviation ≥ 2), is [`FindingKind::ImageUnderCover`]; sure when the
///   cover is neutral, no glyph is drawn on it later (a label) and the image
///   is less than 80 % of the page (not a background); otherwise, or when
///   the pixels are not available, check.
/// - an invisible glyph whose middle half lies on image pixels of one
///   colour is [`FindingKind::InvisibleText`] (the scan was masked, its OCR
///   layer was not); one under an opaque cover is covered text.
/// - every Redact annotation is reported, with the glyphs under it.
pub fn pdf_page(
    log: &PaintLog,
    annots: &[Annot],
    px: &dyn Fn(ImageId, Rect) -> Option<GrayBuf>,
    page_area: f32,
) -> Vec<Finding> {
    let ops = &log.ops;
    let mut covers: Vec<Cover> = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        if let Op::Fill(f) = op {
            if f.rect && f.bbox.finite() && f.bbox.area() > 0.0 {
                covers.push(cover_of(i, f.bbox, f.alpha, f.normal_blend, f.neutral));
            }
        }
    }
    let n = ops.len();
    for (k, a) in annots.iter().enumerate() {
        if matches!(a.subtype, AnnotKind::Square | AnnotKind::Polygon) && a.rect.finite() {
            if let Some(ic) = a.interior {
                let neutral = ic.iter().cloned().fold(f32::MIN, f32::max)
                    - ic.iter().cloned().fold(f32::MAX, f32::min)
                    < 0.08;
                covers.push(cover_of(n + k, a.rect, a.ca, true, neutral));
            }
        }
    }
    let redacts: Vec<(usize, BBox)> = annots
        .iter()
        .enumerate()
        .filter(|(_, a)| a.subtype == AnnotKind::Redact && a.rect.finite())
        .map(|(k, a)| (k, a.rect))
        .collect();
    let images: Vec<(usize, ImageOp)> = ops
        .iter()
        .enumerate()
        .filter_map(|(i, o)| {
            if let Op::Image(m) = o {
                Some((i, *m))
            } else {
                None
            }
        })
        .collect();

    let mut groups: Vec<(FindingKind, Key, Finding)> = Vec::new();
    let mut add = |kind: FindingKind, key: Key, tier: Tier, at: BBox, glyphs: u32| {
        if let Some(g) = groups.iter_mut().find(|g| g.0 == kind && g.1 == key) {
            g.2.at = g.2.at.union(&at);
            g.2.glyphs += glyphs;
        } else {
            groups.push((
                kind,
                key,
                Finding {
                    kind,
                    tier,
                    at,
                    glyphs,
                },
            ));
        }
    };
    let mut flat_cache: Vec<((usize, [i64; 4]), Option<bool>)> = Vec::new();
    let mut flat = |img_i: usize, m: &ImageOp, r: &BBox| -> Option<bool> {
        let pr = pixel_rect(m, r)?;
        let key = (img_i, [pr.x as i64, pr.y as i64, pr.w as i64, pr.h as i64]);
        if let Some((_, v)) = flat_cache.iter().find(|(k, _)| *k == key) {
            return *v;
        }
        let v = px(m.id, pr).and_then(|g| one_colour(&g, pr));
        flat_cache.push((key, v));
        v
    };

    for (i, op) in ops.iter().enumerate() {
        let Op::Glyph(g) = op else { continue };
        if !g.bbox.finite() {
            continue;
        }
        let ga = if g.bbox.area() > 0.0 {
            g.bbox.area()
        } else {
            1.0
        };
        if g.mode == GlyphMode::Invisible {
            let mut hit = false;
            for (j, (_, m)) in images.iter().enumerate() {
                if g.bbox.inter(&m.bbox) > 0.6 * ga
                    && flat(j, m, &g.bbox.shrink(0.25)) == Some(true)
                {
                    add(
                        FindingKind::InvisibleText,
                        Key::Image(j),
                        Tier::Sure,
                        g.bbox,
                        1,
                    );
                    hit = true;
                    break;
                }
            }
            if !hit {
                if let Some((c, _)) = covered(&g.bbox, ga, i, &covers, |c| c.opaque) {
                    let tier = if covers[c].neutral {
                        Tier::Sure
                    } else {
                        Tier::Check
                    };
                    add(FindingKind::CoveredText, Key::Cover(c), tier, g.bbox, 1);
                }
            }
            continue;
        }
        if let Some((c, _)) = covered(&g.bbox, ga, i, &covers, |c| c.opaque) {
            let tier = if covers[c].neutral {
                Tier::Sure
            } else {
                Tier::Check
            };
            add(FindingKind::CoveredText, Key::Cover(c), tier, g.bbox, 1);
        } else if let Some((c, _)) = covered(&g.bbox, ga, i, &covers, |c| c.semi) {
            add(FindingKind::SemiCover, Key::Cover(c), Tier::Sure, g.bbox, 1);
        } else if let Some(&(k, r)) = redacts.iter().find(|(_, r)| g.bbox.inter(r) > 0.6 * ga) {
            add(
                FindingKind::UnappliedRedact,
                Key::Annot(k),
                Tier::Sure,
                r,
                1,
            );
        }
    }
    for &(k, r) in &redacts {
        add(
            FindingKind::UnappliedRedact,
            Key::Annot(k),
            Tier::Sure,
            r,
            0,
        );
    }
    for (j, &(i, m)) in images.iter().enumerate() {
        let ia = m.bbox.area();
        if !m.bbox.finite() || ia <= 0.0 {
            continue;
        }
        for (c, f) in covers.iter().enumerate() {
            if f.order <= i || !f.opaque {
                continue;
            }
            let fa = f.bbox.area();
            if !(m.bbox.inter(&f.bbox) > 0.9 * fa && fa < 0.9 * ia) {
                continue;
            }
            let pixels = flat(j, &m, &f.bbox);
            if pixels == Some(true) {
                continue;
            }
            let label = ops.iter().enumerate().any(|(k, o)| {
                k > f.order
                    && matches!(o, Op::Glyph(gl) if gl.mode == GlyphMode::Visible && gl.bbox.inter(&f.bbox) > 0.5 * gl.bbox.area())
            });
            let sure = pixels == Some(false) && f.neutral && !label && ia < 0.8 * page_area as f64;
            add(
                FindingKind::ImageUnderCover,
                Key::Cover(c),
                if sure { Tier::Sure } else { Tier::Check },
                f.bbox.isect(&m.bbox),
                0,
            );
        }
    }
    groups.into_iter().map(|g| g.2).collect()
}

fn cover_of(order: usize, bbox: BBox, alpha: f32, normal: bool, neutral: bool) -> Cover {
    Cover {
        order,
        bbox,
        opaque: normal && alpha >= 0.99,
        semi: (normal && (0.05..0.99).contains(&alpha)) || (!normal && neutral && alpha >= 0.05),
        neutral,
    }
}

/// The cover that hides most of glyph box `g` painted after `order`, if the
/// union of those covers hides more than 60 % of it.
fn covered(
    g: &BBox,
    ga: f64,
    order: usize,
    covers: &[Cover],
    pick: impl Fn(&Cover) -> bool,
) -> Option<(usize, f64)> {
    let mut parts: Vec<BBox> = Vec::new();
    let mut best: Option<(usize, f64)> = None;
    let mut sum = 0f64;
    for (c, cv) in covers.iter().enumerate() {
        if cv.order <= order || !pick(cv) {
            continue;
        }
        let i = g.isect(&cv.bbox);
        let a = i.area();
        if a <= 0.0 {
            continue;
        }
        sum += a;
        parts.push(i);
        if best.is_none_or(|b| a > b.1) {
            best = Some((c, a));
        }
    }
    let best = best?;
    if sum <= 0.6 * ga {
        return None; // the union is no more than the sum
    }
    let union = if best.1 > 0.6 * ga || parts.len() > 64 {
        sum.min(ga)
    } else {
        union_area(&parts)
    };
    (union > 0.6 * ga).then_some(best)
}

/// Area of a union of boxes (coordinate compression over x).
fn union_area(r: &[BBox]) -> f64 {
    let mut xs: Vec<f32> = r.iter().flat_map(|b| [b.x0, b.x1]).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    xs.dedup();
    let mut total = 0f64;
    for w in xs.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b <= a {
            continue;
        }
        let mut ys: Vec<(f32, f32)> = r
            .iter()
            .filter(|q| q.x0 <= a && q.x1 >= b)
            .map(|q| (q.y0, q.y1))
            .collect();
        ys.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(core::cmp::Ordering::Equal));
        let mut cov = 0f64;
        let mut cur: Option<(f32, f32)> = None;
        for (y0, y1) in ys {
            match cur {
                Some((c0, c1)) if y0 <= c1 => cur = Some((c0, c1.max(y1))),
                Some((c0, c1)) => {
                    cov += (c1 - c0) as f64;
                    cur = Some((y0, y1));
                }
                None => cur = Some((y0, y1)),
            }
        }
        if let Some((c0, c1)) = cur {
            cov += (c1 - c0) as f64;
        }
        total += cov * (b - a) as f64;
    }
    total
}

/// The image pixels under page box `r` (top-left origin), cut to the image.
fn pixel_rect(m: &ImageOp, r: &BBox) -> Option<Rect> {
    let (bw, bh) = (m.bbox.w(), m.bbox.h());
    if bw <= 0.0 || bh <= 0.0 || m.w == 0 || m.h == 0 || !r.finite() {
        return None;
    }
    let sx = m.w as f64 / bw;
    let sy = m.h as f64 / bh;
    let cl = |v: f64, hi: u32| -> u32 { v.max(0.0).min(hi as f64) as u32 };
    let x0 = cl(floor((r.x0 - m.bbox.x0) as f64 * sx), m.w);
    let x1 = cl(ceil((r.x1 - m.bbox.x0) as f64 * sx), m.w);
    let y0 = cl(floor((m.bbox.y1 - r.y1) as f64 * sy), m.h);
    let y1 = cl(ceil((m.bbox.y1 - r.y0) as f64 * sy), m.h);
    (x1 > x0 && y1 > y0).then_some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// One colour: the standard deviation inside (1 px border left out when
/// there is room) below 2. `None` when the callback's pixels do not match.
fn one_colour(g: &GrayBuf, want: Rect) -> Option<bool> {
    if g.w != want.w as usize || g.h != want.h as usize || g.px.len() != g.w * g.h {
        return None;
    }
    let (x0, y0, x1, y1) = if g.w > 2 && g.h > 2 {
        (1, 1, g.w - 1, g.h - 1)
    } else {
        (0, 0, g.w, g.h)
    };
    let (mut s, mut ss) = (0f64, 0f64);
    for y in y0..y1 {
        for x in x0..x1 {
            let v = g.px[y * g.w + x] as f64;
            s += v;
            ss += v * v;
        }
    }
    let n = ((x1 - x0) * (y1 - y0)) as f64;
    let m = s / n;
    Some(sqrt((ss / n - m * m).max(0.0)) < 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn union_counts_overlap_once() {
        let a = BBox::new(0.0, 0.0, 10.0, 10.0);
        let b = BBox::new(5.0, 0.0, 15.0, 10.0);
        assert_eq!(union_area(&[a, b]), 150.0);
        assert_eq!(union_area(&[a, a]), 100.0);
        assert_eq!(union_area(&[a, BBox::new(20.0, 20.0, 21.0, 21.0)]), 101.0);
    }

    #[test]
    fn path_rules() {
        let sq = |x0: f32, y0: f32, x1: f32, y1: f32| SubPath {
            pts: vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
            curved: false,
        };
        // LibreOffice: six points from the middle of the bottom edge
        let lo = SubPath {
            pts: vec![
                (50.0, 0.0),
                (100.0, 0.0),
                (100.0, 20.0),
                (0.0, 20.0),
                (0.0, 0.0),
                (50.0, 0.0),
            ],
            curved: false,
        };
        assert!(fills_from_path(&[lo], None, false, 1.0, true, true)[0].rect);
        // a frame: outer and inner rectangle in one path
        let f = fills_from_path(
            &[sq(0.0, 0.0, 100.0, 50.0), sq(2.0, 2.0, 98.0, 48.0)],
            None,
            false,
            1.0,
            true,
            true,
        );
        assert!(!f[0].rect && f[1].rect);
        // a diamond is not a rectangle
        let d = SubPath {
            pts: vec![(10.0, 0.0), (20.0, 10.0), (10.0, 20.0), (0.0, 10.0)],
            curved: false,
        };
        assert!(!fills_from_path(&[d], None, false, 1.0, true, true)[0].rect);
        // an L shape: axis-parallel but its area is 75 % of its box
        let l = SubPath {
            pts: vec![
                (0.0, 0.0),
                (20.0, 0.0),
                (20.0, 10.0),
                (10.0, 10.0),
                (10.0, 20.0),
                (0.0, 20.0),
            ],
            curved: false,
        };
        assert!(!fills_from_path(&[l], None, false, 1.0, true, true)[0].rect);
        // thinner than 2 pt after the clip
        let c = fills_from_path(
            &[sq(0.0, 0.0, 100.0, 50.0)],
            Some(BBox::new(0.0, 0.0, 1.5, 100.0)),
            false,
            1.0,
            true,
            true,
        );
        assert!(!c[0].rect);
        // inside a glyph clip nothing is a fill
        assert!(
            fills_from_path(&[sq(0.0, 0.0, 100.0, 50.0)], None, true, 1.0, true, true).is_empty()
        );
        // a curve
        let mut cu = sq(0.0, 0.0, 10.0, 10.0);
        cu.curved = true;
        assert!(!fills_from_path(&[cu], None, false, 1.0, true, true)[0].rect);
    }
}
