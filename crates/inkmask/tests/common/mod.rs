//! Synthetic seals and signatures with their true ink masks, shared by the
//! integration tests.
//!
//! Every scene is drawn from signed distance functions (so the true mask of a
//! layer is `distance <= 0` and edge pixels get their exact coverage), mixed
//! subtractively onto paper, then given paper texture, a lighting slope, a
//! shadow, a colour cast, sensor noise and a JPEG round trip (8 x 8 DCT,
//! libjpeg quality tables, 4:2:0 chroma). Only basic float operations,
//! `sqrt` and `floor` are used (sine and cosine are polynomials here), so a
//! seed gives the same picture on every platform.
#![allow(dead_code, clippy::needless_range_loop, clippy::type_complexity)]

/// splitmix64.
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0 <= f < 1
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    pub fn int(&mut self, a: u32, b: u32) -> u32 {
        a + (self.next() % (b - a + 1) as u64) as u32
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    /// About N(0, 1) (sum of four uniforms, scaled).
    pub fn gauss(&mut self) -> f64 {
        (self.f() + self.f() + self.f() + self.f() - 2.0) * 1.732_050_807_568_877_2
    }
}

pub const PI: f64 = std::f64::consts::PI;

/// Sine by range reduction and a Taylor polynomial (|error| < 1e-9).
pub fn sin(x: f64) -> f64 {
    let k = (x / (2.0 * PI) + 0.5).floor();
    let mut x = x - k * 2.0 * PI;
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let x2 = x * x;
    let mut term = x;
    let mut s = x;
    for i in 1..8 {
        term *= -x2 / ((2 * i) as f64 * (2 * i + 1) as f64);
        s += term;
    }
    s
}

pub fn cos(x: f64) -> f64 {
    sin(x + PI / 2.0)
}

/// A shape, as a signed distance (pixels; negative inside).
#[derive(Clone, Debug)]
pub enum Prim {
    /// Segment a-b with round caps, radius r.
    Capsule { a: (f64, f64), b: (f64, f64), r: f64 },
    /// Circle of radius `rad` drawn with a pen of half width `hw`.
    Ring { c: (f64, f64), rad: f64, hw: f64 },
    /// Filled square, centre c, half side `half`, rotated by (cos, sin).
    Square { c: (f64, f64), half: f64, cs: f64, sn: f64 },
}

impl Prim {
    fn dist(&self, x: f64, y: f64) -> f64 {
        match *self {
            Prim::Capsule { a, b, r } => {
                let (px, py) = (x - a.0, y - a.1);
                let (bx, by) = (b.0 - a.0, b.1 - a.1);
                let bb = bx * bx + by * by;
                let t = if bb > 0.0 { ((px * bx + py * by) / bb).clamp(0.0, 1.0) } else { 0.0 };
                let (dx, dy) = (px - t * bx, py - t * by);
                (dx * dx + dy * dy).sqrt() - r
            }
            Prim::Ring { c, rad, hw } => {
                let (dx, dy) = (x - c.0, y - c.1);
                ((dx * dx + dy * dy).sqrt() - rad).abs() - hw
            }
            Prim::Square { c, half, cs, sn } => {
                let (dx, dy) = (x - c.0, y - c.1);
                let (lx, ly) = ((dx * cs + dy * sn).abs() - half, (-dx * sn + dy * cs).abs() - half);
                let (ox, oy) = (lx.max(0.0), ly.max(0.0));
                (ox * ox + oy * oy).sqrt() + lx.max(ly).min(0.0)
            }
        }
    }

    fn bbox(&self) -> (f64, f64, f64, f64) {
        match *self {
            Prim::Capsule { a, b, r } => (a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r),
            Prim::Ring { c, rad, hw } => (c.0 - rad - hw, c.1 - rad - hw, c.0 + rad + hw, c.1 + rad + hw),
            Prim::Square { c, half, .. } => {
                let e = half * 1.415;
                (c.0 - e, c.1 - e, c.0 + e, c.1 + e)
            }
        }
    }
}

