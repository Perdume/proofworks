//! Text set in columns: which lines stand side by side, and which are read
//! first.
//!
//! A row of glyphs runs across the whole page ([`crate::lines`]), so two
//! columns come out as lines of two half sentences. A table without rulings
//! looks the same and has to stay in rows. What tells them apart is the order
//! the page was painted in: word processors, TeX and browsers paint a column
//! to its end before the next one, and a table row by row.
//!
//! So: find a gutter, an upright strip that many rows keep free of ink; take
//! the rows between two that run across it (a title, a wide figure's caption);
//! cut them wherever everything above was painted before everything below.
//! That takes a table to single rows and leaves columns whole. Each side is
//! then looked through again, for a third column or a heading over two.

use crate::layout::{Row, display, line, place, rows};
use crate::{BBox, Line, PageText, Part, Table};
use alloc::vec::Vec;
use core::ops::Range;

/// The narrowest gutter, in font sizes; as wide a gap ends a stretch of ink in
/// a row. (TeX sets columns 10 pt apart, Hangul 8 mm, Word 12.5 mm.)
const GUTTER: f64 = 0.8;
/// The shortest line of text, in font sizes, and how many of them make a
/// column: list and line numbers are none, nor are the parts of a formula.
const SHORT: f64 = 4.0;
const LINES: usize = 4;
/// Gutters tried in a part of a page.
const TRIES: usize = 16;
/// How often a part is divided again.
const DEPTH: u32 = 8;

/// The lines of a page in the parts they are read in: what is above the
/// columns, each column to its end, what is below. A page without columns is
/// one part with the lines as given.
///
/// `lines` are the page's [`lines`](crate::lines), or those of them that count
/// (without a running header, say). `tables` are the tables drawn with
/// rulings ([`Mode::Lattice`](crate::Mode::Lattice)): their cells are known, so
/// no gutter runs through them.
pub fn columns(t: &PageText, lines: Vec<Line>, tables: &[Table]) -> Vec<Part> {
    let level: Vec<Row> = lines.iter().filter_map(|l| level_row(t, l)).collect();
    let page = Page {
        t,
        tables: tables.iter().map(|b| shown(&b.bbox, t.rotate)).collect(),
    };
    let mut out = Vec::new();
    page.split(level, false, DEPTH, &mut out);
    if out.len() < 2 {
        let column = false;
        return alloc::vec![Part { lines, column }];
    }
    let mut lines = lines;
    lines.retain(|l| level_row(t, l).is_none());
    if !lines.is_empty() {
        let column = false;
        out.push(Part { lines, column });
    }
    out
}

/// The glyphs of a line, if it is level as the page is shown.
fn level_row(t: &PageText, l: &Line) -> Option<Row> {
    let mut row: Option<Row> = None;
    for &i in l.chars.iter().filter(|&&i| i != u32::MAX) {
        let (dir, u, v) = place(t, i, t.rotate);
        if dir != 0 {
            return None;
        }
        let r = row.get_or_insert(Row {
            dir,
            v,
            g: Vec::with_capacity(l.chars.len()),
        });
        r.g.push((u, v, i));
    }
    row
}

/// A box on the page as it is shown.
fn shown(b: &BBox, rot: i32) -> BBox {
    let at = |x: f32, y: f32| display(x.into(), y.into(), 0, rot);
    let (p, q) = (at(b.x0, b.y0), at(b.x1, b.y1));
    BBox {
        x0: p.0.min(q.0) as f32,
        y0: p.1.min(q.1) as f32,
        x1: p.0.max(q.0) as f32,
        y1: p.1.max(q.1) as f32,
    }
}

struct Page<'a> {
    t: &'a PageText,
    /// Boxes of the ruled tables, as shown.
    tables: Vec<BBox>,
}

