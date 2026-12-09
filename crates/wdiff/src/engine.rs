//! The comparison: paragraphs aligned, moves found, regions between aligned paragraphs
//! compared token by token, the edit turned into hunks over byte ranges, hunks tidied
//! (white space trimmed, numbers kept with their units), classified and refined to characters.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use crate::align::{Aligner, cleanup};
use crate::classify;
use crate::token::{Interner, PARA_KEY, Token, TokenKind, is_space, tokenize, visible_chars};
use crate::{Class, Diff, Hunk, Kind, Options, Part};

pub(crate) struct Para {
    /// Tokens `t0..t1`, no paragraph break among them.
    pub t0: u32,
    pub t1: u32,
    pub id: u32,
}

pub(crate) struct Side<'a> {
    pub text: &'a str,
    pub toks: Vec<Token>,
    pub paras: Vec<Para>,
}

impl<'a> Side<'a> {
    fn new(text: &'a str, toks: Vec<Token>, pit: &mut Interner) -> Side<'a> {
        let mut paras = Vec::new();
        let mut buf: Vec<u8> = Vec::new();
        let mut t0 = 0usize;
        for k in 0..=toks.len() {
            if k == toks.len() || toks[k].kind == TokenKind::Para {
                if k > t0 {
                    buf.clear();
                    for t in &toks[t0..k] {
                        buf.extend_from_slice(&t.key.to_le_bytes());
                    }
                    let id = pit.intern(&buf);
                    paras.push(Para { t0: t0 as u32, t1: k as u32, id });
                }
                t0 = k + 1;
            }
        }
        Side { text, toks, paras }
    }

    pub fn tok_text(&self, k: usize) -> &'a str {
        let t = &self.toks[k];
        &self.text[t.start as usize..t.end as usize]
    }

    /// The token that starts exactly at byte `pos`.
    pub fn tok_starting_at(&self, pos: usize) -> Option<usize> {
        let k = self.toks.partition_point(|t| (t.start as usize) < pos);
        (k < self.toks.len() && self.toks[k].start as usize == pos).then_some(k)
    }

    /// The token that ends exactly at byte `pos`.
    pub fn tok_ending_at(&self, pos: usize) -> Option<usize> {
        let k = self.toks.partition_point(|t| (t.end as usize) < pos);
        (k < self.toks.len() && self.toks[k].end as usize == pos).then_some(k)
    }

    /// Tokens that overlap the byte range `r` (for an empty range: none).
    pub fn toks_in(&self, r: &Range<usize>) -> Range<usize> {
        let lo = self.toks.partition_point(|t| (t.end as usize) <= r.start);
        let hi = self.toks.partition_point(|t| (t.start as usize) < r.end);
        lo..hi.max(lo)
    }

    fn para_range(&self, p: usize) -> Range<usize> {
        let p = &self.paras[p];
        self.toks[p.t0 as usize].start as usize..self.toks[p.t1 as usize - 1].end as usize
    }
}

/// A token that reads together with its neighbour when there is no space between them: words,
/// numbers and unit signs (`30일`, `10%`, `₩1,000`, `㎡`).
pub(crate) fn word_like(s: &Side, k: usize) -> bool {
    match s.toks[k].kind {
        TokenKind::Word | TokenKind::Number => true,
        TokenKind::Symbol => s.tok_text(k).chars().next().is_some_and(is_unit_sign),
        _ => false,
    }
}

pub(crate) fn is_unit_sign(c: char) -> bool {
    matches!(c, '%' | '％' | '‰' | '℃' | '°' | '₩' | '￦' | '$' | '＄' | '€' | '£' | '¥' | '￥' | '′' | '″')
        || ('\u{3380}'..='\u{33DF}').contains(&c)
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Eq(u32, u32),
    Del(u32),
    Ins(u32),
    MoveOut(u32),
    MoveIn(u32),
}

struct Move {
    pa: usize,
    pb: usize,
    /// Token ranges, the paragraph with the break it takes along.
    ua: Range<usize>,
    ub: Range<usize>,
    edited: bool,
}