/// Union of shapes as a distance field over the picture (pixel centres),
/// evaluated only within `reach` pixels of each shape; further away it is `reach`.
pub fn field(w: usize, h: usize, prims: &[Prim], reach: f64) -> Vec<f32> {
    let mut d = vec![reach as f32; w * h];
    for p in prims {
        let (x0, y0, x1, y1) = p.bbox();
        let xa = ((x0 - reach).floor().max(0.0)) as usize;
        let ya = ((y0 - reach).floor().max(0.0)) as usize;
        let xb = ((x1 + reach).ceil().max(0.0) as usize).min(w);
        let yb = ((y1 + reach).ceil().max(0.0) as usize).min(h);
        for y in ya..yb {
            for x in xa..xb {
                let v = p.dist(x as f64 + 0.5, y as f64 + 0.5) as f32;
                let o = &mut d[y * w + x];
                if v < *o {
                    *o = v;
                }
            }
        }
    }
    d
}

/// Jamo-like strokes in the unit box: segments and rings.
fn jamo(rng: &mut Rng, consonant: bool) -> (Vec<((f64, f64), (f64, f64))>, Vec<((f64, f64), f64)>) {
    let mut seg = Vec::new();
    let mut ring = Vec::new();
    if consonant {
        match rng.int(0, 7) {
            0 => seg.extend([((0.1, 0.15), (0.85, 0.15)), ((0.85, 0.15), (0.85, 0.9))]), // ㄱ
            1 => seg.extend([((0.15, 0.1), (0.15, 0.85)), ((0.15, 0.85), (0.9, 0.85))]), // ㄴ
            2 => seg.extend([((0.1, 0.15), (0.85, 0.15)), ((0.15, 0.15), (0.15, 0.85)), ((0.15, 0.85), (0.9, 0.85))]), // ㄷ
            3 => seg.extend([
                ((0.15, 0.15), (0.85, 0.15)),
                ((0.85, 0.15), (0.85, 0.85)),
                ((0.85, 0.85), (0.15, 0.85)),
                ((0.15, 0.85), (0.15, 0.15)),
            ]), // ㅁ
            4 => ring.push(((0.5, 0.5), 0.36)), // ㅇ
            5 => seg.extend([((0.5, 0.1), (0.12, 0.9)), ((0.45, 0.45), (0.9, 0.9))]), // ㅅ
            6 => seg.extend([((0.1, 0.12), (0.9, 0.12)), ((0.5, 0.12), (0.12, 0.9)), ((0.45, 0.45), (0.9, 0.9))]), // ㅈ
            _ => {
                seg.extend([((0.35, 0.05), (0.65, 0.05)), ((0.1, 0.25), (0.9, 0.25))]);
                ring.push(((0.5, 0.63), 0.25)); // ㅎ
            }
        }
    } else {
        match rng.int(0, 3) {
            0 => seg.extend([((0.4, 0.05), (0.4, 0.95)), ((0.4, 0.5), (0.85, 0.5))]), // ㅏ
            1 => seg.push(((0.5, 0.05), (0.5, 0.95))),                                // ㅣ
            2 => seg.extend([((0.05, 0.7), (0.95, 0.7)), ((0.5, 0.3), (0.5, 0.7))]),  // ㅗ
            _ => seg.push(((0.05, 0.5), (0.95, 0.5))),                                // ㅡ
        }
    }
    (seg, ring)
}

/// A syllable-like glyph in the box (x, y, s) of seal-local coordinates.
fn glyph(rng: &mut Rng, x: f64, y: f64, s: f64, pen: f64, out: &mut Vec<Prim>, tf: &dyn Fn(f64, f64) -> (f64, f64)) {
    // layout: consonant left + vowel right, or consonant top + vowel bottom; maybe a final consonant
    let boxes: Vec<(bool, f64, f64, f64, f64)> = match rng.int(0, 2) {
        0 => vec![(true, 0.0, 0.0, 0.55, 1.0), (false, 0.55, 0.0, 0.45, 1.0)],
        1 => vec![(true, 0.15, 0.0, 0.7, 0.55), (false, 0.0, 0.55, 1.0, 0.45)],
        _ => vec![(true, 0.0, 0.0, 0.55, 0.55), (false, 0.55, 0.0, 0.45, 0.55), (true, 0.1, 0.6, 0.8, 0.4)],
    };
    for (cons, bx, by, bw, bh) in boxes {
        let (seg, ring) = jamo(rng, cons);
        let m = |u: f64, v: f64| tf(x + (bx + u * bw) * s, y + (by + v * bh) * s);
        for (a, b) in seg {
            out.push(Prim::Capsule { a: m(a.0, a.1), b: m(b.0, b.1), r: pen });
        }
        for (c, r) in ring {
            out.push(Prim::Ring { c: m(c.0, c.1), rad: r * bw.min(bh) * s, hw: pen });
        }
    }
}

