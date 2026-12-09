//! # inkmask
//!
//! Keep the ink of a scanned or photographed seal (도장) or signature and make
//! the paper transparent. The input is an RGBA pixel buffer (the caller
//! decodes the file); the output is the same size, straight alpha, with the
//! ink colour as it would print on white paper.
//!
//! Zero dependencies, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, and
//! integer arithmetic on every pixel, so the native and the
//! `wasm32-unknown-unknown` builds give the same bytes.
//!
//! What [`extract`] does, in order:
//!
//! 1. **paper**: per block of the picture, the brightest fifth of the pixels
//!    (by their darkest channel) gives a paper colour. Blocks whose colour is
//!    off the page's paper tint, or much darker than their neighbours, are
//!    covered by ink and are filled in from the blocks around them (push-pull
//!    over a block pyramid), then the grid is smoothed. A second round
//!    re-measures each block from the pixels the first round called paper.
//!    With [`Options::flatten`] every pixel is divided by the paper colour
//!    interpolated at its place, so shadows and lighting slopes become white;
//!    without it one paper colour is used for the whole picture.
//! 2. **ink colour**: pixels darker than Otsu's cut on the darkness histogram
//!    are sorted into red, blue, other colours and grey; [`Ink::Auto`] takes the
//!    heaviest colourful group when it is a tenth of the total or more (a red
//!    seal over black printed text is read as red), else grey. The colour is
//!    the mean of the group's darker half (full-coverage ink, not edges).
//! 3. **score**: in paper-divided space a pixel `C` with ink `I` mixed in by
//!    `a` is `C = W - a (W - I)` (`W` white), so the projection of `W - C` on
//!    `W - I` is `a`; the distance off that line (another colour: black text
//!    under a red seal, a blue pen beside it) lowers the score.
//! 4. **threshold**: Otsu's cut on the score histogram unless one is given.
//!    [`Options::softness`] ramps the alpha around the cut; a pixel is ink
//!    (alpha >= 128) exactly when its score reaches the cut, whatever the
//!    softness.
//! 5. **specks**: 8-connected ink blobs smaller than [`Options::min_speck`]
//!    pixels go, and soft edge pixels stay only when they touch kept ink.
//! 6. **colour**: the paper is unmixed from edge pixels (their colour divided
//!    by their coverage), or every kept pixel is painted [`Options::recolor`].
//!
//! ```
//! use inkmask::{extract, Options};
//! // a 40 x 20 cream page with a red bar in the middle
//! let (w, h) = (40u32, 20u32);
//! let mut rgba = Vec::new();
//! for y in 0..h {
//!     for x in 0..w {
//!         let ink = (8..12).contains(&y) && (5..35).contains(&x);
//!         rgba.extend_from_slice(if ink { &[200, 30, 40, 255] } else { &[246, 240, 226, 255] });
//!     }
//! }
//! let out = extract(w, h, &rgba, &Options::default()).unwrap();
//! assert_eq!(out.ink_pixels, 4 * 30);
//! assert_eq!(out.bbox, Some((5, 8, 30, 4)));
//! assert!(out.ink[0] > 180 && out.ink[1] < 60);
//! assert_eq!(&out.rgba[..4], &[0, 0, 0, 0]); // paper is transparent
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::vec;
use alloc::vec::Vec;

mod ink;
mod mask;
mod num;
mod paper;

pub use num::otsu;

/// Which ink to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Estimate it from the picture (a colourful ink wins over grey when it is
    /// a tenth of the ink or more).
    Auto,
    /// Red seal paste (인주) or red pen.
    Red,
    /// Blue pen or blue stamp pad.
    Blue,
    /// Black pen, toner or black stamp pad.
    Black,
    /// This colour, picked on the picture (it is divided by the paper colour,
    /// then refined to the darker half of the pixels of that hue).
    Rgb([u8; 3]),
}

