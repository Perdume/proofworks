//! Stand-in for the `inkmask` engine (R3-10) until it merges. It follows the
//! API this product was written against, so the swap is one `use` line in
//! `lib.rs` (`use inkmask as engine;`) and the golden digests re-recorded.
//!
//! What it does, in order (all integer or `f32` arithmetic, so the native and
//! the WebAssembly builds give the same bytes):
//!
//! 1. **paper**: per block of the image, each channel's 90th percentile; the
//!    block grid is dilated (3 x 3 maximum, so a block covered by ink borrows
//!    its neighbours' paper), smoothed, and interpolated back to every pixel
//!    (`flatten`); without `flatten` one global estimate is used. Every pixel is
//!    divided by its paper colour, so shadows and lighting slopes become white.
//! 2. **ink colour**: the darkest-from-white pixels by Otsu's threshold, their
//!    weighted mean; colourful pixels win over grey ones when they are a tenth
//!    of the weight or more (a red stamp over black printed text is read as red).
//! 3. **score**: a pixel `C` on paper `W` with ink `I` mixed by `a` is
//!    `C = a I + (1 - a) W`, so the projection of `W - C` on `W - I` is `a`;
//!    the distance off that line (another colour) lowers the score.
//! 4. **threshold**: Otsu on the score histogram unless one is given;
//!    `softness` turns the cut into a linear ramp around it.
//! 5. **specks**: 8-connected blobs smaller than `min_speck` pixels are removed.
//! 6. **colour**: the ink colour with the paper unmixed (or `recolor`).
use std::vec::Vec;

/// Which ink to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Estimate it from the picture.
    Auto,
    /// Red seal paste (인주).
    Red,
    /// Blue pen or blue stamp pad.
    Blue,
    /// Black pen or toner.
    Black,
    /// This colour (picked on the picture).
    Rgb([u8; 3]),
}

/// Extraction settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Which ink to keep.
    pub ink: Ink,
    /// Cut on the 0..=255 ink score; `None`: Otsu's threshold.
    pub threshold: Option<u8>,
    /// Edge softness 0..=100 (0: hard cut).
    pub softness: u8,
    /// Even out lighting slopes and shadows before cutting.
    pub flatten: bool,
    /// Remove blobs smaller than this many pixels; `None`: by image size.
    pub min_speck: Option<u32>,
    /// Paint every kept pixel this colour.
    pub recolor: Option<[u8; 3]>,
}

impl Default for Options {
    fn default() -> Self {
        Options { ink: Ink::Auto, threshold: None, softness: 35, flatten: true, min_speck: None, recolor: None }
    }
}

/// The picture with only the ink left.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// Width in pixels (as given).
    pub width: u32,
    /// Height in pixels (as given).
    pub height: u32,
    /// RGBA, straight (not premultiplied) alpha; fully transparent pixels are 0,0,0,0.
    pub rgba: Vec<u8>,
    /// The ink colour that was kept (as it would print on white).
    pub ink: [u8; 3],
    /// The paper colour (overall).
    pub paper: [u8; 3],
    /// The cut that was used.
    pub threshold: u8,
    /// Otsu's cut for this picture (what `threshold: None` uses).
    pub auto_threshold: u8,
    /// Smallest box around every pixel with alpha > 0: x, y, width, height.
    pub bbox: Option<(u32, u32, u32, u32)>,
    /// Pixels with alpha >= 128.
    pub ink_pixels: u64,
}

/// Why nothing came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// `rgba.len() != width * height * 4`, or a zero side.
    BadSize,
    /// More than [`MAX_PIXELS`] pixels.
    TooLarge,
}

/// Largest picture accepted (64 megapixels).
pub const MAX_PIXELS: u64 = 64 << 20;

/// Preset ink colours for the hints (on white paper).
pub const RED: [u8; 3] = [200, 30, 40];
/// Blue preset.
pub const BLUE: [u8; 3] = [30, 50, 160];
/// Black preset.
pub const BLACK: [u8; 3] = [30, 30, 30];