/// Value noise in 0..1 at cell size `cell` (smooth, deterministic per seed).
pub struct Noise {
    gw: usize,
    cell: f64,
    v: Vec<f64>,
}

impl Noise {
    pub fn new(rng: &mut Rng, w: usize, h: usize, cell: f64) -> Noise {
        let gw = (w as f64 / cell) as usize + 3;
        let gh = (h as f64 / cell) as usize + 3;
        Noise { gw, cell, v: (0..gw * gh).map(|_| rng.f()).collect() }
    }
    pub fn at(&self, x: f64, y: f64) -> f64 {
        let (fx, fy) = (x / self.cell, y / self.cell);
        let (ix, iy) = (fx.floor() as usize, fy.floor() as usize);
        let s = |t: f64| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (s(fx - ix as f64), s(fy - iy as f64));
        let g = |x: usize, y: usize| self.v[y * self.gw + x];
        let a = g(ix, iy) * (1.0 - tx) + g(ix + 1, iy) * tx;
        let b = g(ix, iy + 1) * (1.0 - tx) + g(ix + 1, iy + 1) * tx;
        a * (1.0 - ty) + b * ty
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Round red seal (rings + glyphs).
    Round,
    /// Square red seal; a third are carved the other way (solid with paper strokes).
    Square,
    /// A red seal stamped over black printed text.
    OverText,
    /// Blue pen signature.
    SignBlue,
    /// Black pen signature.
    SignBlack,
    /// Paper only.
    Blank,
}

pub const KINDS: [Kind; 6] = [Kind::Round, Kind::Square, Kind::OverText, Kind::SignBlue, Kind::SignBlack, Kind::Blank];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Round => "round-seal",
            Kind::Square => "square-seal",
            Kind::OverText => "seal-over-text",
            Kind::SignBlue => "sign-blue",
            Kind::SignBlack => "sign-black",
            Kind::Blank => "blank",
        }
    }
}

/// One picture and what is true about it.
pub struct Scene {
    pub kind: Kind,
    pub w: usize,
    pub h: usize,
    /// RGBA, opaque.
    pub rgba: Vec<u8>,
    /// Before the JPEG round trip and sensor noise (for the Pillow cross-check).
    pub clean: Vec<u8>,
    /// The target ink covers at least half of the pixel.
    pub truth: Vec<bool>,
    /// Pixels that count (not where the seal and the printed text overlap).
    pub care: Vec<bool>,
    /// The target ink's colour on white.
    pub ink: [u8; 3],
    pub jpeg_quality: Option<u32>,
    pub noise_sigma: f64,
}