#[derive(Clone, Debug)]
struct Raw {
    a: Range<usize>,
    b: Range<usize>,
    /// Move index and whether this is the leaving half.
    mv: Option<(usize, bool)>,
}

pub(crate) fn diff(a: &str, b: &str, opts: &Options) -> Diff {
    let mut it = Interner::new();
    let ta = tokenize(a, opts.ignore_line_breaks, &mut it);
    let tb = tokenize(b, opts.ignore_line_breaks, &mut it);
    let n_ids = it.len();
    let mut pit = Interner::new();
    let sa = Side::new(a, ta, &mut pit);
    let sb = Side::new(b, tb, &mut pit);

    // 1. Paragraphs.
    let ia: Vec<u32> = sa.paras.iter().map(|p| p.id).collect();
    let ib: Vec<u32> = sb.paras.iter().map(|p| p.id).collect();
    let ppairs = Aligner::new(pit.len()).align(&ia, &ib);

    // 2. Moves among the paragraphs left over.
    let moves = if opts.moves { find_moves(&sa, &sb, &ppairs) } else { Vec::new() };
    let mut move_at_a = vec![u32::MAX; sa.toks.len()];
    let mut move_at_b = vec![u32::MAX; sb.toks.len()];
    for (m, mv) in moves.iter().enumerate() {
        move_at_a[mv.ua.start] = m as u32;
        move_at_b[mv.ub.start] = m as u32;
    }

    // 3. Token edit: aligned paragraphs token by token, the regions between them aligned.
    let mut ops: Vec<Op> = Vec::with_capacity(sa.toks.len().max(sb.toks.len()) + 16);
    let mut tal = Aligner::new(n_ids);
    let (mut a0, mut b0) = (0usize, 0usize);
    for k in 0..=ppairs.len() {
        let (a1, b1) = match ppairs.get(k) {
            Some(&(pa, pb)) => (sa.paras[pa as usize].t0 as usize, sb.paras[pb as usize].t0 as usize),
            None => (sa.toks.len(), sb.toks.len()),
        };
        region(&sa, &sb, a0..a1, b0..b1, &moves, &move_at_a, &move_at_b, &mut tal, &mut ops);
        if let Some(&(pa, pb)) = ppairs.get(k) {
            let (p, q) = (&sa.paras[pa as usize], &sb.paras[pb as usize]);
            for d in 0..(p.t1 - p.t0) {
                ops.push(Op::Eq(p.t0 + d, q.t0 + d));
            }
            a0 = p.t1 as usize;
            b0 = q.t1 as usize;
        }
    }

    // 4. Hunks over bytes.
    let raw = build(&sa, &sb, &ops, &moves);
    let raw = tidy(&sa, &sb, raw);

    // 5. Classes, kinds, character detail.
    let mut hunks: Vec<Hunk> = Vec::with_capacity(raw.len());
    let mut move_hunk = vec![(usize::MAX, usize::MAX); moves.len()];
    let mut ignored_space = 0;
    let mut ignored_format = 0;
    for r in raw {
        let (kind, class, parts) = match r.mv {
            Some((m, leaving)) => {
                let mv = &moves[m];
                let (class, parts) = if mv.edited { moved_edit(&sa, &sb, mv, opts) } else { (Class::Text, Vec::new()) };
                if leaving {
                    move_hunk[m].0 = hunks.len();
                } else {
                    move_hunk[m].1 = hunks.len();
                }
                (Kind::Move, class, parts)
            }
            None => {
                let class = classify::classify(&sa, &sb, &r.a, &r.b);
                if class == Class::Space && opts.ignore_space {
                    ignored_space += 1;
                    continue;
                }
                if class == Class::Format && opts.ignore_number_format {
                    ignored_format += 1;
                    continue;
                }
                let kind = if r.a.is_empty() {
                    Kind::Insert
                } else if r.b.is_empty() {
                    Kind::Delete
                } else {
                    Kind::Replace
                };
                let parts =
                    if kind == Kind::Replace && opts.chars { char_parts(a, b, &r.a, &r.b) } else { Vec::new() };
                (kind, class, parts)
            }
        };
        hunks.push(Hunk { new: b[r.b.clone()].into(), a_range: r.a, b_range: r.b, kind, class, parts, pair: None });
    }
    for &(x, y) in &move_hunk {
        if x != usize::MAX && y != usize::MAX {
            hunks[x].pair = Some(y);
            hunks[y].pair = Some(x);
        }
    }
    let a_changed_chars = hunks.iter().map(|h| visible_chars(&a[h.a_range.clone()])).sum();
    let b_changed_chars = hunks.iter().map(|h| visible_chars(&b[h.b_range.clone()])).sum();
    Diff {
        hunks,
        a_paragraphs: sa.paras.len(),
        b_paragraphs: sb.paras.len(),
        a_chars: visible_chars(a),
        b_chars: visible_chars(b),
        ignored_space,
        ignored_format,
        a_changed_chars,
        b_changed_chars,
    }
}