impl Page<'_> {
    /// Adds the parts of some rows to `out` in reading order.
    fn split(&self, rs: Vec<Row>, column: bool, depth: u32, out: &mut Vec<Part>) {
        let t = self.t;
        let found = if depth > 0 {
            self.side_by_side(&rs)
        } else {
            Vec::new()
        };
        if found.is_empty() {
            if !rs.is_empty() {
                let lines = rs.iter().map(|r| line(t, r)).collect();
                out.push(Part { lines, column });
            }
            return;
        }
        let mut rs = rs.into_iter();
        let mut done = 0;
        for Pair { range, at } in found {
            let above = rs.by_ref().take(range.start - done).collect();
            self.split(above, column, depth - 1, out);
            done = range.end;
            let (mut left, mut right) = (Vec::new(), Vec::new());
            for (r, k) in rs.by_ref().take(range.len()).zip(at) {
                left.extend(r.g[..k].iter().map(|g| g.2));
                right.extend(r.g[k..].iter().map(|g| g.2));
            }
            // the baselines of two columns need not agree: each side has rows
            // of its own
            for side in [left, right] {
                let rs = rows(t, side.into_iter(), t.rotate);
                self.split(rs, true, depth - 1, out);
            }
        }
        self.split(rs.collect(), column, depth - 1, out);
    }

    /// The rows among `rs` that are set in two columns (or more: each side is
    /// looked through again).
    fn side_by_side(&self, rs: &[Row]) -> Vec<Pair> {
        let size = |g: &(f64, f64, u32)| self.t.glyphs[g.2 as usize].size;
        let mut sizes: Vec<f32> = rs.iter().flat_map(|r| r.g.iter().map(size)).collect();
        if sizes.is_empty() {
            return Vec::new();
        }
        let middle = sizes.len() / 2;
        let em = *sizes.select_nth_unstable_by(middle, f32::total_cmp).1;
        let em = f64::from(em).max(1.0);
        let ink: Vec<Ink> = rs.iter().map(|r| self.ink(r)).collect();
        for x in gutters(&ink, GUTTER * em) {
            let mut found: Vec<Pair> = Vec::new();
            let mut from = 0;
            while from < rs.len() {
                let free = |r: &&Ink| r.left_of(x).is_some();
                let to = from + ink[from..].iter().take_while(free).count();
                for b in painted_apart(&ink, from..to) {
                    if !are_columns(&ink[b.clone()], x, em) {
                        continue;
                    }
                    // the lines a column starts with above the other one, or
                    // goes on with below it
                    let (mut a, mut z) = (b.start, b.end);
                    let lo = found.last().map_or(from, |p| p.range.end.max(from));
                    while a > lo && !ink[a - 1].on_right(x) {
                        a -= 1;
                    }
                    while z < to && !ink[z].on_left(x) {
                        z += 1;
                    }
                    let at = ink[a..z].iter().filter_map(|r| r.left_of(x)).collect();
                    found.push(Pair { range: a..z, at });
                }
                from = to + 1;
            }
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }

    /// The ink of a row.
    fn ink(&self, r: &Row) -> Ink {
        let mut ink = Ink {
            v: r.v,
            runs: Vec::new(),
            painted: Vec::new(),
            len: r.g.len(),
        };
        let level = |b: &&BBox| f64::from(b.y0) < r.v && r.v < f64::from(b.y1);
        let tables: Vec<&BBox> = self.tables.iter().filter(level).collect();
        let mut before = 0;
        for (k, &(u, _, i)) in r.g.iter().enumerate() {
            let g = &self.t.glyphs[i as usize];
            if g.ch.is_whitespace() {
                continue;
            }
            let (mut a, mut z) = (u, u + f64::from(g.adv).max(0.0));
            let middle = ((a + z) / 2.0) as f32;
            if let Some(b) = tables.iter().find(|b| b.x0 <= middle && middle <= b.x1) {
                (a, z) = (a.min(b.x0.into()), z.max(b.x1.into()));
            }
            // what was painted at another time is another stretch, however
            // far a line sticks out into the gutter
            let on = i > before && (i - before) as usize <= r.g.len();
            let gap = if on { GUTTER } else { 0.25 };
            match ink.runs.last_mut() {
                Some(p) if a - p.1 < gap * f64::from(g.size).max(1.0) => p.1 = p.1.max(z),
                _ => ink.runs.push((a, z, k)),
            }
            before = i;
            ink.painted.push((i, k));
        }
        ink
    }
}

/// Rows with two columns side by side.
struct Pair {
    range: Range<usize>,
    /// How many glyphs of each row are the left column's.
    at: Vec<usize>,
}

/// Where the ink of a row is, and when it was painted.
struct Ink {
    v: f64,
    /// Stretches without a wide gap, left to right: start, end, and the first
    /// glyph's place in the row.
    runs: Vec<(f64, f64, usize)>,
    /// Its glyphs' numbers in paint order, each with its place in the row.
    painted: Vec<(u32, usize)>,
    /// Glyphs in the row, white space too.
    len: usize,
}

impl Ink {
    /// How many glyphs of the row are left of `x`; `None` with ink across it.
    fn left_of(&self, x: f64) -> Option<usize> {
        match self.runs.iter().find(|r| r.1 > x) {
            None => Some(self.len),
            Some(r) => (r.0 >= x).then_some(r.2),
        }
    }

    fn on_left(&self, x: f64) -> bool {
        self.runs.first().is_some_and(|r| r.1 <= x)
    }

