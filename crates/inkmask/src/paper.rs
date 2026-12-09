//! Paper colour per block, ink-covered blocks filled in from their
//! neighbours, and the picture divided by it.
use crate::over_white;
use alloc::vec;
use alloc::vec::Vec;

/// Paper colour at the centre of each block.
pub(crate) struct Paper {
    /// Block side in pixels.
    b: usize,
    gw: usize,
    gh: usize,
    /// Paper colour per block, row by row.
    grid: Vec<[f32; 3]>,
    /// Mean paper colour.
    pub mean: [u8; 3],
}

/// Block side: about a fortieth of the picture's geometric mean side, 8..=96.
fn block_size(w: usize, h: usize) -> usize {
    (crate::num::isqrt((w * h) as u64) as usize / 40).clamp(8, 96)
}

#[inline]
fn min3(p: [u8; 3]) -> u8 {
    p[0].min(p[1]).min(p[2])
}

/// The brightest fifth of each `b`-pixel block (by darkest channel), averaged.
fn candidates(rgba: &[u8], w: usize, h: usize, b: usize) -> Vec<[f32; 3]> {
    let (gw, gh) = (w.div_ceil(b), h.div_ceil(b));
    let mut cand = vec![[0f32; 3]; gw * gh];
    let mut mins: Vec<u8> = Vec::with_capacity(b * b);
    for gy in 0..gh {
        let (ya, yb) = (gy * b, ((gy + 1) * b).min(h));
        for gx in 0..gw {
            let (xa, xb) = (gx * b, ((gx + 1) * b).min(w));
            mins.clear();
            for y in ya..yb {
                for p in rgba[(y * w + xa) * 4..(y * w + xb) * 4].chunks_exact(4) {
                    mins.push(min3(over_white(p)));
                }
            }
            let k = mins.len().div_ceil(5);
            let at = mins.len() - k;
            let q = *mins.select_nth_unstable(at).1;
            let (mut s, mut k) = ([0u32; 3], 0u32);
            for y in ya..yb {
                for p in rgba[(y * w + xa) * 4..(y * w + xb) * 4].chunks_exact(4) {
                    let c = over_white(p);
                    if min3(c) >= q {
                        s[0] += c[0] as u32;
                        s[1] += c[1] as u32;
                        s[2] += c[2] as u32;
                        k += 1;
                    }
                }
            }
            let k = k.max(1) as f32;
            cand[gy * gw + gx] = [s[0] as f32 / k, s[1] as f32 / k, s[2] as f32 / k];
        }
    }
    cand
}