/// Extraction settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Which ink to keep.
    pub ink: Ink,
    /// Cut on the 0..=255 ink score; `None`: Otsu's threshold
    /// ([`Output::auto_threshold`]).
    pub threshold: Option<u8>,
    /// Edge softness 0..=100 (0: hard cut; values over 100 count as 100). It
    /// only shapes the alpha below and above the cut: the set of pixels with
    /// alpha >= 128 does not depend on it.
    pub softness: u8,
    /// Even out lighting slopes and shadows before cutting.
    pub flatten: bool,
    /// Remove ink blobs smaller than this many pixels; `None`: by picture size
    /// (`max(4, pixels / 250_000)`); `Some(0)`: no clean-up at all (faint
    /// pixels away from the ink are kept too).
    pub min_speck: Option<u32>,
    /// Paint every kept pixel this colour (alpha unchanged).
    pub recolor: Option<[u8; 3]>,
}

impl Default for Options {
    fn default() -> Self {
        Options { ink: Ink::Auto, threshold: None, softness: 35, flatten: true, min_speck: None, recolor: None }
    }
}

/// The picture with only the ink left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// Width in pixels (as given).
    pub width: u32,
    /// Height in pixels (as given).
    pub height: u32,
    /// RGBA, straight (not premultiplied) alpha; fully transparent pixels are
    /// 0, 0, 0, 0.
    pub rgba: Vec<u8>,
    /// The ink colour that was kept, as it would print on white paper.
    pub ink: [u8; 3],
    /// The paper colour (mean over the picture, before any division).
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `rgba.len() != width * height * 4`, or a zero side.
    BadSize,
    /// More than [`MAX_PIXELS`] pixels.
    TooLarge,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::BadSize => f.write_str("the pixel buffer is not width x height x 4 bytes, or a side is 0"),
            Error::TooLarge => write!(f, "the picture is over {MAX_PIXELS} pixels"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Largest picture accepted (64 megapixels).
pub const MAX_PIXELS: u64 = 64 << 20;

/// Red preset (what [`Ink::Red`] falls back to when no red pixel is found).
pub const RED: [u8; 3] = [200, 30, 40];
/// Blue preset.
pub const BLUE: [u8; 3] = [30, 50, 160];
/// Black preset.
pub const BLACK: [u8; 3] = [30, 30, 30];

/// Keep the ink, make the paper transparent.
///
/// `rgba` is `width * height` pixels of 4 bytes, row by row. A transparent
/// input pixel counts as white paper where it is clear.
pub fn extract(width: u32, height: u32, rgba: &[u8], opts: &Options) -> Result<Output, Error> {
    if width == 0 || height == 0 {
        return Err(Error::BadSize);
    }
    let n = width as u64 * height as u64;
    if n > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    if rgba.len() as u64 != n * 4 {
        return Err(Error::BadSize);
    }
    let (w, h) = (width as usize, height as usize);

    // 1. paper, and every pixel divided by it (3 bytes a pixel, at the front
    // of the buffer that becomes the output)
    let n = w * h;
    let pp = paper::estimate(rgba, w, h);
    let paper = pp.mean;
    let mut buf = paper::normalize(rgba, w, h, &pp, opts.flatten);
    let norm = &buf[..n * 3];

    // 2. ink colour
    let est = ink::estimate(norm, w, h, opts.ink, paper);
    let ink = est.ink;

    // 3. score
    let line = Line::new(ink, &est.others);
    let mut alpha = vec![0u8; n];
    let mut hist = [0u64; 256];
    for (s, p) in alpha.iter_mut().zip(norm.chunks_exact(3)) {
        *s = line.score(p);
        hist[*s as usize] += 1;
    }

    // 4. threshold and alpha
    let auto_threshold = otsu(&hist).clamp(AUTO_MIN, AUTO_MAX);
    let threshold = opts.threshold.unwrap_or(auto_threshold);
    let ramp = ramp(threshold, opts.softness);
    for a in alpha.iter_mut() {
        *a = ramp[*a as usize];
    }

    // 5. specks
    let min_speck = opts.min_speck.unwrap_or(((n / 250_000) as u32).max(4));
    if min_speck > 0 {
        mask::clean(&mut alpha, w, h, min_speck);
    }

    // 6. colour, from the last pixel back so the 4-byte output overwrites only
    // 3-byte pixels already read
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
    let mut ink_pixels = 0u64;
    for i in (0..n).rev() {
        let a = alpha[i];
        let px = [buf[i * 3], buf[i * 3 + 1], buf[i * 3 + 2]];
        if a == 0 {
            buf[i * 4..i * 4 + 4].fill(0);
            continue;
        }
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
        if a >= 128 {
            ink_pixels += 1;
        }
        let c = match opts.recolor {
            Some(c) => c,
            None => line.unmix(&px),
        };
        buf[i * 4..i * 4 + 4].copy_from_slice(&[c[0], c[1], c[2], a]);
    }
    let out = buf;
    let bbox = (x0 != usize::MAX).then(|| (x0 as u32, y0 as u32, (x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32));
    Ok(Output { width, height, rgba: out, ink, paper, threshold, auto_threshold, bbox, ink_pixels })
}

/// Otsu's cut on the score is kept inside this band, 47 % to 56 % of the
/// estimated ink's coverage: Otsu alone sits low on thin pen lines (the
/// valley between paper and ink is wide and flat there) and splits the paper
/// noise on a page with no ink. Measured on the synthetic gate: the band lifts
/// the mean IoU of signatures from 0.965 to 0.977 and leaves seals as they were.
const AUTO_MIN: u8 = 120;
const AUTO_MAX: u8 = 144;

/// Alpha for every score: 0 below `lo`, a ramp to 127 just under the cut,
/// 128 at the cut, a ramp to 255 at `hi`.
fn ramp(t: u8, softness: u8) -> [u8; 256] {
    let half = (softness.min(100) as i32 * 96 + 50) / 100;
    let t = t as i32;
    // never below a third of the cut, so paper (score ~0) stays clear
    let lo = (t - half).max(t / 3);
    let hi = (t + half).min(255);
    let mut r = [0u8; 256];
    for (s, a) in r.iter_mut().enumerate() {
        let s = s as i32;
        *a = if s >= t {
            if hi > t { (128 + (s - t).min(hi - t) * 127 / (hi - t)) as u8 } else { 255 }
        } else if half == 0 || s < lo || t == lo {
            0
        } else {
            ((s - lo) * 128 / (t - lo)) as u8
        };
    }
    r
}

/// The line from white to the ink in paper-divided space, and the lines of
/// the other inks on the page.
struct Line {
    u: [i32; 3],
    uu: i64,
    tol: i32,
    others: Vec<([i32; 3], i64)>,
    sqrt: Vec<u16>,
}

/// How much nearer another ink's line a pixel may be before it is that ink's.
const OTHER_MARGIN: i32 = 8;

impl Line {
    fn new(ink: [u8; 3], others: &[[u8; 3]]) -> Line {
        let dir = |c: [u8; 3]| {
            let u = [255 - c[0] as i32, 255 - c[1] as i32, 255 - c[2] as i32];
            let uu = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]) as i64;
            // an ink as light as paper: along grey instead
            if uu < 24 * 24 { ([24, 24, 24], 3 * 24 * 24) } else { (u, uu) }
        };
        let (u, uu) = dir(ink);
        let ulen = num::isqrt(uu as u64) as i32;
        let others = others.iter().map(|&c| dir(c)).collect();
        Line { u, uu, tol: 16 + ulen * 8 / 100, others, sqrt: num::sqrt_table(3 * 255 * 255) }
    }

    #[inline]
    fn off(&self, v: &[i32; 3], vv: i64, u: &[i32; 3], uu: i64) -> (i64, i32) {
        let dot = (v[0] * u[0] + v[1] * u[1] + v[2] * u[2]) as i64;
        if dot <= 0 {
            return (dot, self.sqrt[(vv as usize).min(self.sqrt.len() - 1)] as i32);
        }
        let r2 = ((vv * uu - dot * dot) / uu).max(0) as usize;
        (dot, self.sqrt[r2.min(self.sqrt.len() - 1)] as i32)
    }

    /// 0..=255: coverage along the line, less 2x the distance off it beyond a
    /// tolerance, less 3x how much nearer another ink's line the pixel is.
    #[inline]
    fn score(&self, p: &[u8]) -> u8 {
        let v = [255 - p[0] as i32, 255 - p[1] as i32, 255 - p[2] as i32];
        let vv = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) as i64;
        let (dot, off) = self.off(&v, vv, &self.u, self.uu);
        if dot <= 0 {
            return 0;
        }
        let along = (dot * 255 / self.uu).min(255) as i32;
        let mut s = along - 2 * (off - self.tol).max(0);
        for (u, uu) in &self.others {
            let (d, o) = self.off(&v, vv, u, *uu);
            if d > 0 && o + OTHER_MARGIN < off {
                s -= 3 * (off - o - OTHER_MARGIN);
            }
        }
        s.clamp(0, 255) as u8
    }

    /// The pixel's colour with the paper unmixed: `W - (W - C) / a`, `a` the
    /// coverage clamped to 0.35..=1 (full-coverage pixels keep their colour).
    #[inline]
    fn unmix(&self, p: &[u8]) -> [u8; 3] {
        let v = [255 - p[0] as i64, 255 - p[1] as i64, 255 - p[2] as i64];
        let dot = v[0] * self.u[0] as i64 + v[1] * self.u[1] as i64 + v[2] * self.u[2] as i64;
        let a = (dot * 256 / self.uu).clamp(90, 256);
        let f = |v: i64| (255 - (v * 256 + a / 2) / a).clamp(0, 255) as u8;
        [f(v[0]), f(v[1]), f(v[2])]
    }
}