/// Seal glyphs, rings and frame in picture coordinates.
fn seal(rng: &mut Rng, w: usize, h: usize, square: bool) -> (Vec<Prim>, Vec<Prim>) {
    let side = w.min(h) as f64;
    let rad = side * rng.range(0.28, 0.42);
    let c = (w as f64 / 2.0 + rng.range(-0.06, 0.06) * side, h as f64 / 2.0 + rng.range(-0.06, 0.06) * side);
    let th = rng.range(-0.35, 0.35);
    let (cs, sn) = (cos(th), sin(th));
    let tf = move |x: f64, y: f64| (c.0 + x * cs - y * sn, c.1 + x * sn + y * cs);
    let frame_hw = (rad * rng.range(0.035, 0.07)).max(1.6);
    let pen = (rad * rng.range(0.03, 0.05)).max(1.3);
    let mut ink = Vec::new();
    let mut cut = Vec::new();
    let negative = square && rng.chance(0.33);
    if square {
        if negative {
            ink.push(Prim::Square { c, half: rad, cs, sn });
        } else {
            let r = rad - frame_hw;
            let corners = [(-r, -r), (r, -r), (r, r), (-r, r)];
            for i in 0..4 {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                ink.push(Prim::Capsule { a: tf(a.0, a.1), b: tf(b.0, b.1), r: frame_hw });
            }
        }
    } else {
        ink.push(Prim::Ring { c, rad: rad - frame_hw, hw: frame_hw });
        if rng.chance(0.3) {
            ink.push(Prim::Ring { c, rad: rad - frame_hw * 4.0, hw: (frame_hw * 0.45).max(1.2) });
        }
    }
    // glyphs: 2 x 2, or 3 in a column, inside the frame
    let inner = if square { rad * 0.8 } else { rad * 0.62 };
    let layout: Vec<(f64, f64, f64)> = if rng.chance(0.5) {
        let s = inner * 0.95;
        vec![(-s, -s, s * 0.95), (0.05 * s, -s, s * 0.95), (-s, 0.05 * s, s * 0.95), (0.05 * s, 0.05 * s, s * 0.95)]
    } else {
        let s = inner * 2.0 / 3.0;
        vec![(-s / 2.0, -inner, s * 0.95), (-s / 2.0, -inner + s, s * 0.95), (-s / 2.0, -inner + 2.0 * s, s * 0.95)]
    };
    let target = if negative { &mut cut } else { &mut ink };
    for (x, y, s) in layout {
        glyph(rng, x, y, s, pen, target, &tf);
    }
    (ink, cut)
}

/// A signature: a Catmull-Rom curve through random points, pen width varying.
fn signature(rng: &mut Rng, w: usize, h: usize) -> Vec<Prim> {
    let k = rng.int(5, 10) as usize;
    let (wf, hf) = (w as f64, h as f64);
    let pts: Vec<(f64, f64)> = (0..k)
        .map(|i| {
            let t = (i as f64 + rng.range(-0.3, 0.3)) / (k - 1) as f64;
            (wf * (0.12 + 0.76 * t), hf * rng.range(0.25, 0.75))
        })
        .collect();
    let base = rng.range(1.1, 2.6) * (w.min(h) as f64 / 320.0).max(0.8);
    let mut out = Vec::new();
    let strokes = rng.int(1, 2);
    for s in 0..strokes {
        let off = s as f64 * hf * 0.12;
        let mut prev: Option<(f64, f64)> = None;
        for i in 0..k - 1 {
            let p0 = pts[i.saturating_sub(1)];
            let (p1, p2) = (pts[i], pts[i + 1]);
            let p3 = pts[(i + 2).min(k - 1)];
            for j in 0..=24 {
                let t = j as f64 / 24.0;
                let (t2, t3) = (t * t, t * t * t);
                let f = |a: f64, b: f64, c: f64, d: f64| {
                    0.5 * (2.0 * b
                        + (-a + c) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                        + (-a + 3.0 * b - 3.0 * c + d) * t3)
                };
                let p = (f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1) + off);
                if let Some(q) = prev {
                    let r = base * (0.75 + 0.5 * (0.5 + 0.5 * sin(p.0 * 0.05 + s as f64)));
                    out.push(Prim::Capsule { a: q, b: p, r });
                }
                prev = Some(p);
            }
        }
    }
    out
}

/// Lines of small printed glyphs across the middle of the picture.
fn printed(rng: &mut Rng, w: usize, h: usize) -> Vec<Prim> {
    let size = (h.min(w) as f64 * rng.range(0.07, 0.11)).max(12.0);
    let pen = (size * 0.06).max(0.9);
    let lines = rng.int(1, 3);
    let mut out = Vec::new();
    let id = |x: f64, y: f64| (x, y);
    let y0 = h as f64 * rng.range(0.3, 0.45);
    for l in 0..lines {
        let y = y0 + l as f64 * size * 1.6;
        let mut x = w as f64 * rng.range(0.03, 0.12);
        while x + size < w as f64 * 0.95 {
            if rng.chance(0.85) {
                glyph(rng, x, y, size, pen, &mut out, &id);
            }
            x += size * 1.15;
        }
        if rng.chance(0.5) {
            out.push(Prim::Capsule {
                a: (w as f64 * 0.05, y + size * 1.25),
                b: (w as f64 * 0.95, y + size * 1.25),
                r: pen * 0.8,
            });
        }
    }
    out
}