/// Bilinear sample of a block grid at pixel position (x, y).
fn sample(grid: &[[f32; 3]], gw: usize, gh: usize, b: usize, x: f32, y: f32) -> [f32; 3] {
    let fx = (x / b as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
    let fy = (y / b as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
    let (x0, y0) = (fx as usize, fy as usize);
    let (x1, y1) = ((x0 + 1).min(gw - 1), (y0 + 1).min(gh - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    core::array::from_fn(|k| {
        let a = grid[y0 * gw + x0][k] * (1.0 - tx) + grid[y0 * gw + x1][k] * tx;
        let c = grid[y1 * gw + x0][k] * (1.0 - tx) + grid[y1 * gw + x1][k] * tx;
        a * (1.0 - ty) + c * ty
    })
}

/// Measure the paper colour of every block and fill in the ink-covered ones:
/// first on coarse blocks (lighting, ink-covered areas filled in), then on
/// blocks a quarter of that side, each kept when it has the paper tint and is
/// not much darker than the coarse paper there (so a hard shadow edge is
/// followed four times closer).
pub(crate) fn estimate(rgba: &[u8], w: usize, h: usize) -> Paper {
    let b = block_size(w, h);
    let (gw, gh) = (w.div_ceil(b), h.div_ceil(b));
    let cand = candidates(rgba, w, h, b);
    let (valid, kref) = paper_blocks(&cand, gw, gh);
    let wt: Vec<f32> = valid.iter().map(|&v| if v { 1.0 } else { 0.0 }).collect();
    let coarse = smooth(&push_pull(&cand, &wt, gw, gh), gw, gh);

    let bf = (b / 4).max(4);
    let (fw, fh) = (w.div_ceil(bf), h.div_ceil(bf));
    let mut fine = candidates(rgba, w, h, bf);
    for fy in 0..fh {
        for fx in 0..fw {
            let cx = ((fx * bf + ((fx + 1) * bf).min(w)) as f32) / 2.0;
            let cy = ((fy * bf + ((fy + 1) * bf).min(h)) as f32) / 2.0;
            let c = sample(&coarse, gw, gh, b, cx, cy);
            let f = &mut fine[fy * fw + fx];
            let (mf, mc) = (f[0].min(f[1]).min(f[2]), c[0].min(c[1]).min(c[2]));
            if !(tint_ok(f, &kref) && mf >= 0.45 * mc) {
                *f = c;
            }
        }
    }
    let grid = smooth(&fine, fw, fh);

    let mut sum = [0f64; 3];
    for g in &grid {
        for c in 0..3 {
            sum[c] += g[c] as f64;
        }
    }
    let k = grid.len() as f64;
    let r = |v: f64| (v / k + 0.5).clamp(0.0, 255.0) as u8;
    let mean = [r(sum[0]), r(sum[1]), r(sum[2])];
    Paper { b: bf, gw: fw, gh: fh, grid, mean }
}

/// Colour over its largest channel.
fn tint(c: &[f32; 3]) -> [f32; 3] {
    let l = c[0].max(c[1]).max(c[2]).max(1.0);
    [c[0] / l, c[1] / l, c[2] / l]
}

fn tint_ok(c: &[f32; 3], kref: &[f32; 3]) -> bool {
    let k = tint(c);
    (0..3).all(|i| (k[i] - kref[i]).abs() <= 0.10)
}

/// A block is paper when its tint is the page's paper tint, it is not very
/// dark for the page, and not much darker than the paper blocks near it.
fn paper_blocks(cand: &[[f32; 3]], gw: usize, gh: usize) -> (Vec<bool>, [f32; 3]) {
    let cells = cand.len();
    // brightness: the darkest channel (ink of any colour absorbs one strongly)
    let m: Vec<f32> = cand.iter().map(|c| c[0].min(c[1]).min(c[2])).collect();
    let mut sorted: Vec<u32> = m.iter().map(|&v| (v * 16.0) as u32).collect();
    sorted.sort_unstable();
    let mref = (sorted[(cells - 1) * 9 / 10] as f32 / 16.0).max(1.0);
    // tint: median over the bright blocks
    let mut kref = [1f32; 3];
    for (ch, kr) in kref.iter_mut().enumerate() {
        let mut ks: Vec<u32> = cand
            .iter()
            .zip(&m)
            .filter(|(_, mv)| **mv >= 0.7 * mref)
            .map(|(c, _)| (tint(c)[ch] * 4096.0) as u32)
            .collect();
        if !ks.is_empty() {
            ks.sort_unstable();
            *kr = ks[ks.len() / 2] as f32 / 4096.0;
        }
    }
    let tinted: Vec<bool> = cand.iter().zip(&m).map(|(c, &mv)| mv >= 0.25 * mref && tint_ok(c, &kref)).collect();
    // not much darker than the brightest paper block within two blocks
    let mut valid = vec![false; cells];
    for gy in 0..gh {
        for gx in 0..gw {
            let i = gy * gw + gx;
            if !tinted[i] {
                continue;
            }
            let mut best = 0f32;
            for y in gy.saturating_sub(2)..(gy + 3).min(gh) {
                for x in gx.saturating_sub(2)..(gx + 3).min(gw) {
                    if tinted[y * gw + x] {
                        best = best.max(m[y * gw + x]);
                    }
                }
            }
            valid[i] = m[i] >= 0.4 * best;
        }
    }
    (valid, kref)
}

/// Fill cells of weight 0 from the cells around them: a pyramid of weighted
/// means (push), then each level takes from the coarser one what its own
/// weight lacks (pull). Cells of weight 1 keep their value.
fn push_pull(v: &[[f32; 3]], wt: &[f32], gw: usize, gh: usize) -> Vec<[f32; 3]> {
    if gw * gh == 1 {
        return vec![if wt[0] > 0.0 { v[0] } else { [255.0; 3] }];
    }
    let (cw, ch) = (gw.div_ceil(2), gh.div_ceil(2));
    let mut cv = vec![[0f32; 3]; cw * ch];
    let mut cwt = vec![0f32; cw * ch];
    for y in 0..gh {
        for x in 0..gw {
            let (i, c) = (y * gw + x, (y / 2) * cw + x / 2);
            for k in 0..3 {
                cv[c][k] += v[i][k] * wt[i];
            }
            cwt[c] += wt[i];
        }
    }
    for (c, wsum) in cv.iter_mut().zip(cwt.iter_mut()) {
        if *wsum > 0.0 {
            for k in c.iter_mut() {
                *k /= *wsum;
            }
        }
        *wsum = wsum.min(1.0);
    }
    let coarse = push_pull(&cv, &cwt, cw, ch);
    let mut out = vec![[0f32; 3]; gw * gh];
    for y in 0..gh {
        // centre of fine cell y in coarse cell units, bilinear between centres
        let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (ch - 1) as f32);
        let (y0, ty) = (fy as usize, fy - (fy as usize) as f32);
        let y1 = (y0 + 1).min(ch - 1);
        for x in 0..gw {
            let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (cw - 1) as f32);
            let (x0, tx) = (fx as usize, fx - (fx as usize) as f32);
            let x1 = (x0 + 1).min(cw - 1);
            let i = y * gw + x;
            let a = wt[i].min(1.0);
            for k in 0..3 {
                let top = coarse[y0 * cw + x0][k] * (1.0 - tx) + coarse[y0 * cw + x1][k] * tx;
                let bot = coarse[y1 * cw + x0][k] * (1.0 - tx) + coarse[y1 * cw + x1][k] * tx;
                let c = top * (1.0 - ty) + bot * ty;
                out[i][k] = v[i][k] * a + c * (1.0 - a);
            }
        }
    }
    out
}

/// One 3 x 3 binomial pass (1 2 1), edges clamped.
fn smooth(g: &[[f32; 3]], gw: usize, gh: usize) -> Vec<[f32; 3]> {
    let at = |x: isize, y: isize| g[(y.clamp(0, gh as isize - 1) as usize) * gw + x.clamp(0, gw as isize - 1) as usize];
    let mut out = vec![[0f32; 3]; g.len()];
    for y in 0..gh as isize {
        for x in 0..gw as isize {
            let mut acc = [0f32; 3];
            for (dy, wy) in [(-1isize, 1f32), (0, 2.0), (1, 1.0)] {
                for (dx, wx) in [(-1isize, 1f32), (0, 2.0), (1, 1.0)] {
                    let p = at(x + dx, y + dy);
                    for k in 0..3 {
                        acc[k] += p[k] * wy * wx;
                    }
                }
            }
            out[y as usize * gw + x as usize] = [acc[0] / 16.0, acc[1] / 16.0, acc[2] / 16.0];
        }
    }
    out
}

/// Brightness tolerance of the shadow-edge weighting, squared (12 levels).
const EDGE_S: u64 = 144;

/// Every pixel over white, divided by its paper colour (bilinear between
/// block centres, or the mean paper colour without `flatten`), as 0..=255,
/// 3 bytes a pixel at the front of a buffer of 4 bytes a pixel.
pub(crate) fn normalize(rgba: &[u8], w: usize, h: usize, p: &Paper, flatten: bool) -> Vec<u8> {
    // 255 / paper in 16.16, per block; paper is taken as at least 16
    let recip = |c: f32| (255u32 << 16) / (((c + 0.5) as u32).clamp(16, 255));
    let mut out = vec![0u8; w * h * 4];
    if !flatten {
        let r = [recip(p.mean[0] as f32), recip(p.mean[1] as f32), recip(p.mean[2] as f32)];
        let luts: [[u8; 256]; 3] =
            core::array::from_fn(|c| core::array::from_fn(|v| ((v as u32 * r[c] + (1 << 15)) >> 16).min(255) as u8));
        for (o, px) in out[..w * h * 3].chunks_exact_mut(3).zip(rgba.chunks_exact(4)) {
            let q = over_white(px);
            o.copy_from_slice(&[luts[0][q[0] as usize], luts[1][q[1] as usize], luts[2][q[2] as usize]]);
        }
        return out;
    }
    let (b, gw, gh) = (p.b, p.gw, p.gh);
    let rg: Vec<[u32; 3]> = p.grid.iter().map(|c| [recip(c[0]), recip(c[1]), recip(c[2])]).collect();
    // position of a pixel between block centres: (lower cell, weight of the upper in 0..=256)
    let place = |i: usize, cells: usize| {
        let f = (((2 * i + 1) * 256) / (2 * b)) as isize - 128;
        let f = f.clamp(0, ((cells - 1) * 256) as isize) as usize;
        let c0 = f >> 8;
        (c0, (c0 + 1).min(cells - 1), (f & 255) as u32)
    };
    let xs: Vec<(usize, usize, u32)> = (0..w).map(|x| place(x, gw)).collect();
    // brightness (darkest channel) of each block's paper, and the cells whose
    // four corners differ by more than 12 %: a hard shadow edge runs there
    let mg: Vec<i64> = p.grid.iter().map(|c| (c[0].min(c[1]).min(c[2]) + 0.5) as i64).collect();
    let corners = |y0: usize, x0: usize| {
        let (y1, x1) = ((y0 + 1).min(gh - 1), (x0 + 1).min(gw - 1));
        [y0 * gw + x0, y0 * gw + x1, y1 * gw + x0, y1 * gw + x1]
    };
    let edge: Vec<bool> = (0..gw * gh)
        .map(|i| {
            let c = corners(i / gw, i % gw);
            let (lo, hi) = c.iter().fold((i64::MAX, 0), |(lo, hi), &j| (lo.min(mg[j]), hi.max(mg[j])));
            hi * 100 > lo * 112
        })
        .collect();
    let mut row = vec![[0u32; 3]; gw];
    for y in 0..h {
        let (y0, y1, ty) = place(y, gh);
        for (gx, r) in row.iter_mut().enumerate() {
            let (a, c) = (rg[y0 * gw + gx], rg[y1 * gw + gx]);
            for k in 0..3 {
                r[k] = (a[k] * (256 - ty) + c[k] * ty + 128) >> 8;
            }
        }
        let src = &rgba[y * w * 4..(y + 1) * w * 4];
        let dst = &mut out[y * w * 3..(y + 1) * w * 3];
        for (x, &(x0, x1, tx)) in xs.iter().enumerate() {
            let q = over_white(&src[x * 4..x * 4 + 4]);
            if edge[y0 * gw + x0] {
                // across a shadow edge, a pixel as bright as one corner's paper is
                // that corner's paper: weight the corners by how close their
                // brightness is to the pixel's (a pixel darker than every corner
                // is ink and keeps the plain bilinear paper)
                let ids = corners(y0, x0);
                let mp = min3(q) as i64;
                let lo = ids.iter().map(|&j| mg[j]).min().unwrap_or(0);
                if mp * 100 >= lo * 85 {
                    let (tx, ty) = (tx as u64, ty as u64);
                    let bil = [(256 - tx) * (256 - ty), tx * (256 - ty), (256 - tx) * ty, tx * ty];
                    let (mut acc, mut wsum) = ([0u64; 3], 0u64);
                    for (&j, &bw) in ids.iter().zip(&bil) {
                        let d = mp - mg[j];
                        let wt = bw * ((EDGE_S << 10) / (EDGE_S + (d * d) as u64));
                        wsum += wt;
                        for k in 0..3 {
                            acc[k] += wt * rg[j][k] as u64;
                        }
                    }
                    let wsum = wsum.max(1);
                    for k in 0..3 {
                        let r = (acc[k] + wsum / 2) / wsum;
                        dst[x * 3 + k] = ((q[k] as u64 * r + (1 << 15)) >> 16).min(255) as u8;
                    }
                    continue;
                }
            }
            let (a, c) = (row[x0], row[x1]);
            for k in 0..3 {
                let r = (a[k] * (256 - tx) + c[k] * tx + 128) >> 8;
                dst[x * 3 + k] = ((q[k] as u32 * r + (1 << 15)) >> 16).min(255) as u8;
            }
        }
    }
    out
}