/// A pixel over white paper (a transparent input pixel is paper).
#[inline]
pub(crate) fn over_white(p: &[u8]) -> [u8; 3] {
    let a = p[3] as u32;
    if a == 255 {
        return [p[0], p[1], p[2]];
    }
    let f = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
    [f(p[0]), f(p[1]), f(p[2])]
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
    fn ramp_cut_does_not_move_with_softness() {
        for t in [1u8, 64, 128, 200, 255] {
            for soft in [0u8, 1, 35, 100, 255] {
                let r = ramp(t, soft);
                for (s, &a) in r.iter().enumerate() {
                    assert_eq!(a >= 128, s >= t as usize, "t {t} soft {soft} s {s}");
                }
                assert!(r.windows(2).all(|p| p[0] <= p[1]));
                if t > 3 {
                    assert_eq!(r[0], 0);
                }
            }
        }
    }

    #[test]
    fn red_ring_on_paper() {
        let (w, h) = (120u32, 100u32);
        let ring = |x: u32, y: u32| {
            let (dx, dy) = (x as i32 - 60, y as i32 - 50);
            let r2 = dx * dx + dy * dy;
            (900..1444).contains(&r2)
        };
        let img = page(w, h, |x, y| ring(x, y).then_some([196, 32, 44]));
        let o = extract(w, h, &img, &Options::default()).unwrap();
        assert!(o.ink[0] > 180 && o.ink[1] < 60, "{:?}", o.ink);
        let mut wrong = 0;
        for y in 0..h {
            for x in 0..w {
                let a = o.rgba[((y * w + x) * 4 + 3) as usize];
                if ring(x, y) != (a >= 128) {
                    wrong += 1;
                }
            }
        }
        assert_eq!(wrong, 0);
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
        for ink in [Ink::Red, Ink::Auto] {
            let o = extract(w, h, &img, &Options { ink, ..Options::default() }).unwrap();
            let a = |x: u32, y: u32| o.rgba[((y * w + x) * 4 + 3) as usize];
            assert_eq!(a(40, 15), 0, "black text dropped");
            assert_eq!(a(40, 29), 255, "red ink kept");
        }
        let o = extract(w, h, &img, &Options { ink: Ink::Black, ..Options::default() }).unwrap();
        let a = |x: u32, y: u32| o.rgba[((y * w + x) * 4 + 3) as usize];
        assert_eq!(a(40, 15), 255, "black kept");
        assert_eq!(a(40, 29), 0, "red dropped");
    }

    #[test]
    fn errors_and_blank() {
        assert_eq!(extract(0, 1, &[], &Options::default()), Err(Error::BadSize));
        assert_eq!(extract(2, 2, &[0; 15], &Options::default()), Err(Error::BadSize));
        assert_eq!(extract(1 << 16, 1 << 11, &[], &Options::default()), Err(Error::TooLarge));
        let blank = page(32, 32, |_, _| None);
        let o = extract(32, 32, &blank, &Options::default()).unwrap();
        assert_eq!(o.ink_pixels, 0);
        assert_eq!(o.bbox, None);
        assert_eq!(o.paper, [245, 240, 232]);
    }
}
