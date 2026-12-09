//! Ink colour from the paper-divided picture.
use crate::{BLACK, BLUE, Ink, RED, num::otsu};
use alloc::vec;
use alloc::vec::Vec;

/// Hue groups of the dark pixels.
const GREY: usize = 0;
const REDS: usize = 1;
const BLUES: usize = 2;
const OTHER: usize = 3;

/// Fewer pixels than this in the chosen group: use the preset instead.
const MIN_PIXELS: u64 = 16;

/// Which group a dark pixel belongs to, from its own colour (paper divided
/// out) and its darkness `d = 255 - min channel`. Chroma over darkness does
/// not change with coverage (an edge pixel of red ink is as red for its
/// darkness as the middle of the stroke).
#[inline]
fn group(p: &[u8], d: i32) -> usize {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    let mx = r.max(g).max(b);
    let chroma = mx - r.min(g).min(b);
    if chroma * 10 < d * 2 {
        return GREY;
    }
    // hue in degrees x chroma, 0..360 x chroma
    let h6 = if mx == r {
        let v = 60 * (g - b);
        if v < 0 { v + 360 * chroma } else { v }
    } else if mx == g {
        120 * chroma + 60 * (b - r)
    } else {
        240 * chroma + 60 * (r - g)
    };
    // red: 300..360 and 0..40 (crimson to vermilion), blue: 180..300 (cyan-blue to violet)
    if h6 >= 300 * chroma || h6 < 40 * chroma {
        REDS
    } else if h6 >= 180 * chroma {
        BLUES
    } else {
        OTHER
    }
}

/// The ink to keep, and the other inks seen on the page (a pixel nearer one of
/// their lines than the kept ink's line is not kept).
pub(crate) struct Estimate {
    pub ink: [u8; 3],
    pub others: Vec<[u8; 3]>,
}

/// An ink lighter than this (darkness `255 - min channel`) is not ink: it is a
/// shadow edge or paper texture on a page with nothing on it.
const MIN_DARKNESS: u8 = 80;

/// A group is another ink on the page when it has this share of the weight.
const OTHER_SHARE: u64 = 20; // 1/20 = 5 %

