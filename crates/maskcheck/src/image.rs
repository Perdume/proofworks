//! Photos: how a box was covered, where covered boxes are, and whether an
//! EXIF thumbnail still shows what was there before.

use crate::math::{round, sqrt};
use alloc::vec;
use alloc::vec::Vec;

/// Grey pixels, row by row, one byte each (`px.len() == w * h`). Decoding
/// (JPEG, PNG, a canvas) is the caller's; luma .299/.587/.114 is what the
/// gate's fixtures use.
#[derive(Clone, Copy, Debug)]
pub struct Gray<'a> {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// `w * h` bytes, top row first.
    pub px: &'a [u8],
}

impl<'a> Gray<'a> {
    /// `None` when `px` is not exactly `w * h` bytes.
    pub fn new(w: usize, h: usize, px: &'a [u8]) -> Option<Self> {
        (w.checked_mul(h)? == px.len()).then_some(Gray { w, h, px })
    }

    fn valid(&self) -> bool {
        self.w
            .checked_mul(self.h)
            .is_some_and(|n| n <= self.px.len())
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> u8 {
        self.px[y * self.w + x]
    }
}

/// Owned grey pixels (what an image callback returns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrayBuf {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// `w * h` bytes, top row first.
    pub px: Vec<u8>,
}

impl GrayBuf {
    /// A borrowed view.
    pub fn view(&self) -> Gray<'_> {
        Gray {
            w: self.w,
            h: self.h,
            px: &self.px,
        }
    }
}

/// A box in pixels: `x`, `y` is the top-left pixel inside the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rect {
    /// Left column.
    pub x: u32,
    /// Top row.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

impl Rect {
    /// A box from its corner and size.
    pub const fn new(x: u32, y: u32, w: u32, h: u32) -> Rect {
        Rect { x, y, w, h }
    }

    fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }

    fn end(&self) -> (u64, u64) {
        (self.x as u64 + self.w as u64, self.y as u64 + self.h as u64)
    }

    fn inter(&self, o: &Rect) -> u64 {
        let (x0, y0) = (self.x.max(o.x) as u64, self.y.max(o.y) as u64);
        let (x1, y1) = (self.end().0.min(o.end().0), self.end().1.min(o.end().1));
        if x1 <= x0 || y1 <= y0 {
            0
        } else {
            (x1 - x0) * (y1 - y0)
        }
    }

    /// Overlapping, or apart by at most `gap` pixels.
    fn touches(&self, o: &Rect, gap: u32) -> bool {
        let g = gap as u64;
        (self.x as u64) <= o.end().0 + g
            && (o.x as u64) <= self.end().0 + g
            && (self.y as u64) <= o.end().1 + g
            && (o.y as u64) <= self.end().1 + g
    }

    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = (self.end().0.max(o.end().0), self.end().1.max(o.end().1));
        Rect::new(x, y, (x1 - x as u64) as u32, (y1 - y as u64) as u32)
    }

    /// The share of `self` that lies in `o`.
    fn inside_share(&self, o: &Rect) -> f64 {
        if self.area() == 0 {
            0.0
        } else {
            self.inter(o) as f64 / self.area() as f64
        }
    }

    fn iou(&self, o: &Rect) -> f64 {
        let i = self.inter(o) as f64;
        if i == 0.0 {
            0.0
        } else {
            i / ((self.area() + o.area()) as f64 - i)
        }
    }
}

/// How flat the inside of an opaque box can be and still be called opaque:
/// the largest standard deviation of its grey values (2 px border left out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseFloor(pub f32);

impl NoiseFloor {
    /// JPEG at quality 50-95: P32 measured 0.23-0.95 for opaque black and
    /// 1.76 for a 98 % semi-transparent cover, so 1.3 separates them.
    pub const JPEG: NoiseFloor = NoiseFloor(1.3);
    /// A lossless image (PNG, a screenshot): any variation inside is left-over
    /// content, so only a box of one single grey value is opaque.
    pub const LOSSLESS: NoiseFloor = NoiseFloor(0.0);
}

impl Default for NoiseFloor {
    fn default() -> Self {
        NoiseFloor::JPEG
    }
}

