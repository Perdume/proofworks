//! Tables from glyph positions and ruling lines (P27).
//!
//! Lattice: horizontal and vertical segments longer than 3 pt, those within
//! 1.5 pt of each other taken as one line, grouped into tables by which
//! lines touch (several tables on a page stay apart). Cell borders are the
//! line positions; two neighbouring cells merge where no line runs between
//! them (merged headers, both ways). Each glyph goes to the cell its centre
//! is in.
//!
//! Stream (no lines): rows with at least two chunks (gap over 0.8 × size);
//! words split at gaps over 0.25 × size; columns anchored where word left or
//! right edges repeat within 1.5 pt in at least 25 % of the rows; anchors one
//! word matches together are one column; a word with no anchor joins the
//! word before it, unless it is more than a font size away: then the column
//! whose extent holds its middle (or the nearest).

use crate::{BBox, Cell, Glyph, Mode, PageText, Table};
use alloc::string::String;
use alloc::vec::Vec;

/// Tables of a page (see the module notes). [`Mode::Auto`] gives the lattice
/// tables when there are any, else the stream table.
pub fn tables(t: &PageText, mode: Mode) -> Vec<Table> {
    match mode {
        Mode::Lattice => lattice(t),
        Mode::Stream => stream(t).into_iter().collect(),
        Mode::Auto => {
            let l = lattice(t);
            if l.is_empty() {
                stream(t).into_iter().collect()
            } else {
                l
            }
        }
    }
}

const TOL: f64 = 1.5;

struct UF(Vec<usize>);
impl UF {
    fn new(n: usize) -> UF {
        UF((0..n).collect())
    }
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

/// A ruling line: position across, extent along.
#[derive(Clone, Copy, Debug)]
struct RLine {
    at: f64,
    a: f64,
    b: f64,
}

/// Clusters (pos, a, b) by pos within TOL (chained), merging extents that
/// touch within TOL.
fn rlines(mut v: Vec<(f64, f64, f64)>) -> Vec<RLine> {
    v.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let mut j = i + 1;
        while j < v.len() && v[j].0 - v[j - 1].0 <= TOL {
            j += 1;
        }
        let grp = &mut v[i..j];
        let at = grp.iter().map(|g| g.0).sum::<f64>() / grp.len() as f64;
        grp.sort_by(|x, y| x.1.total_cmp(&y.1));
        let (mut a, mut b) = (grp[0].1, grp[0].2);
        for g in grp.iter().skip(1) {
            if g.1 <= b + TOL {
                b = b.max(g.2);
            } else {
                out.push(RLine { at, a, b });
                a = g.1;
                b = g.2;
            }
        }
        out.push(RLine { at, a, b });
        i = j;
    }
    out
}

fn positions(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<Vec<f64>> = Vec::new();
    for x in v {
        match out.last_mut() {
            Some(c) if x - c[c.len() - 1] <= TOL => c.push(x),
            _ => out.push(alloc::vec![x]),
        }
    }
    out.iter()
        .map(|c| c.iter().sum::<f64>() / c.len() as f64)
        .collect()
}

/// Text of a set of glyphs: rows by baseline, a space where the gap is over
/// 0.2 × size, rows joined with a space.
fn text_of(gl: &mut [&Glyph]) -> String {
    gl.sort_by(|a, b| {
        (-crate::math::tenths(a.y as f64))
            .cmp(&-crate::math::tenths(b.y as f64))
            .then(a.x.total_cmp(&b.x))
    });
    let mut rows: Vec<(f64, Vec<&Glyph>)> = Vec::new();
    for g in gl.iter() {
        let s = (g.size as f64).max(1.0);
        match rows.last_mut() {
            Some(r) if (r.0 - g.y as f64).abs() < s * 0.4 => r.1.push(g),
            _ => rows.push((g.y as f64, alloc::vec![*g])),
        }
    }
    let mut out = String::new();
    for (_, mut r) in rows {
        r.sort_by(|a, b| a.x.total_cmp(&b.x));
        if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        let mut end: Option<f64> = None;
        for g in r {
            if let Some(e) = end {
                if g.x as f64 - e > g.size as f64 * 0.2 && !out.ends_with(' ') && g.ch != ' ' {
                    out.push(' ');
                }
            }
            if !(g.ch == ' ' && (out.is_empty() || out.ends_with(' '))) {
                out.push(g.ch);
            }
            end = Some(g.x as f64 + g.adv as f64);
        }
    }
    let t = out.trim_end();
    String::from(t)
}