/// Exact moves (an unaligned paragraph of the old text equal to one of the new text) and
/// edited moves (similar enough, in another part of the document).
fn find_moves(sa: &Side, sb: &Side, ppairs: &[(u32, u32)]) -> Vec<Move> {
    let mut ma = vec![false; sa.paras.len()];
    let mut mb = vec![false; sb.paras.len()];
    for &(i, j) in ppairs {
        ma[i as usize] = true;
        mb[j as usize] = true;
    }
    let ua: Vec<usize> = (0..sa.paras.len()).filter(|&p| !ma[p]).collect();
    let ub: Vec<usize> = (0..sb.paras.len()).filter(|&p| !mb[p]).collect();
    let mut found: Vec<(usize, usize, bool)> = Vec::new();
    if ua.is_empty() || ub.is_empty() {
        return Vec::new();
    }
    let long_enough = |s: &Side, p: usize| visible_chars(&s.text[s.para_range(p)]) >= 6;
    // Exact: equal paragraph ids, paired in order.
    let mut by_id: Vec<(u32, usize)> = ua.iter().map(|&p| (sa.paras[p].id, p)).collect();
    by_id.sort_unstable();
    let mut used_a = vec![false; sa.paras.len()];
    let mut used_b = vec![false; sb.paras.len()];
    for &q in &ub {
        let id = sb.paras[q].id;
        let lo = by_id.partition_point(|e| e.0 < id);
        let mut k = lo;
        while k < by_id.len() && by_id[k].0 == id && used_a[by_id[k].1] {
            k += 1;
        }
        if k < by_id.len() && by_id[k].0 == id && long_enough(sb, q) {
            used_a[by_id[k].1] = true;
            used_b[q] = true;
            found.push((by_id[k].1, q, false));
        }
    }
    // Edited: token multisets with a Dice coefficient of at least 0.8, in different regions
    // (between different aligned paragraphs: within one region the token diff shows the edit
    // in place).
    let ra: Vec<usize> = ua.iter().filter(|&&p| !used_a[p]).copied().collect();
    let rb: Vec<usize> = ub.iter().filter(|&&p| !used_b[p]).copied().collect();
    if !ra.is_empty() && !rb.is_empty() && ra.len() * rb.len() <= 40_000 {
        let region_a = |p: usize| ppairs.partition_point(|e| (e.0 as usize) < p);
        let region_b = |p: usize| ppairs.partition_point(|e| (e.1 as usize) < p);
        let bag = |s: &Side, p: usize| -> Vec<u32> {
            let pr = &s.paras[p];
            let mut v: Vec<u32> = s.toks[pr.t0 as usize..pr.t1 as usize].iter().map(|t| t.key).collect();
            v.sort_unstable();
            v
        };
        let bags_a: Vec<Vec<u32>> = ra.iter().map(|&p| bag(sa, p)).collect();
        let bags_b: Vec<Vec<u32>> = rb.iter().map(|&p| bag(sb, p)).collect();
        let mut cand: Vec<(u64, usize, usize)> = Vec::new();
        for (y, &q) in rb.iter().enumerate() {
            let lb = bags_b[y].len();
            if lb < 4 || !long_enough(sb, q) {
                continue;
            }
            for (x, &p) in ra.iter().enumerate() {
                let la = bags_a[x].len();
                if la < 4 || la * 5 < lb * 3 || lb * 5 < la * 3 || region_a(p) == region_b(q) {
                    continue;
                }
                let common = common_count(&bags_a[x], &bags_b[y]);
                // dice >= 0.8  <=>  2 * common * 5 >= 4 * (la + lb)
                if 10 * common >= 4 * (la + lb) {
                    let score = (common as u64 * 2_000_000) / (la + lb) as u64;
                    cand.push((u64::MAX - score, p, q));
                }
            }
        }
        cand.sort_unstable();
        for (_, p, q) in cand {
            if !used_a[p] && !used_b[q] {
                used_a[p] = true;
                used_b[q] = true;
                found.push((p, q, true));
            }
        }
    }
    found.sort_unstable();
    // The paragraph break each moved paragraph takes along: the one before it when free, else
    // the one after it.
    let units = |s: &Side, ps: &mut dyn Iterator<Item = usize>| -> Vec<(usize, Range<usize>)> {
        let mut taken = vec![false; s.toks.len()];
        let mut out = Vec::new();
        for p in ps {
            let pr = &s.paras[p];
            let (t0, t1) = (pr.t0 as usize, pr.t1 as usize);
            let r = if t0 > 0 && !taken[t0 - 1] {
                taken[t0 - 1] = true;
                t0 - 1..t1
            } else if t1 < s.toks.len() && !taken[t1] {
                taken[t1] = true;
                t0..t1 + 1
            } else {
                t0..t1
            };
            out.push((p, r));
        }
        out
    };
    let ua_units = units(sa, &mut found.iter().map(|f| f.0));
    let mut by_b: Vec<usize> = found.iter().map(|f| f.1).collect();
    by_b.sort_unstable();
    let ub_units = units(sb, &mut by_b.iter().copied());
    found
        .iter()
        .enumerate()
        .map(|(k, &(pa, pb, edited))| {
            let ub = ub_units[ub_units.partition_point(|u| u.0 < pb)].1.clone();
            Move { pa, pb, ua: ua_units[k].1.clone(), ub, edited }
        })
        .collect()
}