/// How a box was covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxKind {
    /// One flat colour: nothing of what was under it is left in the pixels.
    Opaque {
        /// The grey value of the fill.
        luma: u8,
    },
    /// The whole box tinted but the detail still there (a highlighter pen, a
    /// translucent shape): recoverable by stretching the contrast.
    SemiTransparent,
    /// Flat blocks with steps on a grid: recoverable by matching candidates.
    Mosaic {
        /// Block size in pixels.
        block: u16,
    },
    /// No sharp detail but still shading: recoverable by matching candidates.
    Blurred,
    /// Nothing done to the box (or nothing this checker recognises).
    NotMasked,
}

impl BoxKind {
    /// Only an opaque fill is a safe mask.
    pub fn is_opaque(&self) -> bool {
        matches!(self, BoxKind::Opaque { .. })
    }
}

/// [`box_verdict`] with the measurements behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxReport {
    /// The verdict.
    pub kind: BoxKind,
    /// Standard deviation of grey values inside (2 px border left out).
    pub inner_std: f32,
    /// Mean |Laplacian| inside divided by `inner_std` (sharp detail ~0.6,
    /// blur below 0.25).
    pub sharpness: f32,
    /// Median grey value 3-5 px outside the box, if the box is not at the
    /// image's edge on every side.
    pub around: Option<u8>,
    /// 5th and 95th percentile of grey values inside.
    pub inner_p5_p95: (u8, u8),
    /// Mosaic grid found along x and y (block size), if any.
    pub grid: (Option<u16>, Option<u16>),
}

/// Lowest step (grey levels) between the inside and the outside for a tint.
const TINT: i32 = 12;
/// Below this sharpness a box with detail counts as blurred.
const BLUR_SHARPNESS: f64 = 0.25;

/// How the box `r` of `img` was covered. Only [`BoxKind::Opaque`] is safe;
/// the other kinds are named so the user can be told why, and a wrong kind
/// among them still says "not opaque". `r` must be the covered rectangle
/// itself (a box much larger than the cover is not opaque).
pub fn box_verdict(img: &Gray, r: Rect, q: NoiseFloor) -> BoxKind {
    box_report(img, r, q).kind
}