fn lattice(t: &PageText) -> Vec<Table> {
    let mut hs = Vec::new();
    let mut vs = Vec::new();
    for s in &t.segments {
        let (x0, y0, x1, y1) = (s.x0 as f64, s.y0 as f64, s.x1 as f64, s.y1 as f64);
        if (y0 - y1).abs() < 0.5 && (x0 - x1).abs() > 3.0 {
            hs.push(((y0 + y1) / 2.0, x0.min(x1), x0.max(x1)));
        } else if (x0 - x1).abs() < 0.5 && (y0 - y1).abs() > 3.0 {
            vs.push(((x0 + x1) / 2.0, y0.min(y1), y0.max(y1)));
        }
    }
    if hs.len() < 2 || vs.len() < 2 {
        return Vec::new();
    }
    let h = rlines(hs);
    let v = rlines(vs);
    if h.len() > 20_000 || v.len() > 20_000 {
        return Vec::new();
    }
    // lines that touch belong to one table
    let nh = h.len();
    let mut uf = UF::new(nh + v.len());
    let t2 = 2.0;
    for (i, hl) in h.iter().enumerate() {
        for (j, vl) in v.iter().enumerate() {
            if vl.at >= hl.a - t2 && vl.at <= hl.b + t2 && hl.at >= vl.a - t2 && hl.at <= vl.b + t2
            {
                uf.union(i, nh + j);
            }
        }
    }
    let mut groups: Vec<(usize, Vec<usize>, Vec<usize>)> = Vec::new();
    for i in 0..nh + v.len() {
        let r = uf.find(i);
        let gi = match groups.iter().position(|g| g.0 == r) {
            Some(k) => k,
            None => {
                groups.push((r, Vec::new(), Vec::new()));
                groups.len() - 1
            }
        };
        if i < nh {
            groups[gi].1.push(i);
        } else {
            groups[gi].2.push(i - nh);
        }
    }
    let glyphs: Vec<&Glyph> = t.glyphs.iter().filter(|g| g.dir == 0).collect();
    let mut out = Vec::new();
    for (_, hi, vi) in groups {
        if hi.len() < 2 || vi.len() < 2 {
            continue;
        }
        let gh: Vec<RLine> = hi.iter().map(|&i| h[i]).collect();
        let gv: Vec<RLine> = vi.iter().map(|&i| v[i]).collect();
        let mut ys = positions(gh.iter().map(|l| l.at).collect());
        ys.reverse();
        let xs = positions(gv.iter().map(|l| l.at).collect());
        if ys.len() < 2 || xs.len() < 2 {
            continue;
        }
        let (nr, nc) = (ys.len() - 1, xs.len() - 1);
        if nr * nc < 2 || nr * nc > 200_000 {
            continue;
        }
        let has_v = |c: usize, r: usize| {
            let x = xs[c];
            let mid = (ys[r] + ys[r + 1]) / 2.0;
            gv.iter()
                .any(|l| (l.at - x).abs() <= TOL && l.a <= mid && mid <= l.b)
        };
        let has_h = |r: usize, c: usize| {
            let y = ys[r];
            let mid = (xs[c] + xs[c + 1]) / 2.0;
            gh.iter()
                .any(|l| (l.at - y).abs() <= TOL && l.a <= mid && mid <= l.b)
        };
        let mut cu = UF::new(nr * nc);
        for r in 0..nr {
            for c in 0..nc {
                if c + 1 < nc && !has_v(c + 1, r) {
                    cu.union(r * nc + c, r * nc + c + 1);
                }
                if r + 1 < nr && !has_h(r + 1, c) {
                    cu.union(r * nc + c, (r + 1) * nc + c);
                }
            }
        }
        // region rectangles
        let mut rect: Vec<[usize; 4]> = alloc::vec![[usize::MAX, usize::MAX, 0, 0]; nr * nc];
        for r in 0..nr {
            for c in 0..nc {
                let k = cu.find(r * nc + c);
                let e = &mut rect[k];
                e[0] = e[0].min(r);
                e[1] = e[1].min(c);
                e[2] = e[2].max(r);
                e[3] = e[3].max(c);
            }
        }
        // a whole table with no inner borders is a box, not a table
        if rect[cu.find(0)] == [0, 0, nr - 1, nc - 1] {
            continue;
        }
        let mut owner: Vec<usize> = alloc::vec![usize::MAX; nr * nc];
        let mut cells: Vec<Vec<Cell>> = (0..nr)
            .map(|_| (0..nc).map(|_| Cell::default()).collect())
            .collect();
        for r in 0..nr {
            for c in 0..nc {
                if owner[r * nc + c] != usize::MAX {
                    continue;
                }
                let k = cu.find(r * nc + c);
                let e = rect[k];
                let (r1, c1) = (e[2].max(r), e[3].max(c));
                for rr in r..=r1 {
                    for cc in c..=c1 {
                        if owner[rr * nc + cc] == usize::MAX {
                            owner[rr * nc + cc] = r * nc + c;
                        }
                    }
                }
                cells[r][c].row_span = (r1 - r + 1) as u32;
                cells[r][c].col_span = (c1 - c + 1) as u32;
            }
        }
        // glyphs to cells
        let mut bins: Vec<Vec<&Glyph>> = alloc::vec![Vec::new(); nr * nc];
        let (top, bottom, left, right) = (ys[0], ys[nr], xs[0], xs[nc]);
        for g in &glyphs {
            let cx = g.x as f64 + g.adv as f64 / 2.0;
            let cy = g.y as f64 + 0.25 * g.size as f64;
            if cx < left || cx >= right || cy > top || cy <= bottom {
                continue;
            }
            let c = xs
                .partition_point(|&x| x <= cx)
                .saturating_sub(1)
                .min(nc - 1);
            let r = ys
                .partition_point(|&y| y >= cy)
                .saturating_sub(1)
                .min(nr - 1);
            bins[owner[r * nc + c]].push(g);
        }
        for (k, b) in bins.iter_mut().enumerate() {
            if !b.is_empty() {
                cells[k / nc][k % nc].text = text_of(b);
            }
        }
        out.push(Table {
            rows: cells,
            bbox: BBox {
                x0: left as f32,
                y0: bottom as f32,
                x1: right as f32,
                y1: top as f32,
            },
            mode: Mode::Lattice,
        });
    }
    out.sort_by(|a, b| {
        b.bbox
            .y1
            .total_cmp(&a.bbox.y1)
            .then(a.bbox.x0.total_cmp(&b.bbox.x0))
    });
    out
}