/// Make the scene of this kind from this seed.
pub fn scene(kind: Kind, seed: u64) -> Scene {
    let mut rng = Rng(seed ^ 0xC0FF_EE00_D15E_A5E5);
    let w = rng.int(256, 480) as usize;
    let h = rng.int(256, 480) as usize;
    scene_sized(kind, &mut rng, w, h)
}

pub fn scene_sized(kind: Kind, rng: &mut Rng, w: usize, h: usize) -> Scene {
    let n = w * h;
    // ink layers: (distance field, colour, density noise amplitude); the first is the target
    let reach = 2.0;
    let mut layers: Vec<(Vec<f32>, [f64; 3], f64)> = Vec::new();
    let red = |rng: &mut Rng| match rng.int(0, 2) {
        0 => [rng.range(180.0, 215.0), rng.range(20.0, 55.0), rng.range(30.0, 70.0)],
        1 => [rng.range(200.0, 225.0), rng.range(55.0, 85.0), rng.range(30.0, 55.0)], // vermilion
        _ => [rng.range(160.0, 190.0), rng.range(15.0, 40.0), rng.range(50.0, 80.0)], // crimson
    };
    let mut text: Option<Vec<f32>> = None;
    match kind {
        Kind::Round | Kind::Square | Kind::OverText => {
            let square = kind == Kind::Square || (kind == Kind::OverText && rng.chance(0.4));
            let (ink, cut) = seal(rng, w, h, square);
            let mut d = field(w, h, &ink, reach);
            if !cut.is_empty() {
                let dc = field(w, h, &cut, reach);
                for (a, b) in d.iter_mut().zip(&dc) {
                    *a = a.max(-*b);
                }
            }
            let c = red(rng);
            layers.push((d, c, rng.range(0.05, 0.3)));
            if kind == Kind::OverText {
                let t = field(w, h, &printed(rng, w, h), reach);
                let g = rng.range(20.0, 60.0);
                layers.push((t.clone(), [g, g, g + rng.range(0.0, 8.0)], 0.0));
                text = Some(t);
            }
        }
        Kind::SignBlue => {
            let c = [rng.range(20.0, 60.0), rng.range(35.0, 80.0), rng.range(125.0, 190.0)];
            layers.push((field(w, h, &signature(rng, w, h), reach), c, 0.0));
        }
        Kind::SignBlack => {
            let g = rng.range(15.0, 50.0);
            layers.push((field(w, h, &signature(rng, w, h), reach), [g, g, g + rng.range(0.0, 10.0)], 0.0));
        }
        Kind::Blank => {}
    }

    // paper, texture, lighting, shadow, cast
    let paper = match rng.int(0, 4) {
        0 => [250.0, 250.0, 248.0],
        1 => [246.0, 240.0, 226.0],
        2 => [236.0, 236.0, 234.0],
        3 => [238.0, 232.0, 220.0],
        _ => [244.0, 247.0, 252.0],
    };
    let cell = rng.range(5.0, 22.0);
    let fibre = Noise::new(rng, w, h, cell);
    let fibre_amp = rng.range(0.01, 0.045);
    let grain = rng.range(0.003, 0.015);
    let cell = rng.range(6.0, 18.0);
    let blotch = Noise::new(rng, w, h, cell);
    let (lx, ly) = {
        let a = rng.range(0.0, 2.0 * PI);
        (cos(a), sin(a))
    };
    let slope = rng.range(0.0, 0.3);
    let diag = ((w * w + h * h) as f64).sqrt();
    let shadow = if rng.chance(0.5) {
        let a = rng.range(0.0, 2.0 * PI);
        let (nx, ny) = (cos(a), sin(a));
        let off = rng.range(-0.25, 0.25) * diag;
        Some((nx, ny, off, rng.range(0.55, 0.85), rng.range(3.0, 40.0)))
    } else {
        None
    };
    let cast = match rng.int(0, 3) {
        0 => [1.0, 0.98, 0.93],
        1 => [0.96, 0.98, 1.0],
        _ => [1.0, 1.0, 1.0],
    };
    let sigma = rng.range(0.5, 3.0);
    let jpeg_quality = if rng.chance(0.8) { Some(rng.int(50, 95)) } else { None };

    let mut clean = vec![0u8; n * 4];
    let mut lin = vec![[0f64; 3]; n];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut c = paper;
            for (d, ink, amp) in &layers {
                let cov = (0.5 - d[i] as f64).clamp(0.0, 1.0);
                if cov == 0.0 {
                    continue;
                }
                let dens = 1.0 - amp * blotch.at(xf, yf);
                for k in 0..3 {
                    c[k] *= 1.0 - cov * dens * (1.0 - ink[k] / 255.0);
                }
            }
            let tex = 1.0 + fibre_amp * (fibre.at(xf, yf) - 0.5) * 2.0 + grain * (rng.f() - 0.5) * 2.0;
            let light = 1.0 - slope * (0.5 + ((xf - w as f64 / 2.0) * lx + (yf - h as f64 / 2.0) * ly) / diag);
            let shade = match shadow {
                Some((nx, ny, off, depth, soft)) => {
                    let s = ((xf - w as f64 / 2.0) * nx + (yf - h as f64 / 2.0) * ny - off) / soft;
                    let t = (s + 0.5).clamp(0.0, 1.0);
                    let t = t * t * (3.0 - 2.0 * t);
                    1.0 - (1.0 - depth) * t
                }
                None => 1.0,
            };
            for k in 0..3 {
                lin[i][k] = c[k] * tex * light * shade * cast[k];
                clean[i * 4 + k] = (lin[i][k] + 0.5).floor().clamp(0.0, 255.0) as u8;
            }
            clean[i * 4 + 3] = 255;
        }
    }
    let mut rgb: Vec<f64> = Vec::with_capacity(n * 3);
    for p in &lin {
        for k in 0..3 {
            rgb.push((p[k] + sigma * rng.gauss()).clamp(0.0, 255.0));
        }
    }
    let mut rgb8: Vec<u8> = rgb.iter().map(|v| (v + 0.5).floor() as u8).collect();
    if let Some(q) = jpeg_quality {
        jpeg_round_trip(&mut rgb8, w, h, q);
    }
    let mut rgba = Vec::with_capacity(n * 4);
    for p in rgb8.chunks_exact(3) {
        rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    let truth: Vec<bool> = match layers.first() {
        Some((d, _, _)) if kind != Kind::Blank => d.iter().map(|&v| v <= 0.0).collect(),
        _ => vec![false; n],
    };
    let care: Vec<bool> = match (&text, layers.first()) {
        (Some(t), Some((d, _, _))) => t.iter().zip(d).map(|(&a, &b)| !(a <= 1.0 && b <= 1.0)).collect(),
        _ => vec![true; n],
    };
    let ink = layers.first().map(|l| [l.1[0] as u8, l.1[1] as u8, l.1[2] as u8]).unwrap_or([255; 3]);
    Scene { kind, w, h, rgba, clean, truth, care, ink, jpeg_quality, noise_sigma: sigma }
}

