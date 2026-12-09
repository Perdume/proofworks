//! The two views of a comparison as HTML fragments (the page and the report insert them as
//! they are): side by side, old version left and new version right with matching
//! paragraphs on one row; and inline, the new version with deleted text struck through.
//!
//! Every marked piece carries `data-c="<change number>"`, so the page can jump from change
//! to change. Classes: `d` deleted, `i` inserted, `m` moved, `s` the characters that differ
//! inside a change, `caret` where something was inserted or deleted on the other side.

use std::fmt::Write;
use std::ops::Range;

use crate::lin::{Linear, Loc, note_ko};
use crate::{Comparison, Kind};

pub fn esc(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

pub fn escaped(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    esc(&mut o, s);
    o
}

/// Marked ranges of one side.
struct Marks {
    /// (range, change number, class) sorted by start, disjoint.
    spans: Vec<(Range<usize>, usize, &'static str)>,
    /// Character detail ranges, sorted, merged.
    strong: Vec<Range<usize>>,
    /// (position, change number) where the other side has text this side lacks.
    carets: Vec<(usize, usize)>,
}

fn merge(mut v: Vec<Range<usize>>) -> Vec<Range<usize>> {
    v.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(v.len());
    for r in v {
        if let Some(l) = out.last_mut()
            && r.start <= l.end
        {
            l.end = l.end.max(r.end);
            continue;
        }
        out.push(r);
    }
    out
}

fn marks(c: &Comparison, side_a: bool) -> Marks {
    let mut spans = Vec::new();
    let mut strong = Vec::new();
    let mut carets = Vec::new();
    for (i, h) in c.diff.hunks.iter().enumerate() {
        let n = c.hunk_change[i];
        let (r, cls) = if side_a {
            (h.a_range.clone(), if h.kind == Kind::Move { "d m" } else { "d" })
        } else {
            (h.b_range.clone(), if h.kind == Kind::Move { "i m" } else { "i" })
        };
        if r.is_empty() {
            carets.push((r.start, n));
        } else {
            spans.push((r, n, cls));
        }
        for p in &h.parts {
            let pr = if side_a { p.a_range.clone() } else { p.b_range.clone() };
            if !pr.is_empty() {
                strong.push(pr);
            }
        }
    }
    Marks { spans, strong: merge(strong), carets }
}

/// Renders `text[s..e]` with marks. `done` records carets already drawn.
fn render_range(
    out: &mut String,
    text: &str,
    s: usize,
    e: usize,
    m: &Marks,
    done: &mut [bool],
    anchors: &mut Option<Vec<bool>>,
) {
    let mut cuts = vec![s, e];
    let first_span = m.spans.partition_point(|x| x.0.end <= s);
    for x in &m.spans[first_span..] {
        if x.0.start >= e {
            break;
        }
        cuts.push(x.0.start.clamp(s, e));
        cuts.push(x.0.end.clamp(s, e));
    }
    let first_strong = m.strong.partition_point(|x| x.end <= s);
    for x in &m.strong[first_strong..] {
        if x.start >= e {
            break;
        }
        cuts.push(x.start.clamp(s, e));
        cuts.push(x.end.clamp(s, e));
    }
    let first_caret = m.carets.partition_point(|x| x.0 < s);
    let carets: Vec<(usize, usize)> = m.carets[first_caret..]
        .iter()
        .enumerate()
        .take_while(|(_, x)| x.0 <= e)
        .map(|(k, x)| (first_caret + k, x.0))
        .collect();
    for &(_, p) in &carets {
        cuts.push(p);
    }
    cuts.sort_unstable();
    cuts.dedup();
    for w in 0..cuts.len() {
        let p = cuts[w];
        for &(k, cp) in &carets {
            if cp == p && !done[k] {
                done[k] = true;
                let n = m.carets[k].1;
                let _ = write!(out, "<span class=\"caret\" data-c=\"{n}\"");
                anchor(out, n, anchors);
                out.push_str("></span>");
            }
        }
        let Some(&q) = cuts.get(w + 1) else { break };
        if q <= p {
            continue;
        }
        let piece = &text[p..q];
        let k = m.spans.partition_point(|x| x.0.end <= p);
        let span = m.spans.get(k).filter(|x| x.0.start <= p);
        let k2 = m.strong.partition_point(|x| x.end <= p);
        let strong = m.strong.get(k2).is_some_and(|x| x.start <= p);
        match span {
            Some((_, n, cls)) => {
                let tag = if cls.starts_with('d') { "del" } else { "ins" };
                let _ = write!(out, "<{tag} class=\"{cls}{}\" data-c=\"{n}\"", if strong { " s" } else { "" });
                anchor(out, *n, anchors);
                out.push('>');
                esc(out, piece);
                let _ = write!(out, "</{tag}>");
            }
            None => esc(out, piece),
        }
    }
}

/// Adds `id="c<n>"` to the first element of change `n` (report only).
fn anchor(out: &mut String, n: usize, anchors: &mut Option<Vec<bool>>) {
    if let Some(a) = anchors
        && n < a.len()
        && !a[n]
    {
        a[n] = true;
        let _ = write!(out, " id=\"c{n}\"");
    }
}

fn unit_class(loc: Loc) -> String {
    match loc {
        Loc::Para => String::from("u"),
        Loc::Heading(l) => format!("u h h{}", l.min(3)),
        Loc::Cell { .. } => String::from("u td"),
        Loc::Note(_) => String::from("u note"),
    }
}

fn cell_key(loc: Loc) -> Option<(usize, usize)> {
    match loc {
        Loc::Cell { table, row, .. } => Some((table, row)),
        _ => None,
    }
}

/// Units `r` of one side, table cells of one row grouped.
fn render_units(out: &mut String, lin: &Linear, r: Range<usize>, m: &Marks, done: &mut [bool]) {
    let mut i = r.start;
    let mut none = None;
    while i < r.end {
        let u = &lin.units[i];
        if let Some(key) = cell_key(u.loc) {
            let mut j = i;
            while j < r.end && cell_key(lin.units[j].loc) == Some(key) {
                j += 1;
            }
            let _ = write!(out, "<div class=\"tr\"><span class=\"tl\">표 {} · {}행</span>", key.0 + 1, key.1 + 1);
            for k in i..j {
                let u = &lin.units[k];
                out.push_str("<div class=\"td\">");
                render_range(out, &lin.text, u.start, u.end, m, done, &mut none);
                out.push_str("</div>");
            }
            out.push_str("</div>");
            i = j;
            continue;
        }
        let _ = write!(out, "<p class=\"{}\">", unit_class(u.loc));
        if let Loc::Note(k) = u.loc {
            let _ = write!(out, "<span class=\"tag\">{}</span>", note_ko(k));
        }
        render_range(out, &lin.text, u.start, u.end, m, done, &mut none);
        out.push_str("</p>");
        i += 1;
    }
}

/// Non-white-space characters before each position, for lining up unit starts in text that
/// differs only in spacing.
fn unit_starts_in(lin: &Linear, g: &Range<usize>) -> Vec<(usize, usize)> {
    // (non-white-space count from g.start, position) of unit starts in (g.start, g.end]
    let mut out = Vec::new();
    let first = lin.units.partition_point(|u| u.start <= g.start);
    let mut count = 0usize;
    let mut pos = g.start;
    for u in &lin.units[first..] {
        if u.start > g.end {
            break;
        }
        count += lin.text[pos..u.start].chars().filter(|c| !c.is_whitespace()).count();
        pos = u.start;
        out.push((count, u.start));
    }
    out
}

/// Rows of the side-by-side view: unit ranges of the old and the new version.
pub fn rows(c: &Comparison) -> Vec<(Range<usize>, Range<usize>)> {
    let (la, lb) = (&c.a.lin, &c.b.lin);
    let mut sync: Vec<(usize, usize)> = vec![(0, 0)];
    let gap = |sync: &mut Vec<(usize, usize)>, ga: Range<usize>, gb: Range<usize>| {
        let sa = unit_starts_in(la, &ga);
        let sb = unit_starts_in(lb, &gb);
        let mut j = 0;
        for (k, pa) in sa {
            while j < sb.len() && sb[j].0 < k {
                j += 1;
            }
            if j < sb.len() && sb[j].0 == k {
                sync.push((pa, sb[j].1));
                j += 1;
            }
        }
    };
    let (mut pa, mut pb) = (0, 0);
    for h in &c.diff.hunks {
        gap(&mut sync, pa..h.a_range.start, pb..h.b_range.start);
        sync.push((h.a_range.start, h.b_range.start));
        sync.push((h.a_range.end, h.b_range.end));
        pa = h.a_range.end;
        pb = h.b_range.end;
    }
    gap(&mut sync, pa..la.text.len(), pb..lb.text.len());
    sync.push((la.text.len(), lb.text.len()));
    let mut cuts: Vec<(usize, usize)> = vec![(0, 0)];
    for (x, y) in sync {
        if let (Some(i), Some(j)) = (la.cut_at(x), lb.cut_at(y)) {
            let last = *cuts.last().unwrap();
            if i >= last.0 && j >= last.1 && (i, j) != last {
                cuts.push((i, j));
            }
        }
    }
    let end = (la.units.len(), lb.units.len());
    if *cuts.last().unwrap() != end {
        cuts.push(end);
    }
    cuts.windows(2).map(|w| (w[0].0..w[1].0, w[0].1..w[1].1)).collect()
}

/// Change numbers touching each unit of a side.
fn unit_changes(c: &Comparison, side_a: bool) -> Vec<Vec<usize>> {
    let lin = if side_a { &c.a.lin } else { &c.b.lin };
    let mut v = vec![Vec::new(); lin.units.len()];
    for (i, h) in c.diff.hunks.iter().enumerate() {
        let r = if side_a { h.a_range.clone() } else { h.b_range.clone() };
        let n = c.hunk_change[i];
        let first = lin.units.partition_point(|u| u.end < r.start);
        for (k, u) in lin.units.iter().enumerate().skip(first) {
            let touches =
                if r.is_empty() { u.start <= r.start && r.start <= u.end } else { u.start < r.end && u.end > r.start };
            if touches {
                if !v[k].contains(&n) {
                    v[k].push(n);
                }
            } else if u.start > r.end {
                break;
            }
        }
    }
    v
}

/// Side-by-side view.
pub fn side(c: &Comparison) -> String {
    let rows = rows(c);
    let ma = marks(c, true);
    let mb = marks(c, false);
    let ua = unit_changes(c, true);
    let ub = unit_changes(c, false);
    let mut done_a = vec![false; ma.carets.len()];
    let mut done_b = vec![false; mb.carets.len()];
    // merge rows that are cells of one table row on both sides
    let key = |lin: &Linear, r: &Range<usize>| -> Result<Option<(usize, usize)>, ()> {
        let mut k = None;
        for u in &lin.units[r.clone()] {
            match (cell_key(u.loc), k) {
                (None, _) => return Err(()),
                (Some(x), None) => k = Some(x),
                (Some(x), Some(y)) if x != y => return Err(()),
                _ => {}
            }
        }
        Ok(k)
    };
    let mut groups: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    // the (table, row) each side of a row belongs to, when the row is one table row
    type RowKey = Option<(Option<(usize, usize)>, Option<(usize, usize)>)>;
    let mut gkeys: Vec<RowKey> = Vec::new();
    for (ra, rb) in rows {
        let k = match (key(&c.a.lin, &ra), key(&c.b.lin, &rb)) {
            (Ok(ka), Ok(kb)) if ka.is_some() || kb.is_some() => Some((ka, kb)),
            _ => None,
        };
        if let (Some((ka, kb)), Some(Some((ga, gb)))) = (k, gkeys.last().copied()) {
            let ok = |x: Option<(usize, usize)>, y: Option<(usize, usize)>| x.is_none() || y.is_none() || x == y;
            if ok(ka, ga) && ok(kb, gb) {
                let g = groups.last_mut().unwrap();
                g.0.end = ra.end;
                g.1.end = rb.end;
                *gkeys.last_mut().unwrap() = Some((ga.or(ka), gb.or(kb)));
                continue;
            }
        }
        groups.push((ra, rb));
        gkeys.push(k);
    }
    let changed: Vec<Vec<usize>> = groups
        .iter()
        .map(|(ra, rb)| {
            let mut v: Vec<usize> = ra
                .clone()
                .flat_map(|k| ua[k].iter().copied())
                .chain(rb.clone().flat_map(|k| ub[k].iter().copied()))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    let n = groups.len();
    let shown: Vec<bool> = (0..n)
        .map(|i| {
            !changed[i].is_empty() || (i > 0 && !changed[i - 1].is_empty()) || (i + 1 < n && !changed[i + 1].is_empty())
        })
        .collect();
    let mut out = String::with_capacity(c.a.lin.text.len() + c.b.lin.text.len() + 4096);
    out.push_str("<div class=\"sv\">");
    let mut i = 0;
    while i < n {
        if !shown[i] {
            let mut j = i;
            while j < n && !shown[j] {
                j += 1;
            }
            let paras: usize = groups[i..j].iter().map(|(_, rb)| rb.len()).sum();
            let _ = write!(out, "<div class=\"skip\">같은 문단 {paras}개</div><div class=\"same\">");
            for g in &groups[i..j] {
                row_html(&mut out, c, g, &[], &ma, &mb, &mut done_a, &mut done_b);
            }
            out.push_str("</div>");
            i = j;
            continue;
        }
        row_html(&mut out, c, &groups[i], &changed[i], &ma, &mb, &mut done_a, &mut done_b);
        i += 1;
    }
    out.push_str("</div>");
    out
}

#[allow(clippy::too_many_arguments)]
fn row_html(
    out: &mut String,
    c: &Comparison,
    g: &(Range<usize>, Range<usize>),
    changed: &[usize],
    ma: &Marks,
    mb: &Marks,
    done_a: &mut [bool],
    done_b: &mut [bool],
) {
    let (ra, rb) = g;
    if changed.is_empty() {
        out.push_str("<div class=\"row\">");
    } else {
        let _ = write!(
            out,
            "<div class=\"row chg\" data-cs=\"{}\">",
            changed.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" ")
        );
    }
    for (lin, r, m, done, cls) in [(&c.a.lin, ra, ma, &mut *done_a, "a"), (&c.b.lin, rb, mb, &mut *done_b, "b")] {
        let _ = write!(out, "<div class=\"col {cls}\">");
        if r.is_empty() {
            // the other side has text here: draw the carets of this row's changes
            out.push_str("<p class=\"u gap\">");
            for (k, (_, n)) in m.carets.iter().enumerate() {
                if changed.contains(n) && !done[k] {
                    done[k] = true;
                    let _ = write!(out, "<span class=\"caret\" data-c=\"{n}\"></span>");
                }
            }
            out.push_str("</p>");
        } else {
            render_units(out, lin, r.clone(), m, done);
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");
}

/// One piece of the inline stream.
enum Piece {
    Text { side_a: bool, range: Range<usize> },
    Break,
}

/// Splits `range` of one side at unit boundaries into text pieces and breaks.
fn pieces(out: &mut Vec<Piece>, lin: &Linear, range: Range<usize>, side_a: bool) {
    let mut p = range.start;
    let mut k = lin.units.partition_point(|u| u.end <= p && u.end < range.end);
    while p < range.end {
        let Some(u) = lin.units.get(k) else { break };
        if p < u.start {
            // a separator
            out.push(Piece::Break);
            p = u.start.min(range.end);
            continue;
        }
        let e = u.end.min(range.end);
        if e > p {
            out.push(Piece::Text { side_a, range: p..e });
        }
        p = e;
        if p >= u.end {
            k += 1;
            if p < range.end {
                out.push(Piece::Break);
                p = lin.units.get(k).map_or(range.end, |n| n.start.min(range.end));
            }
        }
    }
}

/// Inline view: the new version, deletions struck through where they were. With
/// `anchors`, the first piece of each change gets `id="c<n>"` (for the report's links).
pub fn inline(c: &Comparison, anchors: bool) -> String {
    let (la, lb) = (&c.a.lin, &c.b.lin);
    let ma = marks(c, true);
    let mb = marks(c, false);
    let mut stream = Vec::new();
    let mut pb = 0;
    for h in &c.diff.hunks {
        pieces(&mut stream, lb, pb..h.b_range.start, false);
        if !h.a_range.is_empty() {
            pieces(&mut stream, la, h.a_range.clone(), true);
        }
        pieces(&mut stream, lb, h.b_range.clone(), false);
        pb = h.b_range.end;
    }
    pieces(&mut stream, lb, pb..lb.text.len(), false);
    let mut anchors = if anchors { Some(vec![false; c.changes.len() + 1]) } else { None };
    let mut no_carets_a = vec![true; ma.carets.len()];
    let mut no_carets_b = vec![true; mb.carets.len()];
    let mut out = String::with_capacity(lb.text.len() * 2 + 4096);
    out.push_str("<div class=\"iv\">");
    // open: the element a text piece goes into (`p` or a table cell `div`); row: the table
    // row whose cells are being laid out side by side
    let mut open: Option<&'static str> = None;
    let mut row: Option<(usize, usize)> = None;
    for p in stream {
        match p {
            Piece::Break => {
                if let Some(tag) = open.take() {
                    let _ = write!(out, "</{tag}>");
                }
            }
            Piece::Text { side_a, range } => {
                let lin = if side_a { la } else { lb };
                if open.is_none() {
                    let u = lin.unit_at(range.start).map(|k| &lin.units[k]);
                    let loc = u.map_or(Loc::Para, |u| u.loc);
                    let key = cell_key(loc);
                    if row.is_some() && row != key {
                        out.push_str("</div>");
                        row = None;
                    }
                    match loc {
                        Loc::Cell { table, row: r, .. } => {
                            if row.is_none() {
                                let _ = write!(
                                    out,
                                    "<div class=\"tr\"><span class=\"tl\">표 {} · {}행</span>",
                                    table + 1,
                                    r + 1
                                );
                                row = key;
                            }
                            out.push_str("<div class=\"td\">");
                            open = Some("div");
                        }
                        Loc::Note(k) => {
                            let _ = write!(
                                out,
                                "<p class=\"{}\"><span class=\"tag\">{}</span>",
                                unit_class(loc),
                                note_ko(k)
                            );
                            open = Some("p");
                        }
                        _ => {
                            let _ = write!(out, "<p class=\"{}\">", unit_class(loc));
                            open = Some("p");
                        }
                    }
                }
                if side_a {
                    render_range(&mut out, &la.text, range.start, range.end, &ma, &mut no_carets_a, &mut anchors);
                } else {
                    render_range(&mut out, &lb.text, range.start, range.end, &mb, &mut no_carets_b, &mut anchors);
                }
            }
        }
    }
    if let Some(tag) = open {
        let _ = write!(out, "</{tag}>");
    }
    if row.is_some() {
        out.push_str("</div>");
    }
    out.push_str("</div>");
    out
}
