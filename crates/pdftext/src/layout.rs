//! Reading order: glyphs printed again on themselves, lines and words.
//!
//! Lines follow P26: glyphs are grouped by writing direction, sorted by
//! baseline (rounded to 0.1 pt) then position, and a glyph joins the current
//! line when its baseline is within 0.4 × its size of the line's first glyph.
//! Within a line, a gap over 0.2 × the size is a space.

use crate::math::tenths;
use crate::{BBox, Line, PageText, PaintOp};
use alloc::string::String;
use alloc::vec::Vec;

/// Unit vector of a direction.
fn dvec(dir: u16) -> (f64, f64) {
    match dir {
        90 => (0.0, 1.0),
        180 => (-1.0, 0.0),
        270 => (0.0, -1.0),
        _ => (1.0, 0.0),
    }
}

/// (u, v): position along and across the writing direction (P26 `frame`).
fn frame(x: f64, y: f64, dir: u16) -> (f64, f64) {
    let (d0, d1) = dvec(dir);
    (x * d0 + y * d1, -x * d1 + y * d0)
}

/// Turns page space into display space for a page turned `rot` degrees
/// clockwise; returns the point and the direction as shown.
pub(crate) fn display(x: f64, y: f64, dir: u16, rot: i32) -> (f64, f64, u16) {
    match rot {
        90 => (y, -x, (dir + 270) % 360),
        180 => (-x, -y, (dir + 180) % 360),
        270 => (-y, x, (dir + 90) % 360),
        _ => (x, y, dir),
    }
}

/// Reading order of directions: left to right first.
fn dir_rank(d: u16) -> u8 {
    match d {
        0 => 0,
        90 => 1,
        270 => 2,
        _ => 3,
    }
}

/// Where a glyph stands on the page turned `rot`: its direction as shown, and
/// (u, v) along and across it.
pub(crate) fn place(t: &PageText, i: u32, rot: i32) -> (u16, f64, f64) {
    let g = &t.glyphs[i as usize];
    let (x, y, d) = display(g.x as f64, g.y as f64, g.dir, rot);
    let (u, v) = frame(x, y, d);
    (d, u, v)
}

pub(crate) struct Row {
    pub(crate) dir: u16,
    pub(crate) v: f64,
    /// (u, v, glyph index)
    pub(crate) g: Vec<(f64, f64, u32)>,
}