/// libjpeg's quality-scaled tables.
fn qtable(base: &[u16; 64], q: u32) -> [f64; 64] {
    let q = q.clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    core::array::from_fn(|i| ((base[i] as u32 * scale + 50) / 100).clamp(1, 255) as f64)
}

const LUMA: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51,
    87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103, 99,
];
const CHROMA: [u16; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99,
];

/// Encode and decode one plane through 8 x 8 DCT blocks with this table.
fn dct_plane(p: &mut [f64], w: usize, h: usize, qt: &[f64; 64]) {
    let basis: [[f64; 8]; 8] = core::array::from_fn(|u| {
        core::array::from_fn(|x| {
            let cu = if u == 0 { (0.5f64).sqrt() } else { 1.0 };
            0.5 * cu * cos((2 * x + 1) as f64 * u as f64 * PI / 16.0)
        })
    });
    let at = |x: usize, y: usize| p[y.min(h - 1) * w + x.min(w - 1)];
    let mut outp = p.to_vec();
    for by in (0..h).step_by(8) {
        for bx in (0..w).step_by(8) {
            let mut blk = [[0f64; 8]; 8];
            for y in 0..8 {
                for x in 0..8 {
                    blk[y][x] = at(bx + x, by + y) - 128.0;
                }
            }
            // forward: rows then columns
            let mut tmp = [[0f64; 8]; 8];
            for y in 0..8 {
                for u in 0..8 {
                    tmp[y][u] = (0..8).map(|x| basis[u][x] * blk[y][x]).sum();
                }
            }
            let mut coef = [[0f64; 8]; 8];
            for u in 0..8 {
                for v in 0..8 {
                    let s: f64 = (0..8).map(|y| basis[v][y] * tmp[y][u]).sum();
                    let q = qt[v * 8 + u];
                    coef[v][u] = (s / q + 0.5).floor() * q;
                }
            }
            // inverse
            for v in 0..8 {
                for x in 0..8 {
                    tmp[v][x] = (0..8).map(|u| basis[u][x] * coef[v][u]).sum();
                }
            }
            for y in 0..8 {
                for x in 0..8 {
                    if bx + x < w && by + y < h {
                        let s: f64 = (0..8).map(|v| basis[v][y] * tmp[v][x]).sum();
                        outp[(by + y) * w + bx + x] = s + 128.0;
                    }
                }
            }
        }
    }
    p.copy_from_slice(&outp);
}