/// The ink colour, as it would print on white paper.
pub(crate) fn estimate(norm: &[u8], w: usize, h: usize, hint: Ink, paper: [u8; 3]) -> Estimate {
    // darkness histogram and its Otsu cut: the dark pixels are the ink candidates
    let mut hd = [0u64; 256];
    for p in norm.chunks_exact(3) {
        hd[255 - p[0].min(p[1]).min(p[2]) as usize] += 1;
    }
    let td = (otsu(&hd) as i32).clamp(40, 200);

    // per group: weighted darkness histogram (weight: how far past the cut)
    let mut gh = [[0u64; 256]; 4];
    let mut count = [0u64; 4];
    let mut total = 0u64;
    // group + 1 of every dark pixel, 0 for the rest
    let mut lab = vec![0u8; w * h];
    for (p, l) in norm.chunks_exact(3).zip(lab.iter_mut()) {
        let d = 255 - p[0].min(p[1]).min(p[2]) as i32;
        if d <= td {
            continue;
        }
        let wgt = (d - td) as u64;
        total += wgt;
        let g = group(p, d);
        gh[g][d as usize] += wgt;
        count[g] += 1;
        *l = g as u8 + 1;
    }
    let weight: [u64; 4] = core::array::from_fn(|g| gh[g].iter().sum());
    // each group's colour: per channel, the median of its darker half (where
    // two inks overlap the pixel is darker than either, so a mean of the
    // darkest pixels would be pulled towards the overlap)
    let dmin: [i32; 4] = core::array::from_fn(|g| quantile(&gh[g], 1, 2));
    let mut ch = [[[0u64; 256]; 3]; 4];
    for (p, &l) in norm.chunks_exact(3).zip(&lab) {
        if l == 0 {
            continue;
        }
        let d = 255 - p[0].min(p[1]).min(p[2]) as i32;
        let g = (l - 1) as usize;
        if d >= dmin[g] {
            for c in 0..3 {
                ch[g][c][p[c] as usize] += 1;
            }
        }
    }
    let core: [[u8; 3]; 4] = core::array::from_fn(|g| core::array::from_fn(|c| quantile(&ch[g][c], 1, 2) as u8));
    let real = |g: usize| count[g] >= MIN_PIXELS && 255 - core[g].iter().min().copied().unwrap_or(255) >= MIN_DARKNESS;

    // the colour to keep, before refinement
    let chosen = match hint {
        Ink::Rgb(_) => None,
        Ink::Red => Some(REDS),
        Ink::Blue => Some(BLUES),
        Ink::Black => Some(GREY),
        _ => {
            let colourful = [REDS, BLUES, OTHER].into_iter().max_by_key(|&g| (weight[g], 3 - g)).unwrap_or(REDS);
            Some(if real(colourful) && weight[colourful] * 10 >= total { colourful } else { GREY })
        }
    };
    let first = match (hint, chosen) {
        (Ink::Rgb(c), _) => Some(normalize_pick(c, paper)),
        (_, Some(g)) => real(g).then_some(core[g]),
        _ => None,
    };
    let Some(first) = first else {
        let ink = match hint {
            Ink::Blue => BLUE,
            Ink::Red => RED,
            Ink::Auto if real(REDS) => RED,
            _ => BLACK,
        };
        return Estimate { ink, others: Vec::new() };
    };
    // another ink: a group of its own weight, another hue, and strokes of its
    // own (not the same strokes as the kept ink: the dark middle of a blue pen
    // line after JPEG's colour blur reads grey, but it lies right next to the
    // line's blue pixels, as black printed text under a seal mostly does not)
    // the pixels that carry the kept ink: its group, or (a pick) the dark
    // pixels on its line
    let near = Near::new(first);
    let target = |i: usize| match chosen {
        Some(g) => lab[i] as usize == g + 1,
        None => lab[i] != 0 && near.close(&norm[i * 3..i * 3 + 3]),
    };
    let others: Vec<[u8; 3]> = (0..4)
        .filter(|&g| {
            real(g)
                && weight[g] * OTHER_SHARE >= total
                && !same_hue(core[g], first)
                && !same_strokes(&lab, g as u8 + 1, w, h, target)
        })
        .map(|g| core[g])
        .collect();
    drop(lab);
    // the middle of a thin coloured line loses its colour to JPEG's chroma blur
    // and falls in the grey group, and a pick may be an edge pixel: take the
    // darkest quarter of every pixel on the line instead (but not the pixels
    // nearer another ink's line, such as red ink over black text)
    let refined = along(norm, first, td / 2, &others);
    // only ever darker along the same line (a pick on the middle of a stroke stays)
    let dark = |c: [u8; 3]| 255 - c[0].min(c[1]).min(c[2]);
    let ink = if dark(refined) > dark(first) { refined } else { first };
    Estimate { ink, others }
}

/// Half or more of the kept ink's pixels have a pixel of group `g` within
/// 2 pixels (Chebyshev distance).
fn same_strokes(lab: &[u8], g: u8, w: usize, h: usize, target: impl Fn(usize) -> bool) -> bool {
    const R: usize = 2;
    let (mut near, mut all) = (0u64, 0u64);
    for i in 0..w * h {
        if !target(i) {
            continue;
        }
        all += 1;
        let (x, y) = (i % w, i / w);
        let (xa, xb) = (x.saturating_sub(R), (x + R + 1).min(w));
        if (y.saturating_sub(R)..(y + R + 1).min(h)).any(|yy| lab[yy * w + xa..yy * w + xb].contains(&g)) {
            near += 1;
        }
    }
    all > 0 && near * 2 >= all
}

/// Within about 11 degrees of the white-to-colour line.
struct Near {
    u: [i64; 3],
    uu: i64,
}

impl Near {
    fn new(c: [u8; 3]) -> Near {
        let u = [255 - c[0] as i64, 255 - c[1] as i64, 255 - c[2] as i64];
        Near { u, uu: u[0] * u[0] + u[1] * u[1] + u[2] * u[2] }
    }
    fn close(&self, p: &[u8]) -> bool {
        let v = [255 - p[0] as i64, 255 - p[1] as i64, 255 - p[2] as i64];
        let dot = v[0] * self.u[0] + v[1] * self.u[1] + v[2] * self.u[2];
        let vv = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        // cos >= 0.98: dot^2 >= 0.9604 vv uu
        dot > 0 && dot * dot * 10_000 >= 9_604 * vv * self.uu
    }
}

/// Two inks within about 10 degrees of each other (seen from white).
fn same_hue(a: [u8; 3], b: [u8; 3]) -> bool {
    let u = [255 - a[0] as i64, 255 - a[1] as i64, 255 - a[2] as i64];
    let v = [255 - b[0] as i64, 255 - b[1] as i64, 255 - b[2] as i64];
    let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let (uu, vv) = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2], v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    // cos >= 0.985
    dot > 0 && dot * dot * 1_000_000 >= 970_225 * uu * vv
}