struct Word {
    x0: f64,
    x1: f64,
    text: String,
    size: f64,
}

fn stream(t: &PageText) -> Option<Table> {
    let mut gl: Vec<&Glyph> = t.glyphs.iter().filter(|g| g.dir == 0).collect();
    gl.sort_by(|a, b| {
        (-crate::math::tenths(a.y as f64))
            .cmp(&-crate::math::tenths(b.y as f64))
            .then(a.x.total_cmp(&b.x))
    });
    // rows by baseline
    let mut rows: Vec<(f64, Vec<&Glyph>)> = Vec::new();
    for g in gl {
        match rows.last_mut() {
            Some(r) if (r.0 - g.y as f64).abs() < g.size as f64 * 0.4 => r.1.push(g),
            _ => rows.push((g.y as f64, alloc::vec![g])),
        }
    }
    // keep rows with at least two chunks (gap over 0.8 x size, blank chunks dropped)
    let mut kept: Vec<(f64, Vec<&Glyph>)> = Vec::new();
    for (y, mut r) in rows {
        r.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut chunks = 0;
        let mut cur_nonblank = false;
        let mut end: Option<f64> = None;
        for g in &r {
            let new = match end {
                Some(e) => g.x as f64 - e > g.size as f64 * 0.8,
                None => true,
            };
            if new {
                if cur_nonblank {
                    chunks += 1;
                }
                cur_nonblank = false;
                end = Some(g.x as f64 + g.adv as f64);
            } else {
                end = Some(end.unwrap_or(0.0).max(g.x as f64 + g.adv as f64));
            }
            cur_nonblank |= !g.ch.is_whitespace();
        }
        if cur_nonblank {
            chunks += 1;
        }
        if chunks >= 2 {
            kept.push((y, r));
        }
    }
    let n = kept.len();
    if n == 0 {
        return None;
    }
    let words: Vec<Vec<Word>> = kept
        .iter()
        .map(|(_, r)| {
            let mut ws: Vec<Word> = Vec::new();
            for g in r {
                let (x, s) = (g.x as f64, g.size as f64);
                match ws.last_mut() {
                    Some(w) if x - w.x1 <= s * 0.25 => {
                        w.x1 = x + g.adv as f64;
                        w.text.push(g.ch);
                    }
                    _ => {
                        let mut text = String::new();
                        text.push(g.ch);
                        ws.push(Word {
                            x0: x,
                            x1: x + g.adv as f64,
                            text,
                            size: s,
                        });
                    }
                }
            }
            ws.retain(|w| !w.text.trim().is_empty());
            for w in &mut ws {
                let tt = String::from(w.text.trim());
                w.text = tt;
            }
            ws
        })
        .collect();
    let min_count = 2usize.max(n.div_ceil(4));
    let anchor_lines = |xs: Vec<f64>| -> Vec<f64> {
        let mut xs = xs;
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut c: Vec<Vec<f64>> = Vec::new();
        for x in xs {
            match c.last_mut() {
                Some(k) if x - k[k.len() - 1] <= TOL => k.push(x),
                _ => c.push(alloc::vec![x]),
            }
        }
        c.iter()
            .filter(|k| k.len() >= min_count)
            .map(|k| k.iter().sum::<f64>() / k.len() as f64)
            .collect()
    };
    let mut anchors: Vec<(bool, f64)> =
        anchor_lines(words.iter().flatten().map(|w| w.x0).collect())
            .into_iter()
            .map(|x| (false, x))
            .collect();
    anchors.extend(
        anchor_lines(words.iter().flatten().map(|w| w.x1).collect())
            .into_iter()
            .map(|x| (true, x)),
    );
    if anchors.is_empty() {
        return None;
    }
    let matches = |w: &Word| -> Vec<usize> {
        anchors
            .iter()
            .enumerate()
            .filter(|(_, (right, x))| ((if *right { w.x1 } else { w.x0 }) - x).abs() <= TOL)
            .map(|(i, _)| i)
            .collect()
    };
    let mut uf = UF::new(anchors.len());
    for w in words.iter().flatten() {
        let m = matches(w);
        for &i in m.iter().skip(1) {
            uf.union(i, m[0]);
        }
    }
    // column extents
    let mut comps: Vec<(usize, f64, f64)> = Vec::new();
    for w in words.iter().flatten() {
        let m = matches(w);
        if let Some(&first) = m.first() {
            let r = uf.find(first);
            match comps.iter_mut().find(|c| c.0 == r) {
                Some(c) => {
                    c.1 = c.1.min(w.x0);
                    c.2 = c.2.max(w.x1);
                }
                None => comps.push((r, w.x0, w.x1)),
            }
        }
    }
    comps.sort_by(|a, b| a.1.total_cmp(&b.1));
    let nc = comps.len();
    if nc < 2 {
        return None;
    }
    let col_of = |root: usize| comps.iter().position(|c| c.0 == root).unwrap_or(0);
    let mut out_rows = Vec::with_capacity(n);
    let (mut bx0, mut bx1) = (f64::MAX, f64::MIN);
    for ws in &words {
        let mut row: Vec<Cell> = (0..nc)
            .map(|_| Cell {
                text: String::new(),
                row_span: 1,
                col_span: 1,
            })
            .collect();
        let mut cur: Option<usize> = None;
        let mut prev_end = 0.0;
        for w in ws {
            let m = matches(w);
            if let Some(&first) = m.first() {
                cur = Some(col_of(uf.find(first)));
            } else if cur.is_none() || w.x0 - prev_end > w.size {
                let mid = (w.x0 + w.x1) / 2.0;
                let mut best = 0;
                let mut bd = f64::MAX;
                for (j, c) in comps.iter().enumerate() {
                    let d = if c.1 <= mid && mid <= c.2 {
                        0.0
                    } else {
                        (mid - c.1).abs().min((mid - c.2).abs())
                    };
                    if d < bd {
                        bd = d;
                        best = j;
                    }
                }
                cur = Some(best);
            }
            let k = cur.unwrap_or(0);
            if !row[k].text.is_empty() {
                row[k].text.push(' ');
            }
            row[k].text.push_str(&w.text);
            prev_end = w.x1;
            bx0 = bx0.min(w.x0);
            bx1 = bx1.max(w.x1);
        }
        out_rows.push(row);
    }
    let top = kept[0].0 + kept[0].1.iter().map(|g| g.size as f64).fold(0.0, f64::max) * 0.8;
    let bottom = kept[n - 1].0
        - 0.2
            * kept[n - 1]
                .1
                .iter()
                .map(|g| g.size as f64)
                .fold(0.0, f64::max);
    Some(Table {
        rows: out_rows,
        bbox: BBox {
            x0: bx0 as f32,
            y0: bottom as f32,
            x1: bx1 as f32,
            y1: top as f32,
        },
        mode: Mode::Stream,
    })
}