/// Baseline JPEG round trip: JFIF YCbCr, 4:2:0 chroma (box down, bilinear up).
pub fn jpeg_round_trip(rgb: &mut [u8], w: usize, h: usize, q: u32) {
    let n = w * h;
    let mut yp = vec![0f64; n];
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut cb = vec![0f64; cw * ch];
    let mut cr = vec![0f64; cw * ch];
    let mut cnt = vec![0f64; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let p = &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
            let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
            yp[y * w + x] = 0.299 * r + 0.587 * g + 0.114 * b;
            let c = (y / 2) * cw + x / 2;
            cb[c] += -0.168_735_892 * r - 0.331_264_108 * g + 0.5 * b + 128.0;
            cr[c] += 0.5 * r - 0.418_687_589 * g - 0.081_312_411 * b + 128.0;
            cnt[c] += 1.0;
        }
    }
    for i in 0..cw * ch {
        cb[i] /= cnt[i];
        cr[i] /= cnt[i];
    }
    dct_plane(&mut yp, w, h, &qtable(&LUMA, q));
    dct_plane(&mut cb, cw, ch, &qtable(&CHROMA, q));
    dct_plane(&mut cr, cw, ch, &qtable(&CHROMA, q));
    let samp = |pl: &[f64], x: usize, y: usize| {
        let fx = ((x as f64 + 0.5) / 2.0 - 0.5).clamp(0.0, (cw - 1) as f64);
        let fy = ((y as f64 + 0.5) / 2.0 - 0.5).clamp(0.0, (ch - 1) as f64);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(cw - 1), (y0 + 1).min(ch - 1));
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let a = pl[y0 * cw + x0] * (1.0 - tx) + pl[y0 * cw + x1] * tx;
        let b = pl[y1 * cw + x0] * (1.0 - tx) + pl[y1 * cw + x1] * tx;
        a * (1.0 - ty) + b * ty
    };
    for y in 0..h {
        for x in 0..w {
            let yy = yp[y * w + x];
            let (b, r) = (samp(&cb, x, y) - 128.0, samp(&cr, x, y) - 128.0);
            let px = [yy + 1.402 * r, yy - 0.344_136_286 * b - 0.714_136_286 * r, yy + 1.772 * b];
            for k in 0..3 {
                rgb[(y * w + x) * 3 + k] = (px[k] + 0.5).floor().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Intersection over union of `alpha >= 128` and the truth, over the pixels that count.
pub fn iou(alpha_rgba: &[u8], s: &Scene) -> f64 {
    let (mut inter, mut uni) = (0u64, 0u64);
    for i in 0..s.w * s.h {
        if !s.care[i] {
            continue;
        }
        let p = alpha_rgba[i * 4 + 3] >= 128;
        let t = s.truth[i];
        inter += (p && t) as u64;
        uni += (p || t) as u64;
    }
    if uni == 0 { 1.0 } else { inter as f64 / uni as f64 }
}

/// Ink pixels more than `r` pixels away from any true ink (stray specks, other inks).
pub fn stray(alpha_rgba: &[u8], s: &Scene, r: usize) -> u64 {
    let (w, h) = (s.w, s.h);
    // distance-r dilation of the truth, separable max
    let mut row = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            row[y * w + x] = (x.saturating_sub(r)..(x + r + 1).min(w)).any(|xx| s.truth[y * w + xx]);
        }
    }
    let mut count = 0;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if alpha_rgba[i * 4 + 3] >= 128 && s.care[i] {
                let near = (y.saturating_sub(r)..(y + r + 1).min(h)).any(|yy| row[yy * w + x]);
                if !near {
                    count += 1;
                }
            }
        }
    }
    count
}