/// Keep the ink, make the paper transparent.
pub fn extract(width: u32, height: u32, rgba: &[u8], opts: &Options) -> Result<Output, Error> {
    let n = width as u64 * height as u64;
    if width == 0 || height == 0 {
        return Err(Error::BadSize);
    }
    if n > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    if rgba.len() as u64 != n * 4 {
        return Err(Error::BadSize);
    }
    let (w, h, n) = (width as usize, height as usize, n as usize);

    // input over white (a transparent PNG counts as paper where it is clear)
    let mut rgb = Vec::with_capacity(n * 3);
    for p in rgba.chunks_exact(4) {
        let a = p[3] as u32;
        for c in &p[..3] {
            rgb.push(((*c as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
        }
    }

    // 1. paper, and every pixel divided by it
    let (paper, norm) = flatten(&rgb, w, h, opts.flatten);

    // 2. ink colour
    let ink = match opts.ink {
        Ink::Rgb(c) => normalize_pick(c, paper),
        hint => estimate_ink(&norm, hint),
    };

    // 3. score
    let u = [255.0 - ink[0] as f32, 255.0 - ink[1] as f32, 255.0 - ink[2] as f32];
    let uu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).max(1.0);
    let ulen = uu.sqrt();
    let mut score = Vec::with_capacity(n);
    let mut proj = Vec::with_capacity(n);
    let mut hist = [0u64; 256];
    for p in norm.chunks_exact(3) {
        let v = [255.0 - p[0] as f32, 255.0 - p[1] as f32, 255.0 - p[2] as f32];
        let t = (v[0] * u[0] + v[1] * u[1] + v[2] * u[2]) / uu;
        let r = [v[0] - t * u[0], v[1] - t * u[1], v[2] - t * u[2]];
        let off = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
        // tolerance off the line grows with the ink's own distance from white
        let tol = 14.0 + 0.06 * ulen;
        let s = t.clamp(0.0, 1.0) * 255.0 - 3.0 * (off - tol).max(0.0);
        let s = s.clamp(0.0, 255.0) as u8;
        hist[s as usize] += 1;
        score.push(s);
        proj.push(t.clamp(0.0, 1.5));
    }

    // 4. threshold and alpha
    let auto_threshold = otsu(&hist).clamp(24, 230);
    let threshold = opts.threshold.unwrap_or(auto_threshold);
    let half = (opts.softness.min(100) as i32 * 96 + 50) / 100;
    // ramp from lo to hi; never below half the cut, so paper (score ~0) stays clear
    let t = threshold as i32;
    let (lo, hi) = ((t - half).max(t / 2), (t + half).min(255));
    let mut alpha: Vec<u8> = score
        .iter()
        .map(|&s| {
            let s = s as i32;
            if half == 0 || hi <= lo {
                if s >= t { 255 } else { 0 }
            } else {
                (((s - lo) * 255 + (hi - lo) / 2) / (hi - lo)).clamp(0, 255) as u8
            }
        })
        .collect();

    // 5. specks
    let min_speck = opts.min_speck.unwrap_or_else(|| (n / 200_000).max(2) as u32);
    if min_speck > 1 {
        despeckle(&mut alpha, w, h, min_speck as usize);
    }

    // 6. colour
    let mut out = Vec::with_capacity(n * 4);
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    let mut ink_pixels = 0u64;
    for i in 0..n {
        let a = alpha[i];
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
        if a >= 128 {
            ink_pixels += 1;
        }
        let c = match opts.recolor {
            Some(c) => c,
            None => {
                let t = proj[i].max(0.35);
                let p = &norm[i * 3..i * 3 + 3];
                let f = |c: u8| (255.0 - (255.0 - c as f32) / t).clamp(0.0, 255.0) as u8;
                [f(p[0]), f(p[1]), f(p[2])]
            }
        };
        out.extend_from_slice(&[c[0], c[1], c[2], a]);
    }
    let bbox = (x0 != usize::MAX).then(|| (x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32));
    Ok(Output { width, height, rgba: out, ink, paper, threshold, auto_threshold, bbox, ink_pixels })
}

/// Picked colour, as it would look on white paper.
fn normalize_pick(c: [u8; 3], paper: [u8; 3]) -> [u8; 3] {
    let f = |c: u8, p: u8| ((c as u32 * 255 + p.max(1) as u32 / 2) / p.max(1) as u32).min(255) as u8;
    [f(c[0], paper[0]), f(c[1], paper[1]), f(c[2], paper[2])]
}

fn percentile(h: &[u32; 256], total: u32, q: u32) -> u8 {
    let target = (total as u64 * q as u64 / 100) as u32;
    let mut acc = 0;
    for (v, c) in h.iter().enumerate() {
        acc += c;
        if acc > target {
            return v as u8;
        }
    }
    255
}

fn flatten(rgb: &[u8], w: usize, h: usize, local: bool) -> ([u8; 3], Vec<u8>) {
    let b = if local { (w.min(h) / 12).max(16) } else { w.max(h) };
    let (gw, gh) = (w.div_ceil(b), h.div_ceil(b));
    let mut grid = vec![[0f32; 3]; gw * gh];
    let mut hist = vec![[0u32; 256]; 3];
    for gy in 0..gh {
        for gx in 0..gw {
            for hh in hist.iter_mut() {
                hh.fill(0);
            }
            let (xa, xb, ya, yb) = (gx * b, ((gx + 1) * b).min(w), gy * b, ((gy + 1) * b).min(h));
            for y in ya..yb {
                for p in rgb[(y * w + xa) * 3..(y * w + xb) * 3].chunks_exact(3) {
                    hist[0][p[0] as usize] += 1;
                    hist[1][p[1] as usize] += 1;
                    hist[2][p[2] as usize] += 1;
                }
            }
            let total = ((xb - xa) * (yb - ya)) as u32;
            for c in 0..3 {
                grid[gy * gw + gx][c] = percentile(&hist[c], total, 90).max(1) as f32;
            }
        }
    }
    // dilate (3 x 3 max) then smooth (3 x 3 mean) so ink-covered blocks borrow paper
    let pass = |g: &Vec<[f32; 3]>, max: bool| {
        let mut o = g.clone();
        for y in 0..gh {
            for x in 0..gw {
                let mut acc = [0f32; 3];
                let mut k = 0.0;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                        if xx < 0 || yy < 0 || xx >= gw as i32 || yy >= gh as i32 {
                            continue;
                        }
                        let v = g[yy as usize * gw + xx as usize];
                        for c in 0..3 {
                            acc[c] = if max { acc[c].max(v[c]) } else { acc[c] + v[c] };
                        }
                        k += 1.0;
                    }
                }
                for c in 0..3 {
                    o[y * gw + x][c] = if max { acc[c] } else { acc[c] / k };
                }
            }
        }
        o
    };
    if gw * gh > 1 {
        grid = pass(&grid, true);
        grid = pass(&grid, false);
    }
    let mut sum = [0f64; 3];
    for g in &grid {
        for c in 0..3 {
            sum[c] += g[c] as f64;
        }
    }
    let k = grid.len() as f64;
    let paper = [(sum[0] / k) as u8, (sum[1] / k) as u8, (sum[2] / k) as u8];

    let mut norm = Vec::with_capacity(rgb.len());
    let mut row = vec![[0f32; 3]; w];
    for y in 0..h {
        // bilinear between block centres
        let fy = ((y as f32 + 0.5) / b as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
        let y0 = fy as usize;
        let y1 = (y0 + 1).min(gh - 1);
        let ty = fy - y0 as f32;
        for (x, r) in row.iter_mut().enumerate() {
            let fx = ((x as f32 + 0.5) / b as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
            let x0 = fx as usize;
            let x1 = (x0 + 1).min(gw - 1);
            let tx = fx - x0 as f32;
            for c in 0..3 {
                let a = grid[y0 * gw + x0][c] * (1.0 - tx) + grid[y0 * gw + x1][c] * tx;
                let bb = grid[y1 * gw + x0][c] * (1.0 - tx) + grid[y1 * gw + x1][c] * tx;
                r[c] = a * (1.0 - ty) + bb * ty;
            }
        }
        for (x, r) in row.iter().enumerate() {
            let p = &rgb[(y * w + x) * 3..(y * w + x) * 3 + 3];
            for c in 0..3 {
                norm.push((p[c] as f32 * 255.0 / r[c]).min(255.0) as u8);
            }
        }
    }
    (paper, norm)
}

fn hint_matches(hint: Ink, p: &[u8]) -> bool {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    match hint {
        Ink::Red => r > g + 40 && r > b + 30,
        Ink::Blue => b > r + 30 && b > g + 10,
        Ink::Black => r.max(g).max(b) - r.min(g).min(b) < 50,
        _ => true,
    }
}

fn estimate_ink(norm: &[u8], hint: Ink) -> [u8; 3] {
    // darkness from white: the largest channel deficit
    let mut hist = [0u64; 256];
    for p in norm.chunks_exact(3) {
        hist[255 - p[0].min(p[1]).min(p[2]) as usize] += 1;
    }
    let t = otsu(&hist).max(48) as i32;
    let mut all = [0f64; 4];
    let mut colourful = [0f64; 4];
    for p in norm.chunks_exact(3) {
        let d = 255 - p[0].min(p[1]).min(p[2]) as i32;
        if d <= t || !hint_matches(hint, p) {
            continue;
        }
        let wgt = (d - t) as f64;
        let chroma = p[0].max(p[1]).max(p[2]) as i32 - p[0].min(p[1]).min(p[2]) as i32;
        for (acc, ok) in [(&mut all, true), (&mut colourful, chroma > 60)] {
            if ok {
                acc[0] += wgt * p[0] as f64;
                acc[1] += wgt * p[1] as f64;
                acc[2] += wgt * p[2] as f64;
                acc[3] += wgt;
            }
        }
    }
    let pick = if colourful[3] > 0.0 && colourful[3] * 10.0 >= all[3] { colourful } else { all };
    if pick[3] <= 0.0 {
        return match hint {
            Ink::Blue => BLUE,
            Ink::Black => BLACK,
            _ => RED,
        };
    }
    [(pick[0] / pick[3]) as u8, (pick[1] / pick[3]) as u8, (pick[2] / pick[3]) as u8]
}

/// Otsu's threshold of a 256-bin histogram (first maximum of the between-class variance).
pub fn otsu(hist: &[u64; 256]) -> u8 {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return 128;
    }
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    // between-class variance; on a plateau (two clean peaks) take its middle
    let (mut wb, mut sb, mut best) = (0f64, 0f64, -1f64);
    let (mut first, mut last) = (0usize, 0usize);
    for (i, &c) in hist.iter().enumerate() {
        wb += c as f64;
        sb += i as f64 * c as f64;
        if wb == 0.0 {
            continue;
        }
        let wf = total as f64 - wb;
        if wf == 0.0 {
            break;
        }
        let (mb, mf) = (sb / wb, (sum - sb) / wf);
        let v = wb * wf * (mb - mf) * (mb - mf);
        if v > best * (1.0 + 1e-9) {
            best = v;
            first = i;
            last = i;
        } else if v >= best * (1.0 - 1e-9) {
            last = i;
        }
    }
    ((first + last) / 2 + 1).min(255) as u8
}

fn despeckle(alpha: &mut [u8], w: usize, h: usize, min: usize) {
    let mut seen = vec![false; alpha.len()];
    let mut stack = Vec::new();
    let mut small = Vec::new();
    for start in 0..alpha.len() {
        if alpha[start] == 0 || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        small.clear();
        let mut size = 0usize;
        while let Some(i) = stack.pop() {
            size += 1;
            if size < min {
                small.push(i);
            }
            let (x, y) = (i % w, i / w);
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    let j = yy as usize * w + xx as usize;
                    if alpha[j] != 0 && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        if size < min {
            for &i in &small {
                alpha[i] = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: u32, h: u32, f: impl Fn(u32, u32) -> Option<[u8; 3]>) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let c = f(x, y).unwrap_or([245, 240, 232]);
                v.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        v
    }

    #[test]
    fn red_ring_on_paper() {
        let (w, h) = (120u32, 100u32);
        let ring = |x: u32, y: u32| {
            let (dx, dy) = (x as f32 - 60.0, y as f32 - 50.0);
            let r = (dx * dx + dy * dy).sqrt();
            (30.0..38.0).contains(&r)
        };
        let img = page(w, h, |x, y| ring(x, y).then_some([196, 32, 44]));
        let o = extract(w, h, &img, &Options::default()).unwrap();
        assert!(o.ink[0] > 150 && o.ink[1] < 90, "{:?}", o.ink);
        let mut wrong = 0;
        for y in 0..h {
            for x in 0..w {
                let a = o.rgba[((y * w + x) * 4 + 3) as usize];
                if ring(x, y) != (a >= 128) {
                    wrong += 1;
                }
            }
        }
        assert!(wrong < 40, "{wrong} pixels wrong");
        let (bx, by, bw, bh) = o.bbox.unwrap();
        assert!(bx >= 20 && by >= 10 && bw <= 80 && bh <= 80);
    }

    #[test]
    fn black_text_is_not_red_ink() {
        let (w, h) = (80u32, 40u32);
        let img = page(w, h, |x, y| {
            if (10..20).contains(&y) && (5..75).contains(&x) {
                Some([20, 20, 20])
            } else if (24..34).contains(&y) && (5..75).contains(&x) {
                Some([200, 30, 40])
            } else {
                None
            }
        });
        let o = extract(w, h, &img, &Options { ink: Ink::Red, ..Options::default() }).unwrap();
        let a = |x: u32, y: u32| o.rgba[((y * w + x) * 4 + 3) as usize];
        assert_eq!(a(40, 15), 0, "black text dropped");
        assert_eq!(a(40, 29), 255, "red ink kept");
    }

    #[test]
    fn errors_and_blank() {
        assert_eq!(extract(0, 1, &[], &Options::default()), Err(Error::BadSize));
        assert_eq!(extract(2, 2, &[0; 15], &Options::default()), Err(Error::BadSize));
        let blank = page(32, 32, |_, _| None);
        let o = extract(32, 32, &blank, &Options::default()).unwrap();
        assert_eq!(o.ink_pixels, 0);
    }
}