/// The smallest `d` with at least `num/den` of the weight at or below it.
fn quantile(h: &[u64; 256], num: u64, den: u64) -> i32 {
    let total: u64 = h.iter().sum();
    let mut acc = 0u64;
    for (d, &c) in h.iter().enumerate() {
        acc += c;
        if acc * den >= total * num {
            return d as i32;
        }
    }
    255
}

fn mean(s: [u64; 3], k: u64) -> [u8; 3] {
    let k = k.max(1);
    [((s[0] + k / 2) / k) as u8, ((s[1] + k / 2) / k) as u8, ((s[2] + k / 2) / k) as u8]
}

/// A colour picked on the picture, as it would look on white paper.
fn normalize_pick(c: [u8; 3], paper: [u8; 3]) -> [u8; 3] {
    let f = |c: u8, p: u8| {
        let p = p.max(16) as u32;
        ((c as u32 * 255 + p / 2) / p).min(255) as u8
    };
    [f(c[0], paper[0]), f(c[1], paper[1]), f(c[2], paper[2])]
}

/// Refine a colour: the darkest quarter of the pixels darker than `dmin` whose
/// colour lies within about 11 degrees of the white-to-colour line. A pick on
/// an edge pixel gives the colour of the middle of the stroke.
fn along(norm: &[u8], pick: [u8; 3], dmin: i32, others: &[[u8; 3]]) -> [u8; 3] {
    let dir = |c: [u8; 3]| {
        let u = [255 - c[0] as i64, 255 - c[1] as i64, 255 - c[2] as i64];
        (u, u[0] * u[0] + u[1] * u[1] + u[2] * u[2])
    };
    let (u, uu) = dir(pick);
    if uu < 24 * 24 {
        return pick;
    }
    let lines: Vec<([i64; 3], i64)> = others.iter().map(|&c| dir(c)).filter(|l| l.1 >= 24 * 24).collect();
    let close = |p: &[u8]| {
        let v = [255 - p[0] as i64, 255 - p[1] as i64, 255 - p[2] as i64];
        let dot = v[0] * u[0] + v[1] * u[1] + v[2] * u[2];
        let vv = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        // cos >= 0.98: dot^2 >= 0.9604 vv uu
        if dot <= 0 || dot * dot * 10_000 < 9_604 * vv * uu {
            return false;
        }
        // squared distance off a line: vv - dot^2 / uu, compared as vv uu - dot^2 over uu
        let mine = vv * uu - dot * dot;
        lines.iter().all(|&(o, oo)| {
            let d = v[0] * o[0] + v[1] * o[1] + v[2] * o[2];
            d <= 0 || (vv * oo - d * d) * uu >= mine * oo
        })
    };
    let mut hd = [0u64; 256];
    for p in norm.chunks_exact(3) {
        let d = 255 - p[0].min(p[1]).min(p[2]) as i32;
        if d > dmin && close(p) {
            hd[d as usize] += 1;
        }
    }
    if hd.iter().sum::<u64>() < MIN_PIXELS {
        return pick;
    }
    let dq = quantile(&hd, 3, 4);
    let (mut s, mut k) = ([0u64; 3], 0u64);
    for p in norm.chunks_exact(3) {
        let d = 255 - p[0].min(p[1]).min(p[2]) as i32;
        if d > dmin && d >= dq && close(p) {
            s[0] += p[0] as u64;
            s[1] += p[1] as u64;
            s[2] += p[2] as u64;
            k += 1;
        }
    }
    mean(s, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups() {
        let g = |c: [u8; 3]| group(&c, 255 - c[0].min(c[1]).min(c[2]) as i32);
        assert_eq!(g([200, 30, 40]), REDS);
        assert_eq!(g([230, 140, 150]), REDS); // light edge of the same ink
        assert_eq!(g([180, 20, 90]), REDS); // crimson
        assert_eq!(g([220, 90, 30]), REDS); // vermilion
        assert_eq!(g([30, 50, 160]), BLUES);
        assert_eq!(g([90, 60, 170]), BLUES); // violet
        assert_eq!(g([30, 30, 30]), GREY);
        assert_eq!(g([60, 50, 45]), GREY);
        assert_eq!(g([40, 140, 60]), OTHER);
    }
}