/// FNV-1a 64.
pub fn fnv(data: &[u8]) -> u64 {
    let mut hsh = 0xcbf2_9ce4_8422_2325u64;
    for &b in data {
        hsh ^= b as u64;
        hsh = hsh.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hsh
}

/// Hash of everything `extract` returns (the wasm check computes the same).
pub fn digest(o: &inkmask::Output) -> u64 {
    let mut b = o.rgba.clone();
    b.extend_from_slice(&o.ink);
    b.extend_from_slice(&o.paper);
    b.extend_from_slice(&[o.threshold, o.auto_threshold]);
    match o.bbox {
        Some((x, y, w, h)) => {
            for v in [x, y, w, h] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        None => b.extend_from_slice(&[0xff; 16]),
    }
    b.extend_from_slice(&o.ink_pixels.to_le_bytes());
    fnv(&b)
}

/// Options as one TSV field set: ink, threshold, softness, flatten, min_speck, recolor.
pub fn opts_tsv(o: &inkmask::Options) -> String {
    let hex = |c: [u8; 3]| format!("{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let ink = match o.ink {
        inkmask::Ink::Auto => "auto".to_string(),
        inkmask::Ink::Red => "red".to_string(),
        inkmask::Ink::Blue => "blue".to_string(),
        inkmask::Ink::Black => "black".to_string(),
        inkmask::Ink::Rgb(c) => hex(c),
    };
    let opt = |v: Option<u32>| v.map_or("-".to_string(), |v| v.to_string());
    format!(
        "{ink}\t{}\t{}\t{}\t{}\t{}",
        opt(o.threshold.map(|t| t as u32)),
        o.softness,
        o.flatten as u8,
        opt(o.min_speck),
        o.recolor.map_or("-".to_string(), hex)
    )
}

/// Random options (any value the API takes).
pub fn random_opts(rng: &mut Rng) -> inkmask::Options {
    use inkmask::{Ink, Options};
    let rgb = |rng: &mut Rng| [rng.int(0, 255) as u8, rng.int(0, 255) as u8, rng.int(0, 255) as u8];
    Options {
        ink: match rng.int(0, 4) {
            0 => Ink::Auto,
            1 => Ink::Red,
            2 => Ink::Blue,
            3 => Ink::Black,
            _ => Ink::Rgb(rgb(rng)),
        },
        threshold: rng.chance(0.3).then(|| rng.int(0, 255) as u8),
        softness: rng.int(0, 255) as u8,
        flatten: rng.chance(0.7),
        min_speck: if rng.chance(0.5) { None } else { Some(rng.int(0, 64)) },
        recolor: rng.chance(0.2).then(|| rgb(rng)),
    }
}