fn clamp(img: &Gray, r: Rect) -> Option<(usize, usize, usize, usize)> {
    let x0 = (r.x as usize).min(img.w);
    let y0 = (r.y as usize).min(img.h);
    let x1 = (r.x as usize).saturating_add(r.w as usize).min(img.w);
    let y1 = (r.y as usize).saturating_add(r.h as usize).min(img.h);
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// [`box_verdict`] and its measurements.
pub fn box_report(img: &Gray, r: Rect, q: NoiseFloor) -> BoxReport {
    let empty = BoxReport {
        kind: BoxKind::NotMasked,
        inner_std: 0.0,
        sharpness: 0.0,
        around: None,
        inner_p5_p95: (0, 0),
        grid: (None, None),
    };
    if !img.valid() {
        return empty;
    }
    let Some((x0, y0, x1, y1)) = clamp(img, r) else {
        return empty;
    };
    // the inside, 2 px border left out (JPEG rings at the cover's edge)
    let (ix0, iy0, ix1, iy1) = if x1 - x0 > 4 && y1 - y0 > 4 {
        (x0 + 2, y0 + 2, x1 - 2, y1 - 2)
    } else {
        (x0, y0, x1, y1)
    };
    let mut hist = [0u32; 256];
    let (mut s, mut ss) = (0f64, 0f64);
    for y in iy0..iy1 {
        for x in ix0..ix1 {
            let v = img.at(x, y);
            hist[v as usize] += 1;
            s += v as f64;
            ss += (v as f64) * (v as f64);
        }
    }
    let n = ((ix1 - ix0) * (iy1 - iy0)) as f64;
    let mean = s / n;
    let var = (ss / n - mean * mean).max(0.0);
    let std = sqrt(var);
    let p5 = percentile(&hist, n as u64, 5);
    let p95 = percentile(&hist, n as u64, 95);
    let around = ring_median(img, x0, y0, x1, y1);
    // mean |4p - neighbours| over the inside's interior
    let mut lap = 0f64;
    let mut ln = 0u64;
    if ix1 - ix0 > 2 && iy1 - iy0 > 2 {
        for y in iy0 + 1..iy1 - 1 {
            for x in ix0 + 1..ix1 - 1 {
                let c = 4 * img.at(x, y) as i32
                    - img.at(x - 1, y) as i32
                    - img.at(x + 1, y) as i32
                    - img.at(x, y - 1) as i32
                    - img.at(x, y + 1) as i32;
                lap += c.unsigned_abs() as f64;
                ln += 1;
            }
        }
    }
    let sharp = if ln > 0 && std > 0.0 {
        lap / ln as f64 / std
    } else {
        0.0
    };
    let grid = mosaic_grid(img, x0, y0, x1, y1);
    let floor = q.0.max(0.0) as f64;
    let kind = if var <= floor * floor + 1e-9 {
        BoxKind::Opaque {
            luma: round(mean) as u8,
        }
    } else if let (Some(nx), Some(ny)) = grid {
        BoxKind::Mosaic { block: nx.max(ny) }
    } else if sharp < BLUR_SHARPNESS {
        BoxKind::Blurred
    } else if around.is_some_and(|a| p95 as i32 + TINT <= a as i32 || p5 as i32 >= a as i32 + TINT)
    {
        BoxKind::SemiTransparent
    } else {
        BoxKind::NotMasked
    };
    BoxReport {
        kind,
        inner_std: std as f32,
        sharpness: sharp as f32,
        around,
        inner_p5_p95: (p5, p95),
        grid,
    }
}

fn percentile(hist: &[u32; 256], n: u64, p: u64) -> u8 {
    if n == 0 {
        return 0;
    }
    let want = (n * p).div_ceil(100).max(1);
    let mut acc = 0u64;
    for (v, &c) in hist.iter().enumerate() {
        acc += c as u64;
        if acc >= want {
            return v as u8;
        }
    }
    255
}

/// Median grey value of the band 3-5 px outside the box, where it exists.
fn ring_median(img: &Gray, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<u8> {
    let mut hist = [0u32; 256];
    let mut n = 0u64;
    let mut add = |x: usize, y: usize| {
        hist[img.at(x, y) as usize] += 1;
        n += 1;
    };
    for d in 3..=5usize {
        if y0 >= d {
            (x0..x1).for_each(|x| add(x, y0 - d));
        }
        if y1 - 1 + d < img.h {
            (x0..x1).for_each(|x| add(x, y1 - 1 + d));
        }
        if x0 >= d {
            (y0..y1).for_each(|y| add(x0 - d, y));
        }
        if x1 - 1 + d < img.w {
            (y0..y1).for_each(|y| add(x1 - 1 + d, y));
        }
    }
    (n > 0).then(|| percentile(&hist, n, 50))
}

/// The mosaic block size along x and along y, if the box's detail sits on a
/// grid: most of the step energy on every n-th boundary, little between.
fn mosaic_grid(
    img: &Gray,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> (Option<u16>, Option<u16>) {
    let (w, h) = (x1 - x0, y1 - y0);
    let mut dx = vec![0f64; w.saturating_sub(1)];
    let mut dy = vec![0f64; h.saturating_sub(1)];
    for y in y0..y1 {
        for x in x0..x1 {
            let v = img.at(x, y) as i32;
            if x + 1 < x1 {
                dx[x - x0] += (img.at(x + 1, y) as i32 - v).unsigned_abs() as f64;
            }
            if y + 1 < y1 {
                dy[y - y0] += (img.at(x, y + 1) as i32 - v).unsigned_abs() as f64;
            }
        }
    }
    dx.iter_mut().for_each(|v| *v /= h as f64);
    dy.iter_mut().for_each(|v| *v /= w as f64);
    (grid_axis(&dx).map(|g| g.0), grid_axis(&dy).map(|g| g.0))
}

/// For a profile of mean |step| at each boundary (boundary k lies between
/// pixel k and k+1), the mosaic grid: a period n and offset whose lines
/// nearly all carry a step (at least 80 % of them reach a quarter of their
/// mean, which is at least 6 grey levels and 4 times the mean elsewhere)
/// while few boundaries between them do (at most 1 in 12). Fewest strong
/// boundaries off the grid wins (a multiple of the block leaves true lines
/// off its grid, a divisor leaves weak lines on it), then the smaller n.
/// Returns `(n, k of the first line)`.
fn grid_axis(p: &[f64]) -> Option<(u16, usize)> {
    let len = p.len();
    if len < 6 {
        return None;
    }
    let maxn = (len / 2).min(64);
    let mut best: Option<(usize, usize, usize)> = None; // strong off-grid, n, offset
    for n in 3..=maxn {
        let (mut on_sum, mut bo, mut bc) = (-1f64, 0usize, 0usize);
        for o in 0..n {
            let (mut s, mut c) = (0f64, 0usize);
            let mut k = o;
            while k < len {
                s += p[k];
                c += 1;
                k += n;
            }
            if s > on_sum {
                on_sum = s;
                bo = o;
                bc = c;
            }
        }
        if bc < 2 {
            continue;
        }
        let on_mean = on_sum / bc as f64;
        let total: f64 = p.iter().sum();
        let off_mean = (total - on_sum) / (len - bc).max(1) as f64;
        if on_mean < 6.0 || on_mean < 4.0 * off_mean {
            continue;
        }
        let t = (0.25 * on_mean).max(3.0);
        let (mut strong_on, mut strong_off) = (0usize, 0usize);
        for (k, &v) in p.iter().enumerate() {
            if v >= t {
                if k % n == bo {
                    strong_on += 1
                } else {
                    strong_off += 1
                }
            }
        }
        if strong_on * 5 < bc * 4 || strong_off * 12 > len - bc {
            continue;
        }
        if best.is_none_or(|b| strong_off < b.0) {
            best = Some((strong_off, n, bo));
        }
    }
    best.map(|(_, n, o)| (n as u16, o))
}

/// Candidate covered boxes in a photo nobody marked: rectangles whose four
/// sides are straight steps (opaque fills; semi-transparent covers that
/// darken or lighten by half or more) and mosaic areas (blocks on a grid),
/// each with its [`box_verdict`]. Blurred boxes have no sharp sides and are
/// not found here: ask the user to mark them and call [`box_verdict`]. Flat
/// rectangles that were never covers (a plain button, a printed field) come
/// back as [`BoxKind::Opaque`] too, which is harmless: opaque is safe.
pub fn find_boxes(img: &Gray) -> Vec<(Rect, BoxKind)> {
    if !img.valid() || img.w < 16 || img.h < 12 {
        return Vec::new();
    }
    let mut out: Vec<(Rect, BoxKind)> = Vec::new();
    for r in edge_rects(img).into_iter().chain(mosaic_areas(img)) {
        // judged 1 px inside what was found: a side found 1 px out would
        // bring JPEG ringing into an opaque box's inside
        let inner = if r.w > 8 && r.h > 8 {
            Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2)
        } else {
            r
        };
        let rep = box_report(img, inner, NoiseFloor::JPEG);
        // a cover that is not opaque is at least a short word: smaller
        // boxes of that kind are the holes and gaps of glyphs
        let big = r.w >= 20 && r.h >= 12;
        let keep = match rep.kind {
            BoxKind::Opaque { .. } => true,
            BoxKind::Mosaic { .. } | BoxKind::Blurred => big,
            BoxKind::SemiTransparent => big && strong_tint(&rep),
            BoxKind::NotMasked => false,
        };
        if keep && !out.iter().any(|(o, _)| o.iou(&r) > 0.6) {
            out.push((r, rep.kind));
        }
    }
    // one mosaic area comes back as many pieces (its blocks make straight
    // edges too): join touching mosaic pieces, then drop what lies inside one
    loop {
        let mut joined = false;
        'scan: for i in 0..out.len() {
            for j in i + 1..out.len() {
                let (a, b) = (out[i], out[j]);
                let near = match (a.1, b.1) {
                    (BoxKind::Mosaic { block: m }, BoxKind::Mosaic { block: n }) => {
                        a.0.touches(&b.0, 2 * m.max(n) as u32)
                    }
                    _ => false,
                };
                if near {
                    let u = a.0.union(&b.0);
                    out[i] = (u, box_verdict(img, u, NoiseFloor::JPEG));
                    out.remove(j);
                    joined = true;
                    break 'scan;
                }
            }
        }
        if !joined {
            break;
        }
    }
    // pieces inside a larger cover that is not opaque (the gaps between
    // glyphs under a tint, blocks of a mosaic) are that cover
    let big: Vec<Rect> = out
        .iter()
        .filter(|(_, k)| !k.is_opaque())
        .map(|(r, _)| *r)
        .collect();
    out.retain(|(r, _)| {
        !big.iter()
            .any(|b| b.area() > r.area() && r.inside_share(b) > 0.5)
    });
    out.sort_by_key(|(r, _)| (r.y, r.x));
    out
}

/// A semi-transparent cover strong enough to look like a cover at all: the
/// inside's brightest pixels at most half the way to black (or its darkest
/// at least half the way to white) of what is around it. A photo inset in a
/// card is darker than the card but not this uniformly.
fn strong_tint(r: &BoxReport) -> bool {
    let Some(a) = r.around else { return false };
    let (p5, p95) = (r.inner_p5_p95.0 as i32, r.inner_p5_p95.1 as i32);
    let a = a as i32;
    2 * p95 <= a || 2 * p5 >= a + 255
}

/// Straight step along one boundary: a run of rows (for a vertical side) or
/// columns (for a horizontal side).
#[derive(Clone, Copy, Debug)]
struct Run {
    at: usize,
    lo: usize,
    hi: usize, // exclusive
    sign: i8,
}

const STEP: i32 = 24; // two pixels each side, so a 12-level step
const MIN_SIDE: usize = 8;

/// `p[a] + p[a+1] - p[a-1] - p[a-2]` across the boundary before `a`.
fn vstep(img: &Gray, x: usize, y: usize) -> i32 {
    img.at(x, y) as i32 + img.at(x + 1, y) as i32
        - img.at(x - 1, y) as i32
        - img.at(x - 2, y) as i32
}

fn hstep(img: &Gray, x: usize, y: usize) -> i32 {
    img.at(x, y) as i32 + img.at(x, y + 1) as i32
        - img.at(x, y - 1) as i32
        - img.at(x, y - 2) as i32
}

/// Runs of strong steps along every boundary line (`vertical`: the line
/// before column `at`, running over rows).
fn runs(img: &Gray, vertical: bool) -> Vec<Run> {
    let (lines, along) = if vertical {
        (img.w, img.h)
    } else {
        (img.h, img.w)
    };
    let step = |line: usize, t: usize| {
        if vertical {
            vstep(img, line, t)
        } else {
            hstep(img, t, line)
        }
    };
    let mut all: Vec<Run> = Vec::new();
    if lines < 4 {
        return all;
    }
    for line in 2..lines - 1 {
        let mut t = 0;
        while t < along {
            // a point is an edge when the step is strong and nearly as strong
            // as across the neighbouring lines (JPEG smears a step over 3 lines)
            let edge = |t: usize| -> i8 {
                let s = step(line, t);
                if s.abs() < STEP {
                    return 0;
                }
                let l = if line > 2 { step(line - 1, t).abs() } else { 0 };
                let r = if line + 2 < lines {
                    step(line + 1, t).abs()
                } else {
                    0
                };
                if 5 * s.abs() >= 4 * l.max(r) {
                    s.signum() as i8
                } else {
                    0
                }
            };
            let sg = edge(t);
            if sg == 0 {
                t += 1;
                continue;
            }
            let lo = t;
            let mut hi = t + 1;
            let mut gap = 0;
            let mut u = t + 1;
            while u < along && gap <= 4 {
                if edge(u) == sg {
                    hi = u + 1;
                    gap = 0;
                } else {
                    gap += 1;
                }
                u += 1;
            }
            if hi - lo >= MIN_SIDE {
                all.push(Run {
                    at: line,
                    lo,
                    hi,
                    sign: sg,
                });
            }
            t = hi.max(t + 1);
        }
    }
    all
}

fn edge_rects(img: &Gray) -> Vec<Rect> {
    let vr = runs(img, true);
    let hr = runs(img, false);
    if vr.len() > 20_000 || hr.len() > 20_000 {
        return Vec::new(); // a texture, not covers
    }
    // horizontal coverage lookup: for row y, the runs on it
    let mut by_row: Vec<Vec<usize>> = vec![Vec::new(); img.h + 1];
    for (i, r) in hr.iter().enumerate() {
        by_row[r.at].push(i);
    }
    let covered = |y: usize, x0: usize, x1: usize, sign: i8| -> f64 {
        // best of the rows y-1..=y+1: share of [x0, x1) under runs of this sign
        let mut best = 0f64;
        for yy in y.saturating_sub(1)..=(y + 1).min(img.h) {
            let mut c = 0usize;
            for &i in &by_row[yy] {
                let r = &hr[i];
                if r.sign == sign {
                    let a = r.lo.max(x0);
                    let b = r.hi.min(x1);
                    if b > a {
                        c += b - a;
                    }
                }
            }
            best = best.max(c as f64 / (x1 - x0) as f64);
        }
        best
    };
    let mut out: Vec<Rect> = Vec::new();
    let mut idx: Vec<usize> = (0..vr.len()).collect();
    idx.sort_by_key(|&i| vr[i].at);
    for (a, &li) in idx.iter().enumerate() {
        let l = vr[li];
        for &ri in &idx[a + 1..] {
            let r = vr[ri];
            if r.at < l.at + 12 || r.sign != -l.sign {
                continue;
            }
            if l.lo.abs_diff(r.lo) > 3 || l.hi.abs_diff(r.hi) > 3 {
                continue;
            }
            let y0 = l.lo.max(r.lo);
            let y1 = l.hi.min(r.hi);
            if y1 < y0 + MIN_SIDE {
                continue;
            }
            // inside darker: steps go down entering (left, top) and up leaving
            let (x0, x1) = (l.at, r.at);
            let inner = (x0 + 2, x1.saturating_sub(2));
            if inner.1 <= inner.0 {
                continue;
            }
            if covered(y0, inner.0, inner.1, l.sign) < 0.75
                || covered(y1, inner.0, inner.1, r.sign) < 0.75
            {
                continue;
            }
            let rect = Rect::new(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
            if !out.iter().any(|o| o.iou(&rect) > 0.8) {
                out.push(rect);
            }
            if out.len() > 4096 {
                return out;
            }
        }
    }
    out
}

/// Areas whose windows show a mosaic grid with one block size and phase.
fn mosaic_areas(img: &Gray) -> Vec<Rect> {
    const W: usize = 48;
    const S: usize = 8;
    if img.w < W || img.h < W {
        return Vec::new();
    }
    let nx = (img.w - W) / S + 1;
    let ny = (img.h - W) / S + 1;
    // per window: (n, phase x, phase y)
    let mut cell: Vec<Option<(u16, u16, u16)>> = vec![None; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            let (x0, y0) = (i * S, j * S);
            let (x1, y1) = (x0 + W, y0 + W);
            let mut dx = [0f64; W - 1];
            let mut dy = [0f64; W - 1];
            for y in y0..y1 {
                for x in x0..x1 {
                    let v = img.at(x, y) as i32;
                    if x + 1 < x1 {
                        dx[x - x0] += (img.at(x + 1, y) as i32 - v).unsigned_abs() as f64;
                    }
                    if y + 1 < y1 {
                        dy[y - y0] += (img.at(x, y + 1) as i32 - v).unsigned_abs() as f64;
                    }
                }
            }
            dx.iter_mut()
                .chain(dy.iter_mut())
                .for_each(|v| *v /= W as f64);
            if let (Some((a, ox)), Some((b, oy))) = (grid_axis(&dx), grid_axis(&dy)) {
                if a == b && a >= 4 {
                    let n = a as usize;
                    cell[j * nx + i] =
                        Some((a, ((x0 + ox + 1) % n) as u16, ((y0 + oy + 1) % n) as u16));
                }
            }
        }
    }
    let mut seen = vec![false; nx * ny];
    let mut out = Vec::new();
    for start in 0..nx * ny {
        let Some(key) = cell[start] else { continue };
        if seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let (mut i0, mut j0, mut i1, mut j1, mut cnt) = (usize::MAX, usize::MAX, 0, 0, 0);
        while let Some(c) = stack.pop() {
            let (i, j) = (c % nx, c / nx);
            cnt += 1;
            i0 = i0.min(i);
            j0 = j0.min(j);
            i1 = i1.max(i);
            j1 = j1.max(j);
            let mut push = |ii: usize, jj: usize| {
                let k = jj * nx + ii;
                if !seen[k] && cell[k] == Some(key) {
                    seen[k] = true;
                    stack.push(k);
                }
            };
            if i > 0 {
                push(i - 1, j);
            }
            if i + 1 < nx {
                push(i + 1, j);
            }
            if j > 0 {
                push(i, j - 1);
            }
            if j + 1 < ny {
                push(i, j + 1);
            }
        }
        if cnt < 2 {
            continue;
        }
        let (n, px, py) = (key.0 as usize, key.1 as usize, key.2 as usize);
        // the windows' union, cut to the grid lines that carry steps
        let (bx0, by0, bx1, by1) = (i0 * S, j0 * S, i1 * S + W, j1 * S + W);
        let lines = |vertical: bool| -> Option<(usize, usize)> {
            let (lo, hi, ph) = if vertical {
                (bx0, bx1, px)
            } else {
                (by0, by1, py)
            };
            let mut first = None;
            let mut last = None;
            let mut g = lo + (ph + n - lo % n) % n;
            let mut strongest = 0f64;
            let mut e: Vec<(usize, f64)> = Vec::new();
            while g < hi {
                if g >= 1 {
                    let mut s = 0f64;
                    let mut c = 0usize;
                    if vertical {
                        for y in by0..by1 {
                            s += (img.at(g, y) as i32 - img.at(g - 1, y) as i32).unsigned_abs()
                                as f64;
                            c += 1;
                        }
                    } else {
                        for x in bx0..bx1 {
                            s += (img.at(x, g) as i32 - img.at(x, g - 1) as i32).unsigned_abs()
                                as f64;
                            c += 1;
                        }
                    }
                    let m = s / c.max(1) as f64;
                    strongest = strongest.max(m);
                    e.push((g, m));
                }
                g += n;
            }
            for &(g, m) in &e {
                if m >= 0.25 * strongest && m >= 3.0 {
                    first = first.or(Some(g));
                    last = Some(g);
                }
            }
            Some((first?.saturating_sub(n).max(lo), (last? + n).min(hi)))
        };
        if let (Some((x0, x1)), Some((y0, y1))) = (lines(true), lines(false)) {
            if x1 > x0 + 2 * n && y1 > y0 + n {
                out.push(Rect::new(
                    x0 as u32,
                    y0 as u32,
                    (x1 - x0) as u32,
                    (y1 - y0) as u32,
                ));
            }
        }
    }
    out
}

/// Boxes (in `main`'s pixels) where `thumb` differs from `main` shrunk to the
/// thumbnail's size much more than elsewhere: the thumbnail was made before
/// the boxes were covered and still shows what was under them. The alarm
/// is P32's: mean difference inside > 4 × mean difference outside + 5. A
/// thumbnail with another aspect ratio is taken as letter- or pillar-boxed.
pub fn thumb_leak(main: &Gray, thumb: &Gray, boxes: &[Rect]) -> Vec<Rect> {
    if !main.valid() || !thumb.valid() || main.w == 0 || main.h == 0 || thumb.w == 0 || thumb.h == 0
    {
        return Vec::new();
    }
    // where main lands inside the thumbnail
    let (tw, th) = (thumb.w as f64, thumb.h as f64);
    let ra = main.w as f64 / main.h as f64;
    let rt = tw / th;
    let (fx, fy, fw, fh) = if crate::math::abs(ra / rt - 1.0) <= 0.03 {
        (0usize, 0usize, thumb.w, thumb.h)
    } else if ra > rt {
        let h = round(tw / ra).max(1.0) as usize;
        (0, (thumb.h.saturating_sub(h)) / 2, thumb.w, h.min(thumb.h))
    } else {
        let w = round(th * ra).max(1.0) as usize;
        ((thumb.w.saturating_sub(w)) / 2, 0, w.min(thumb.w), thumb.h)
    };
    let small = shrink(main, fw, fh);
    let sx = fw as f64 / main.w as f64;
    let sy = fh as f64 / main.h as f64;
    let mut diff = vec![0f64; fw * fh];
    for y in 0..fh {
        for x in 0..fw {
            diff[y * fw + x] =
                crate::math::abs(thumb.at(fx + x, fy + y) as f64 - small[y * fw + x]);
        }
    }
    let to_thumb = |b: &Rect| -> (usize, usize, usize, usize) {
        let x0 = (round(b.x as f64 * sx) as usize).min(fw);
        let y0 = (round(b.y as f64 * sy) as usize).min(fh);
        let x1 = (round((b.x as f64 + b.w as f64) * sx) as usize).min(fw);
        let y1 = (round((b.y as f64 + b.h as f64) * sy) as usize).min(fh);
        (x0, y0, x1, y1)
    };
    let mut inbox = vec![false; fw * fh];
    for b in boxes {
        let (x0, y0, x1, y1) = to_thumb(b);
        for y in y0..y1 {
            for x in x0..x1 {
                inbox[y * fw + x] = true;
            }
        }
    }
    let (mut os, mut on) = (0f64, 0usize);
    for (d, &b) in diff.iter().zip(&inbox) {
        if !b {
            os += d;
            on += 1;
        }
    }
    let outside = if on > 0 { os / on as f64 } else { 0.0 };
    let mut out = Vec::new();
    for b in boxes {
        let (x0, y0, x1, y1) = to_thumb(b);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let mut s = 0f64;
        for y in y0..y1 {
            for x in x0..x1 {
                s += diff[y * fw + x];
            }
        }
        let inside = s / ((x1 - x0) * (y1 - y0)) as f64;
        if inside > 4.0 * outside + 5.0 {
            out.push(*b);
        }
    }
    out
}

/// `img` shrunk to `w` × `h` by area averaging (each output pixel the mean
/// of the input area it covers, partial pixels weighted).
fn shrink(img: &Gray, w: usize, h: usize) -> Vec<f64> {
    let sx = img.w as f64 / w as f64;
    let sy = img.h as f64 / h as f64;
    let spans = |n: usize, s: f64, lim: usize| -> Vec<Vec<(usize, f64)>> {
        (0..n)
            .map(|i| {
                let a = i as f64 * s;
                let b = ((i + 1) as f64 * s).min(lim as f64);
                let mut v = Vec::new();
                let mut p = crate::math::floor(a) as usize;
                while (p as f64) < b && p < lim {
                    let lo = a.max(p as f64);
                    let hi = b.min(p as f64 + 1.0);
                    if hi > lo {
                        v.push((p, hi - lo));
                    }
                    p += 1;
                }
                v
            })
            .collect()
    };
    let xs = spans(w, sx, img.w);
    let ys = spans(h, sy, img.h);
    let mut out = vec![0f64; w * h];
    for (oy, yv) in ys.iter().enumerate() {
        for (ox, xv) in xs.iter().enumerate() {
            let (mut s, mut wt) = (0f64, 0f64);
            for &(y, wy) in yv {
                for &(x, wx) in xv {
                    s += img.at(x, y) as f64 * wx * wy;
                    wt += wx * wy;
                }
            }
            out[oy * w + ox] = if wt > 0.0 { s / wt } else { 0.0 };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iou_is_intersection_over_union() {
        let a = Rect::new(0, 0, 10, 10);
        let b = Rect::new(5, 0, 10, 10);
        assert!((a.iou(&b) - 50.0 / 150.0).abs() < 1e-9, "{}", a.iou(&b));
        assert_eq!(a.iou(&Rect::new(20, 20, 5, 5)), 0.0);
        assert!((a.iou(&a) - 1.0).abs() < 1e-9);
    }
}