/// Groups glyph indices into rows (P26 `lines`).
pub(crate) fn rows(t: &PageText, idx: impl Iterator<Item = u32>, rot: i32) -> Vec<Row> {
    let mut items: Vec<(u8, u16, i64, f64, f64, u32)> = idx
        .map(|i| {
            let (d, u, v) = place(t, i, rot);
            (dir_rank(d), d, -tenths(v), u, v, i)
        })
        .collect();
    items.sort_by(|a, b| (a.0, a.2).cmp(&(b.0, b.2)).then(a.3.total_cmp(&b.3)));
    let mut out: Vec<Row> = Vec::new();
    for (_, d, _, u, v, i) in items {
        let size = (t.glyphs[i as usize].size as f64).max(1.0);
        if let Some(r) = out.last_mut() {
            if r.dir == d && (r.v - v).abs() < size * 0.4 {
                r.g.push((u, v, i));
                continue;
            }
        }
        out.push(Row {
            dir: d,
            v,
            g: alloc::vec![(u, v, i)],
        });
    }
    for r in &mut out {
        r.g.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    out
}

/// Drops glyphs printed again on themselves: the same character within 0.1
/// × size along the line and 0.2 × size across it of a glyph already kept
/// in the line (the last 24 kept are compared, as P26). Hancom PDFs print
/// bold and shadowed text this way; wider tolerances (0.3) eat the dots of
/// tables of contents.
pub(crate) fn dedupe(t: &mut PageText) {
    let n = t.glyphs.len();
    if n == 0 {
        return;
    }
    let rs = rows(t, 0..n as u32, 0);
    // kept_as[i] = index of the glyph that stands for i
    let mut keep_of: Vec<u32> = (0..n as u32).collect();
    let mut removed = 0u32;
    for r in &rs {
        let mut seen: Vec<(f64, f64, char, u32)> = Vec::new();
        for &(u, v, i) in &r.g {
            let g = &t.glyphs[i as usize];
            let s = g.size as f64;
            let lo = seen.len().saturating_sub(24);
            if let Some(&(_, _, _, k)) = seen[lo..].iter().find(|(pu, pv, c, _)| {
                *c == g.ch && (u - pu).abs() < s * 0.1 && (v - pv).abs() < s * 0.2
            }) {
                keep_of[i as usize] = k;
                removed += 1;
                continue;
            }
            seen.push((u, v, g.ch, i));
        }
    }
    if removed == 0 {
        return;
    }
    // keep the first-painted glyph of each group in place, renumber
    let mut new_index: Vec<u32> = alloc::vec![u32::MAX; n];
    let mut out = Vec::with_capacity(n - removed as usize);
    for i in 0..n {
        if keep_of[i] as usize == i {
            new_index[i] = out.len() as u32;
            out.push(t.glyphs[i]);
        }
    }
    for i in 0..n {
        if keep_of[i] as usize != i {
            new_index[i] = new_index[keep_of[i] as usize];
        }
    }
    t.glyphs = out;
    t.removed_duplicates = removed;
    for op in &mut t.paint {
        if let PaintOp::Glyph {
            glyph_index: Some(k),
            ..
        } = op
        {
            *k = new_index[*k as usize];
        }
    }
}

/// The lines of a page in reading order: left-to-right lines top to bottom,
/// then upward, downward and upside-down text (as the page is shown, after
/// `/Rotate`).
pub fn lines(t: &PageText) -> Vec<Line> {
    let all = 0..t.glyphs.len() as u32;
    rows(t, all, t.rotate).iter().map(|r| line(t, r)).collect()
}

/// The line of text a row of glyphs is.
pub(crate) fn line(t: &PageText, r: &Row) -> Line {
    let mut s = String::new();
    let mut chars = Vec::with_capacity(r.g.len());
    let mut end: Option<f64> = None;
    let mut size = 0f32;
    let mut bb: Option<[f64; 4]> = None;
    for &(u, _, i) in &r.g {
        let g = &t.glyphs[i as usize];
        let gs = g.size as f64;
        if let Some(e) = end {
            if u - e > gs * 0.2 && !s.ends_with(' ') && g.ch != ' ' {
                s.push(' ');
                chars.push(u32::MAX);
            }
        }
        s.push(g.ch);
        chars.push(i);
        end = Some(u + g.adv as f64);
        size = size.max(g.size);
        // glyph box in page space
        let (d0, d1) = dvec(g.dir);
        let (n0, n1) = (-d1, d0);
        let (x, y, a) = (g.x as f64, g.y as f64, g.adv as f64);
        for (p, q) in [(0.0, -0.2), (a, -0.2), (0.0, 0.8), (a, 0.8)] {
            let px = x + d0 * p + n0 * q * gs;
            let py = y + d1 * p + n1 * q * gs;
            bb = Some(match bb {
                None => [px, py, px, py],
                Some(o) => [o[0].min(px), o[1].min(py), o[2].max(px), o[3].max(py)],
            });
        }
    }
    let b = bb.unwrap_or([0.0; 4]);
    let pdir = t.glyphs[r.g[0].2 as usize].dir;
    Line {
        text: s,
        dir: pdir,
        bbox: BBox {
            x0: b[0] as f32,
            y0: b[1] as f32,
            x1: b[2] as f32,
            y1: b[3] as f32,
        },
        size,
        chars,
    }
}

/// Plain text of pages: each line, then a newline; each page ends with a
/// form feed (as pdftotext).
pub fn plain(pages: &[PageText]) -> String {
    let mut s = String::new();
    for p in pages {
        for l in lines(p) {
            s.push_str(&l.text);
            s.push('\n');
        }
        s.push('\x0c');
    }
    s
}