    fn on_right(&self, x: f64) -> bool {
        self.runs.last().is_some_and(|r| r.0 >= x)
    }
}

/// Whether the ink left of `x` is a column and what is right of it another:
/// the one was painted before the other (a line in eight may be out of order;
/// a side heading is painted before its text or after it). The right one can
/// be a word long.
fn are_columns(ink: &[Ink], x: f64, em: f64) -> bool {
    let left = text_lines(ink, em, |r| r.1 <= x);
    let right = text_lines(ink, em, |r| r.0 >= x);
    if left < 1 || left + right.max(1) < LINES || !ink.iter().any(|r| r.on_right(x)) {
        return false;
    }
    let mut painted: Vec<(u32, bool)> = Vec::new();
    for r in ink {
        let k = r.left_of(x).unwrap_or(r.len);
        painted.extend(r.painted.iter().map(|&(i, j)| (i, j >= k)));
    }
    painted.sort_unstable();
    let turns = painted.windows(2).filter(|w| w[0].1 != w[1].1).count();
    turns == 1 || turns * 4 <= left.min(right)
}

/// Lines of text among the ink that is on a `side`: long enough, each a line's
/// height below the one before (an index is not), and beginning where others
/// do (the terms of a formula do not).
fn text_lines(ink: &[Ink], em: f64, side: impl Fn(&&(f64, f64, usize)) -> bool) -> usize {
    let mut starts = Vec::new();
    let mut at = f64::INFINITY;
    for r in ink {
        let mut runs = r.runs.iter().filter(&side);
        let Some(a) = runs.next() else { continue };
        let z = runs.last().unwrap_or(a);
        if z.1 - a.0 >= SHORT * em && r.v < at - GUTTER * em {
            starts.push(a.0);
            at = r.v;
        }
    }
    starts.sort_unstable_by(f64::total_cmp);
    let (mut from, mut most) = (0, 0);
    for (i, x) in starts.iter().enumerate() {
        while x - starts[from] > em {
            from += 1;
        }
        most = most.max(i + 1 - from);
    }
    most
}

/// Cuts rows wherever everything above was painted before everything below.
fn painted_apart(ink: &[Ink], rows: Range<usize>) -> Vec<Range<usize>> {
    let ink = &ink[rows.clone()];
    let mut below = alloc::vec![u32::MAX; ink.len() + 1];
    for (i, r) in ink.iter().enumerate().rev() {
        let first = r.painted.iter().map(|p| p.0).min();
        below[i] = below[i + 1].min(first.unwrap_or(u32::MAX));
    }
    let mut out = Vec::new();
    let (mut from, mut above) = (0, 0);
    for (i, r) in ink.iter().enumerate() {
        above = above.max(r.painted.iter().map(|p| p.0).max().unwrap_or(0));
        if above < below[i + 1] {
            out.push(rows.start + from..rows.start + i + 1);
            from = i + 1;
        }
    }
    out
}

/// The middles of the strips at least `w` wide that rows keep free with ink on
/// both sides of it: first those with the most rows on each side.
fn gutters(ink: &[Ink], w: f64) -> Vec<f64> {
    // for a strip from x to x + w: at which x a row starts (or stops) keeping
    // it free, with ink on its left and on its right
    let mut marks: Vec<(f64, bool, i32, i32)> = Vec::new();
    let (mut left, mut right) = (0, 0);
    for r in ink {
        let (Some(a), Some(z)) = (r.runs.first(), r.runs.last()) else {
            continue;
        };
        right += 1;
        marks.push((a.0 - w, true, 0, -1));
        marks.push((z.1, false, 1, 0));
        for p in r.runs.windows(2).filter(|p| p[1].0 - p[0].1 >= w) {
            marks.push((p[0].1, false, 1, 1));
            marks.push((p[1].0 - w, true, -1, -1));
        }
    }
    marks.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut strips: Vec<(i32, i32, f64, f64)> = Vec::new();
    let mut from = None;
    for (x, stops, l, r) in marks {
        if !stops {
            from = Some(x);
        } else if let Some(a) = from.take() {
            if left.min(right) > 0 {
                strips.push((left.min(right), left + right, a, x + w));
            }
        }
        left += l;
        right += r;
    }
    strips.sort_by_key(|s| core::cmp::Reverse((s.0, s.1)));
    let mut tried: Vec<(f64, f64)> = Vec::new();
    for (_, _, a, z) in strips {
        let x = (a + z) / 2.0;
        if tried.iter().all(|t| x <= t.0 - w || x >= t.1 + w) {
            tried.push((a, z));
            if tried.len() == TRIES {
                break;
            }
        }
    }
    tried.iter().map(|t| (t.0 + t.1) / 2.0).collect()
}