fn common_count(x: &[u32], y: &[u32]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(&y[j]) {
            core::cmp::Ordering::Less => i += 1,
            core::cmp::Ordering::Greater => j += 1,
            core::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// Token alignment of one region (the tokens between two aligned paragraphs), moved paragraphs
/// taken out; pushes the ops.
#[allow(clippy::too_many_arguments)]
fn region(
    sa: &Side,
    sb: &Side,
    ra: Range<usize>,
    rb: Range<usize>,
    moves: &[Move],
    move_at_a: &[u32],
    move_at_b: &[u32],
    tal: &mut Aligner,
    ops: &mut Vec<Op>,
) {
    if ra.is_empty() && rb.is_empty() {
        return;
    }
    let filtered = |s: &Side, r: &Range<usize>, at: &[u32], unit: &dyn Fn(&Move) -> Range<usize>| -> Vec<u32> {
        let mut v = Vec::with_capacity(r.len());
        let mut k = r.start;
        while k < r.end {
            if at[k] != u32::MAX {
                k = unit(&moves[at[k] as usize]).end;
                continue;
            }
            v.push(k as u32);
            k += 1;
        }
        let _ = s;
        v
    };
    let fa = filtered(sa, &ra, move_at_a, &|m: &Move| m.ua.clone());
    let fb = filtered(sb, &rb, move_at_b, &|m: &Move| m.ub.clone());
    let mut pairs = if fa.is_empty() || fb.is_empty() {
        Vec::new()
    } else {
        let ka: Vec<u32> = fa.iter().map(|&k| sa.toks[k as usize].key).collect();
        let kb: Vec<u32> = fb.iter().map(|&k| sb.toks[k as usize].key).collect();
        tal.align(&ka, &kb)
    };
    let weight = |s: &Side, f: &[u32], i: usize| -> u64 {
        let t = &s.toks[f[i] as usize];
        if t.kind == TokenKind::Para { 0 } else { s.text[t.range()].chars().count() as u64 }
    };
    cleanup(
        &mut pairs,
        fa.len(),
        fb.len(),
        &|i| weight(sa, &fa, i),
        &|j| weight(sb, &fb, j),
        &|i| sa.toks[fa[i] as usize].key == PARA_KEY,
    );
    let (mut i, mut j) = (ra.start, rb.start);
    for k in 0..=pairs.len() {
        let (ta, tb) = match pairs.get(k) {
            Some(&(x, y)) => (fa[x as usize] as usize, fb[y as usize] as usize),
            None => (ra.end, rb.end),
        };
        while i < ta {
            if move_at_a[i] != u32::MAX {
                let m = move_at_a[i];
                ops.push(Op::MoveOut(m));
                i = moves[m as usize].ua.end;
            } else {
                ops.push(Op::Del(i as u32));
                i += 1;
            }
        }
        while j < tb {
            if move_at_b[j] != u32::MAX {
                let m = move_at_b[j];
                ops.push(Op::MoveIn(m));
                j = moves[m as usize].ub.end;
            } else {
                ops.push(Op::Ins(j as u32));
                j += 1;
            }
        }
        if k < pairs.len() {
            ops.push(Op::Eq(ta as u32, tb as u32));
            i = ta + 1;
            j = tb + 1;
        }
    }
}

/// Walks the ops with a cursor on each text. Between two equal tokens, the bytes of both texts
/// form a hunk when a token was deleted or inserted there or when the white space differs; an
/// equal token whose bytes differ (a number written differently) is a hunk of its own.
fn build(sa: &Side, sb: &Side, ops: &[Op], moves: &[Move]) -> Vec<Raw> {
    let (a, b) = (sa.text.as_bytes(), sb.text.as_bytes());
    let mut out: Vec<Raw> = Vec::new();
    let (mut ac, mut bc) = (0usize, 0usize);
    let (mut at, mut bt) = (0usize, 0usize);
    let mut dirty = false;
    let flush = |out: &mut Vec<Raw>, a0: usize, a1: usize, b0: usize, b1: usize, dirty: bool| {
        if dirty || a[a0..a1] != b[b0..b1] {
            out.push(Raw { a: a0..a1, b: b0..b1, mv: None });
        }
    };
    for &op in ops {
        match op {
            Op::Del(i) => {
                dirty = true;
                at = sa.toks[i as usize].end as usize;
            }
            Op::Ins(j) => {
                dirty = true;
                bt = sb.toks[j as usize].end as usize;
            }
            Op::Eq(i, j) => {
                let (x, y) = (&sa.toks[i as usize], &sb.toks[j as usize]);
                flush(&mut out, ac, x.start as usize, bc, y.start as usize, dirty);
                if a[x.range()] != b[y.range()] {
                    out.push(Raw { a: x.range(), b: y.range(), mv: None });
                }
                ac = x.end as usize;
                bc = y.end as usize;
                at = ac;
                bt = bc;
                dirty = false;
            }
            Op::MoveOut(m) => {
                let u = &moves[m as usize].ua;
                let (us, ue) = (sa.toks[u.start].start as usize, sa.toks[u.end - 1].end as usize);
                flush(&mut out, ac, us, bc, bt, dirty);
                out.push(Raw { a: us..ue, b: bt..bt, mv: Some((m as usize, true)) });
                ac = ue;
                at = ue;
                bc = bt;
                dirty = false;
            }
            Op::MoveIn(m) => {
                let u = &moves[m as usize].ub;
                let (us, ue) = (sb.toks[u.start].start as usize, sb.toks[u.end - 1].end as usize);
                flush(&mut out, ac, at, bc, us, dirty);
                out.push(Raw { a: at..at, b: us..ue, mv: Some((m as usize, false)) });
                bc = ue;
                bt = ue;
                ac = at;
                dirty = false;
            }
        }
    }
    flush(&mut out, ac, a.len(), bc, b.len(), dirty);
    out
}

/// Trims white space both sides share at the ends of a hunk, keeps a changed number with the
/// unit and the word it is written with (`30` → `30일`), and merges hunks that touch.
fn tidy(sa: &Side, sb: &Side, raw: Vec<Raw>) -> Vec<Raw> {
    let (a, b) = (sa.text, sb.text);
    let mut out: Vec<Raw> = Vec::with_capacity(raw.len());
    for mut r in raw {
        if r.mv.is_none() {
            // Common white space at the start and at the end.
            loop {
                let (Some(x), Some(y)) = (a[r.a.clone()].chars().next(), b[r.b.clone()].chars().next()) else { break };
                if x != y || !is_space(x) {
                    break;
                }
                r.a.start += x.len_utf8();
                r.b.start += y.len_utf8();
            }
            loop {
                let (Some(x), Some(y)) = (a[r.a.clone()].chars().next_back(), b[r.b.clone()].chars().next_back())
                else {
                    break;
                };
                if x != y || !is_space(x) {
                    break;
                }
                r.a.end -= x.len_utf8();
                r.b.end -= y.len_utf8();
            }
            if r.a.is_empty() && r.b.is_empty() {
                continue;
            }
            let (pa, pb) = out.last().map_or((0, 0), |p| (p.a.end, p.b.end));
            expand_left(sa, sb, &mut r, pa, pb);
        }
        if let Some(p) = out.last_mut()
            && p.mv.is_none()
            && r.mv.is_none()
            && p.a.end == r.a.start
            && p.b.end == r.b.start
        {
            p.a.end = r.a.end;
            p.b.end = r.b.end;
            continue;
        }
        out.push(r);
    }
    // Right expansion, then merge again.
    let n = out.len();
    for k in 0..n {
        if out[k].mv.is_some() {
            continue;
        }
        let (na, nb) = if k + 1 < n { (out[k + 1].a.start, out[k + 1].b.start) } else { (a.len(), b.len()) };
        let mut r = out[k].clone();
        expand_right(sa, sb, &mut r, na, nb);
        out[k] = r;
    }
    let mut merged: Vec<Raw> = Vec::with_capacity(out.len());
    for r in out {
        if let Some(p) = merged.last_mut()
            && p.mv.is_none()
            && r.mv.is_none()
            && p.a.end == r.a.start
            && p.b.end == r.b.start
        {
            p.a.end = r.a.end;
            p.b.end = r.b.end;
            continue;
        }
        merged.push(r);
    }
    merged
}

fn edge_ok(s: &Side, r: &Range<usize>, at_start: bool) -> bool {
    if r.is_empty() {
        return true;
    }
    let k = if at_start { s.tok_starting_at(r.start) } else { s.tok_ending_at(r.end) };
    k.is_some_and(|k| word_like(s, k))
}

fn expand_left(sa: &Side, sb: &Side, r: &mut Raw, min_a: usize, min_b: usize) {
    loop {
        let (Some(ka), Some(kb)) = (sa.tok_ending_at(r.a.start), sb.tok_ending_at(r.b.start)) else { return };
        if !word_like(sa, ka) || !word_like(sb, kb) || sa.tok_text(ka) != sb.tok_text(kb) {
            return;
        }
        if !edge_ok(sa, &r.a, true) || !edge_ok(sb, &r.b, true) {
            return;
        }
        let (sa0, sb0) = (sa.toks[ka].start as usize, sb.toks[kb].start as usize);
        if sa0 < min_a || sb0 < min_b {
            return;
        }
        r.a.start = sa0;
        r.b.start = sb0;
    }
}

fn expand_right(sa: &Side, sb: &Side, r: &mut Raw, max_a: usize, max_b: usize) {
    loop {
        let (Some(ka), Some(kb)) = (sa.tok_starting_at(r.a.end), sb.tok_starting_at(r.b.end)) else { return };
        if !word_like(sa, ka) || !word_like(sb, kb) || sa.tok_text(ka) != sb.tok_text(kb) {
            return;
        }
        if !edge_ok(sa, &r.a, false) || !edge_ok(sb, &r.b, false) {
            return;
        }
        let (ea, eb) = (sa.toks[ka].end as usize, sb.toks[kb].end as usize);
        if ea > max_a || eb > max_b {
            return;
        }
        r.a.end = ea;
        r.b.end = eb;
    }
}

/// The characters that differ between `a[ra]` and `b[rb]`, as absolute ranges. A single part
/// covering both when they have too little in common for a finer answer to help.
pub(crate) fn char_parts(a: &str, b: &str, ra: &Range<usize>, rb: &Range<usize>) -> Vec<Part> {
    let whole = || vec![Part { a_range: ra.clone(), b_range: rb.clone() }];
    let (x, y) = (&a[ra.clone()], &b[rb.clone()]);
    let cx: Vec<(usize, char)> = x.char_indices().collect();
    let cy: Vec<(usize, char)> = y.char_indices().collect();
    if cx.is_empty() || cy.is_empty() || cx.len() > 4000 || cy.len() > 4000 {
        return whole();
    }
    let mut alphabet: Vec<char> = cx.iter().chain(cy.iter()).map(|p| p.1).collect();
    alphabet.sort_unstable();
    alphabet.dedup();
    let id = |c: char| alphabet.binary_search(&c).unwrap_or(0) as u32;
    let ix: Vec<u32> = cx.iter().map(|p| id(p.1)).collect();
    let iy: Vec<u32> = cy.iter().map(|p| id(p.1)).collect();
    let mut pairs = Aligner::new(alphabet.len()).align(&ix, &iy);
    cleanup(&mut pairs, ix.len(), iy.len(), &|_| 1, &|_| 1, &|_| false);
    let same = pairs.iter().filter(|p| !is_space(cx[p.0 as usize].1)).count();
    let longest = visible_chars(x).max(visible_chars(y));
    if same * 10 < longest * 3 {
        return whole();
    }
    let pos_x = |i: usize| ra.start + if i < cx.len() { cx[i].0 } else { x.len() };
    let pos_y = |j: usize| rb.start + if j < cy.len() { cy[j].0 } else { y.len() };
    let mut parts = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    for k in 0..=pairs.len() {
        let (pi, pj) = pairs.get(k).map_or((cx.len(), cy.len()), |p| (p.0 as usize, p.1 as usize));
        if pi > i || pj > j {
            parts.push(Part { a_range: pos_x(i)..pos_x(pi), b_range: pos_y(j)..pos_y(pj) });
        }
        i = pi + 1;
        j = pj + 1;
    }
    parts
}

/// The edits inside a paragraph that moved: parts over both texts and the class of the most
/// important one.
fn moved_edit(sa: &Side, sb: &Side, mv: &Move, opts: &Options) -> (Class, Vec<Part>) {
    let ra = sa.para_range(mv.pa);
    let rb = sb.para_range(mv.pb);
    let inner = Options { moves: false, chars: false, ..*opts };
    let d = diff(&sa.text[ra.clone()], &sb.text[rb.clone()], &inner);
    let mut class = Class::Text;
    let mut parts = Vec::with_capacity(d.hunks.len());
    for h in &d.hunks {
        if h.class < class {
            class = h.class;
        }
        parts.push(Part {
            a_range: ra.start + h.a_range.start..ra.start + h.a_range.end,
            b_range: rb.start + h.b_range.start..rb.start + h.b_range.end,
        });
    }
    if class == Class::Format || class == Class::Space {
        class = Class::Text;
    }
    (class, parts)
}
