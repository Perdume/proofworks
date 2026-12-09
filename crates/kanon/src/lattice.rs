//! Encoded columns, class tables, roll-up and the lattice search.
use crate::map::{StrIntern, TupleMap, U64Map, U64Set};
use crate::{
    Candidate, Class, Column, Hierarchy, Node, Risk, Role, SearchOptions, Suppress, Table, Unknown,
};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// One quasi-identifier column, encoded.
pub(crate) struct Qi {
    /// Index into the columns.
    pub col: usize,
    /// Number of levels (level 0 .. `*`).
    pub levels: usize,
    /// Level-0 id (atom) of each row.
    pub row: Vec<u32>,
    /// `jump[a][b - a - 1][id]`: the level b id of level a id `id` (a < b).
    pub jump: Vec<Vec<Vec<u32>>>,
    /// `labels[v][id]`: the text shown at level v.
    pub labels: Vec<Vec<String>>,
}

impl Qi {
    fn card(&self, v: usize) -> usize {
        self.labels[v].len()
    }

    /// Map from level `a` ids to level `b` ids; `None` when `a == b`.
    fn lift(&self, a: usize, b: usize) -> Option<&[u32]> {
        (a < b).then(|| self.jump[a][b - a - 1].as_slice())
    }
}

/// Columns encoded once for every query.
pub struct Data {
    pub(crate) qi: Vec<Qi>,
    /// Value id of each row, per sensitive column.
    pub(crate) sens: Vec<Vec<u32>>,
    /// Distinct values per sensitive column.
    sens_card: Vec<usize>,
    /// The text of each sensitive value id.
    sens_labels: Vec<Vec<String>>,
    pub(crate) rows: usize,
    base_plain: Option<Tab>,
    base_sens: Option<Tab>,
}

/// A class table at a node, column-major: entries unique on (quasi ids at
/// the node, then sensitive ids when `with_sens`), with their row counts.
#[derive(Clone)]
pub(crate) struct Tab {
    pub node: Node,
    pub with_sens: bool,
    pub cols: Vec<Vec<u32>>,
    pub counts: Vec<u32>,
}

impl Tab {
    fn len(&self) -> usize {
        self.counts.len()
    }

    fn words(&self) -> usize {
        self.counts.len() * (self.cols.len() + 1)
    }
}

/// One word of a grouping: ids, how they map to the grouping's level (`None`:
/// as they are), and how many values that level has.
struct Part<'a> {
    ids: &'a [u32],
    lift: Option<&'a [u32]>,
    card: usize,
}

/// A partition of `n` items: the group of each, and the first item of each
/// group (groups numbered in order of first item).
pub(crate) struct Groups {
    pub of: Vec<u32>,
    pub first: Vec<u32>,
}

/// Groups `n` items by the tuple of their (lifted) words. Each item's tuple
/// becomes one mixed-radix `u64` (Horner, word by word); when the next word
/// would overflow it, the codes so far are renumbered densely first (at most
/// `n` values), so any number of words of any size fits.
fn group(n: usize, parts: &[Part<'_>]) -> Groups {
    let mut codes = vec![0u64; n];
    let mut prod: u64 = 1;
    for p in parts {
        let card = p.card.max(1) as u64;
        if prod.checked_mul(card).is_none_or(|x| x == u64::MAX) {
            let g = densify(&codes, prod);
            prod = g.first.len().max(1) as u64;
            for (c, &o) in codes.iter_mut().zip(&g.of) {
                *c = o as u64;
            }
        }
        match p.lift {
            Some(l) => {
                for (c, &k) in codes.iter_mut().zip(p.ids) {
                    *c = *c * card + l[k as usize] as u64;
                }
            }
            None => {
                for (c, &k) in codes.iter_mut().zip(p.ids) {
                    *c = *c * card + k as u64;
                }
            }
        }
        prod *= card;
    }
    densify(&codes, prod)
}

fn densify(codes: &[u64], prod: u64) -> Groups {
    let n = codes.len();
    let mut map = U64Map::with_capacity(n.min(prod.min(usize::MAX as u64) as usize));
    let mut of = Vec::with_capacity(n);
    let mut first = Vec::new();
    for (e, &c) in codes.iter().enumerate() {
        let (id, new) = map.id(c);
        if new {
            first.push(e as u32);
        }
        of.push(id);
    }
    Groups { of, first }
}

/// The classes of a table: per class its size and the fewest distinct
/// sensitive values over the sensitive columns, and an entry of it.
pub(crate) struct Classes {
    pub size: Vec<u64>,
    /// `usize::MAX` without sensitive columns or without `with_sens`.
    pub distinct: Vec<usize>,
    /// An entry of each class (`None`: entry i is class i).
    pub first: Option<Vec<u32>>,
}

impl Classes {
    pub(crate) fn bad(&self, c: usize, k: usize, l: Option<usize>) -> bool {
        self.size[c] < k as u64 || l.is_some_and(|l| self.distinct[c] < l)
    }

    pub(crate) fn suppressed(&self, k: usize, l: Option<usize>) -> usize {
        (0..self.size.len())
            .filter(|&c| self.bad(c, k, l))
            .map(|c| self.size[c] as usize)
            .sum()
    }

    fn entry(&self, c: usize) -> usize {
        self.first.as_ref().map_or(c, |f| f[c] as usize)
    }
}

impl Data {
    /// Encodes the columns: every distinct value is generalized once per level.
    pub fn new(cols: &[Column]) -> Data {
        let rows = cols.iter().map(|c| c.values.len()).max().unwrap_or(0);
        fn cell(c: &Column, r: usize) -> &str {
            c.values.get(r).map(String::as_str).unwrap_or("")
        }
        let mut qi = Vec::new();
        let mut sens = Vec::new();
        let mut sens_card = Vec::new();
        let mut sens_labels = Vec::new();
        for (ci, c) in cols.iter().enumerate() {
            match &c.role {
                Role::Quasi(h) => qi.push(encode(ci, h, (0..rows).map(|r| cell(c, r)))),
                Role::Sensitive => {
                    let mut ids = StrIntern::new();
                    sens.push((0..rows).map(|r| ids.id(cell(c, r).trim())).collect());
                    sens_card.push(ids.len());
                    sens_labels.push(ids.items);
                }
                _ => {}
            }
        }
        Data {
            qi,
            sens,
            sens_card,
            sens_labels,
            rows,
            base_plain: None,
            base_sens: None,
        }
    }

    /// Number of rows.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Number of levels of each quasi-identifier, in column order.
    pub fn levels(&self) -> Vec<usize> {
        self.qi.iter().map(|q| q.levels).collect()
    }

    /// The bottom node's table, made once from the rows.
    fn base(&mut self, with_sens: bool) -> &Tab {
        let with_sens = with_sens && !self.sens.is_empty();
        let ready = if with_sens {
            self.base_sens.is_some()
        } else {
            self.base_plain.is_some()
        };
        if !ready {
            let mut parts: Vec<Part<'_>> = self
                .qi
                .iter()
                .map(|q| Part {
                    ids: &q.row,
                    lift: None,
                    card: q.card(0),
                })
                .collect();
            if with_sens {
                parts.extend(self.sens.iter().zip(&self.sens_card).map(|(s, &c)| Part {
                    ids: s,
                    lift: None,
                    card: c,
                }));
            }
            let g = group(self.rows, &parts);
            let mut counts = vec![0u32; g.first.len()];
            for &o in &g.of {
                counts[o as usize] += 1;
            }
            let cols = parts
                .iter()
                .map(|p| g.first.iter().map(|&e| p.ids[e as usize]).collect())
                .collect();
            let t = Tab {
                node: vec![0; self.qi.len()],
                with_sens,
                cols,
                counts,
            };
            if with_sens {
                self.base_sens = Some(t);
            } else {
                self.base_plain = Some(t);
            }
        }
        self.base_ref(with_sens)
    }

    fn base_ref(&self, with_sens: bool) -> &Tab {
        if with_sens && !self.sens.is_empty() {
            self.base_sens.as_ref()
        } else {
            self.base_plain.as_ref()
        }
        .unwrap()
    }

    /// Distinct ids of word `i` of a table at `node` (quasi columns, then
    /// sensitive ones).
    fn card(&self, node: &[u8], i: usize) -> usize {
        match self.qi.get(i) {
            Some(q) => q.card(node[i] as usize),
            None => self.sens_card[i - self.qi.len()],
        }
    }

    /// Rolls `src` (a node at or below `node`) up to `node`.
    pub(crate) fn rollup(&self, src: &Tab, node: &[u8]) -> Tab {
        let parts: Vec<Part<'_>> = (0..src.cols.len())
            .map(|i| Part {
                ids: &src.cols[i],
                lift: self
                    .qi
                    .get(i)
                    .and_then(|q| q.lift(src.node[i] as usize, node[i] as usize)),
                card: self.card(node, i),
            })
            .collect();
        let g = group(src.len(), &parts);
        let mut counts = vec![0u32; g.first.len()];
        for (&o, &c) in g.of.iter().zip(&src.counts) {
            counts[o as usize] += c;
        }
        let cols = parts
            .iter()
            .map(|p| match p.lift {
                Some(l) => g
                    .first
                    .iter()
                    .map(|&e| l[p.ids[e as usize] as usize])
                    .collect(),
                None => g.first.iter().map(|&e| p.ids[e as usize]).collect(),
            })
            .collect();
        Tab {
            node: node.to_vec(),
            with_sens: src.with_sens,
            cols,
            counts,
        }
    }

    /// Groups the entries of `t` into classes.
    pub(crate) fn classes_of(&self, t: &Tab) -> Classes {
        let q = self.qi.len();
        let s = t.cols.len() - q;
        if s == 0 {
            // entries are unique on the quasi ids: each is a class
            let n = t.len();
            return Classes {
                size: t.counts.iter().map(|&c| c as u64).collect(),
                distinct: vec![usize::MAX; n],
                first: None,
            };
        }
        let parts: Vec<Part<'_>> = (0..q)
            .map(|i| Part {
                ids: &t.cols[i],
                lift: None,
                card: self.card(&t.node, i),
            })
            .collect();
        let g = group(t.len(), &parts);
        let n = g.first.len();
        let mut size = vec![0u64; n];
        for (&o, &c) in g.of.iter().zip(&t.counts) {
            size[o as usize] += c as u64;
        }
        let distinct = if s == 1 {
            // entries are unique on (class, value): count them
            let mut d = vec![0usize; n];
            for &c in &g.of {
                d[c as usize] += 1;
            }
            d
        } else {
            let mut d = vec![usize::MAX; n];
            for j in 0..s {
                let mut seen = U64Set::with_capacity(t.len());
                let mut cnt = vec![0usize; n];
                for (&c, &v) in g.of.iter().zip(&t.cols[q + j]) {
                    if seen.insert(((c as u64) << 32) | v as u64) {
                        cnt[c as usize] += 1;
                    }
                }
                for (x, y) in d.iter_mut().zip(cnt) {
                    *x = (*x).min(y);
                }
            }
            d
        };
        Classes {
            size,
            distinct,
            first: Some(g.first),
        }
    }

    /// The table at `node`, rolled up from the base.
    pub(crate) fn table(&mut self, node: &[u8], with_sens: bool) -> Tab {
        self.base(with_sens);
        let base = self.base_ref(with_sens);
        self.rollup(base, node)
    }

    fn check_node(&self, node: &[u8]) -> Result<(), crate::Error> {
        if node.len() != self.qi.len() {
            return Err(crate::Error::NodeLength {
                want: self.qi.len(),
                got: node.len(),
            });
        }
        for (i, (&v, q)) in node.iter().zip(&self.qi).enumerate() {
            if v as usize >= q.levels {
                return Err(crate::Error::Level {
                    column: q.col,
                    index: i,
                    level: v,
                    levels: q.levels,
                });
            }
        }
        Ok(())
    }

    /// Risk figures of the table generalized to `node`.
    pub fn risk(&mut self, node: &[u8], k: usize, l: Option<usize>) -> Result<Risk, crate::Error> {
        self.check_node(node)?;
        let t = self.table(node, l.is_some());
        let c = self.classes_of(&t);
        Ok(risk_of(&c, k, l, self.rows))
    }

    /// The classes at `node`, in order of first row.
    pub fn classes(&mut self, node: &[u8]) -> Result<Vec<Class>, crate::Error> {
        self.check_node(node)?;
        let t = self.table(node, true);
        let c = self.classes_of(&t);
        let rc = self.row_classes(node, &t, &c);
        let mut seen = vec![false; c.size.len()];
        let mut order = Vec::with_capacity(c.size.len());
        for &cl in &rc {
            if !seen[cl as usize] {
                seen[cl as usize] = true;
                order.push(cl as usize);
            }
        }
        let q = self.qi.len();
        Ok(order
            .into_iter()
            .map(|cl| {
                let e = c.entry(cl);
                Class {
                    key: (0..q)
                        .map(|i| self.qi[i].labels[node[i] as usize][t.cols[i][e] as usize].clone())
                        .collect(),
                    size: c.size[cl] as usize,
                    distinct: c.distinct[cl],
                }
            })
            .collect())
    }

    /// The class of every row at `node`, numbered as in `c` (classes of `t`).
    fn row_classes(&self, node: &[u8], t: &Tab, c: &Classes) -> Vec<u32> {
        let q = self.qi.len();
        if q == 0 {
            return vec![0; self.rows];
        }
        // the quasi ids at `node` of every class, then of every row: one grouping
        let nc = c.size.len();
        let mut parts_ids: Vec<Vec<u32>> = Vec::with_capacity(q);
        for (i, (qi, &lv)) in self.qi.iter().zip(node).enumerate() {
            let lift = qi.lift(0, lv as usize);
            let mut ids: Vec<u32> = (0..nc).map(|cl| t.cols[i][c.entry(cl)]).collect();
            ids.extend(qi.row.iter().map(|&a| lift.map_or(a, |l| l[a as usize])));
            parts_ids.push(ids);
        }
        let parts: Vec<Part<'_>> = (0..q)
            .map(|i| Part {
                ids: &parts_ids[i],
                lift: None,
                card: self.card(node, i),
            })
            .collect();
        let g = group(nc + self.rows, &parts);
        // the classes come first, so group id == class number for them
        g.of[nc..].to_vec()
    }

    /// Generalizes every quasi column to `node`, leaves identifier columns
    /// out, and suppresses the rows of classes below k (or l).
    pub fn apply(
        &mut self,
        cols: &[Column],
        node: &[u8],
        k: usize,
        l: Option<usize>,
        mode: Suppress,
    ) -> Result<Table, crate::Error> {
        self.check_node(node)?;
        let t = self.table(node, l.is_some());
        let c = self.classes_of(&t);
        let rc = self.row_classes(node, &t, &c);
        let kept: Vec<usize> = (0..cols.len())
            .filter(|&i| cols[i].role != Role::Identifier)
            .collect();
        let mut qpos = vec![usize::MAX; cols.len()];
        for (i, q) in self.qi.iter().enumerate() {
            qpos[q.col] = i;
        }
        let mut rows = Vec::new();
        let mut removed = Vec::new();
        for (r, &cl) in rc.iter().enumerate() {
            let bad = c.bad(cl as usize, k, l);
            if bad {
                removed.push(r);
                if mode == Suppress::Delete {
                    continue;
                }
            }
            rows.push(
                kept.iter()
                    .map(|&ci| match qpos[ci] {
                        usize::MAX => cols[ci].values.get(r).cloned().unwrap_or_default(),
                        _ if bad => String::from("*"),
                        i => {
                            let q = &self.qi[i];
                            let lv = node[i] as usize;
                            let a = q.row[r];
                            let id = q.lift(0, lv).map_or(a, |m| m[a as usize]);
                            q.labels[lv][id as usize].clone()
                        }
                    })
                    .collect(),
            );
        }
        Ok(Table {
            header: kept.iter().map(|&i| cols[i].name.clone()).collect(),
            rows,
            removed,
        })
    }

    /// Every minimal passing node, with the search's own figures.
    pub fn search(
        &mut self,
        o: &SearchOptions,
    ) -> Result<(Vec<Candidate>, crate::SearchStats), crate::Error> {
        let q = self.qi.len();
        let tops: Vec<u8> = (0..q)
            .map(|i| {
                let full = (self.qi[i].levels - 1) as u8;
                o.max_levels
                    .get(i)
                    .copied()
                    .flatten()
                    .map_or(full, |m| m.min(full))
            })
            .collect();
        let mut nodes: u64 = 1;
        for &t in &tops {
            nodes = nodes.saturating_mul(t as u64 + 1);
        }
        if nodes > crate::MAX_NODES as u64 {
            return Err(crate::Error::TooLarge { nodes });
        }
        let n = nodes as usize;
        let limit = suppress_rows(o.suppress_limit, self.rows);
        let l = if self.sens.is_empty() { None } else { o.l };
        let with_sens = l.is_some();
        // mixed radix: column 0 most significant (P34's itertools.product order)
        let mut stride = vec![1usize; q];
        for i in (0..q.saturating_sub(1)).rev() {
            stride[i] = stride[i + 1] * (tops[i + 1] as usize + 1);
        }
        let decode = |mut x: usize, out: &mut [u8]| {
            for i in 0..q {
                out[i] = (x / stride[i]) as u8;
                x %= stride[i];
            }
        };
        let hmax: usize = tops.iter().map(|&t| t as usize).sum();
        let mut by_h: Vec<Vec<u32>> = vec![Vec::new(); hmax + 1];
        let mut cur = vec![0u8; q];
        for x in 0..n {
            decode(x, &mut cur);
            by_h[cur.iter().map(|&v| v as usize).sum::<usize>()].push(x as u32);
        }
        const PASS: u8 = 1;
        const FAIL: u8 = 2;
        let mut state = vec![0u8; n];
        let base_words = self.base(with_sens).words();
        let mut cache = Cache::new(base_words);
        let mut evaluated = 0usize;
        let mut stack: Vec<usize> = Vec::new();
        let mut node = vec![0u8; q];
        let mut v = vec![0u8; q];
        for h in bisect_order(0, hmax) {
            for &x in &by_h[h] {
                let x = x as usize;
                if state[x] != 0 {
                    continue;
                }
                decode(x, &mut node);
                let t = self.table_cached(&mut cache, &node, with_sens);
                let c = self.classes_of(&t);
                evaluated += 1;
                let pass = c.suppressed(o.k, l) <= limit;
                cache.put(t);
                // mark the closure: above a pass passes, below a fail fails
                let mark = if pass { PASS } else { FAIL };
                state[x] = mark;
                stack.push(x);
                while let Some(y) = stack.pop() {
                    decode(y, &mut v);
                    for i in 0..q {
                        let next = if pass {
                            (v[i] < tops[i]).then(|| y + stride[i])
                        } else {
                            (v[i] > 0).then(|| y - stride[i])
                        };
                        if let Some(z) = next {
                            if state[z] == 0 {
                                state[z] = mark;
                                stack.push(z);
                            }
                        }
                    }
                }
            }
        }
        // minimal: passes, and every node one step down fails
        let mut out = Vec::new();
        for x in 0..n {
            if state[x] != PASS {
                continue;
            }
            decode(x, &mut node);
            if !(0..q).all(|i| node[i] == 0 || state[x - stride[i]] == FAIL) {
                continue;
            }
            let c = match cache.exact(&node) {
                Some(t) => self.classes_of(t),
                None => {
                    let t = self.table_cached(&mut cache, &node, with_sens);
                    self.classes_of(&t)
                }
            };
            out.push(self.candidate(&node, &c, o, l));
        }
        out.sort_by(|a, b| {
            a.weighted_loss
                .partial_cmp(&b.weighted_loss)
                .unwrap_or(core::cmp::Ordering::Equal)
                .then(a.suppressed.cmp(&b.suppressed))
                .then(a.node.cmp(&b.node))
        });
        let stats = crate::SearchStats {
            nodes: n,
            evaluated,
            minimal: out.len(),
            suppress_rows: limit,
            rolled: cache.rolled,
        };
        Ok((out, stats))
    }

    fn candidate(
        &self,
        node: &[u8],
        c: &Classes,
        o: &SearchOptions,
        l: Option<usize>,
    ) -> Candidate {
        let q = node.len();
        let suppressed = c.suppressed(o.k, l);
        let kept = (0..c.size.len()).filter(|&i| !c.bad(i, o.k, l)).count();
        let ws: Vec<f64> = (0..q)
            .map(|i| o.weights.get(i).copied().unwrap_or(1.0).max(0.0))
            .collect();
        let frac: Vec<f64> = (0..q)
            .map(|i| node[i] as f64 / (self.qi[i].levels - 1).max(1) as f64)
            .collect();
        let wsum: f64 = ws.iter().sum();
        Candidate {
            node: node.to_vec(),
            suppressed,
            classes: kept,
            avg_class: if kept == 0 {
                0.0
            } else {
                (self.rows - suppressed) as f64 / kept as f64
            },
            below_l_classes: l.map_or(0, |l| {
                (0..c.size.len())
                    .filter(|&i| c.size[i] >= o.k as u64 && c.distinct[i] < l)
                    .count()
            }),
            loss: if q == 0 {
                0.0
            } else {
                frac.iter().sum::<f64>() / q as f64
            },
            weighted_loss: if wsum > 0.0 {
                frac.iter().zip(&ws).map(|(f, w)| f * w).sum::<f64>() / wsum
            } else {
                0.0
            },
        }
    }

    /// The table at `node`, rolled up from the smallest cached table below it
    /// (or the base).
    pub(crate) fn table_cached(&mut self, cache: &mut Cache, node: &[u8], with_sens: bool) -> Tab {
        self.base(with_sens);
        let base = self.base_ref(with_sens);
        let src = cache.best_below(node).unwrap_or(base);
        let n = src.len() as u64;
        let t = self.rollup(src, node);
        cache.rolled += n;
        t
    }

    /// Gate hook (tests/rollup.rs): the class tables of `nodes`, made in this
    /// order the way [`Data::search`] makes them (each rolled up from the
    /// smallest table already made below it), as (texts of the quasi columns
    /// at the node, then of the sensitive columns when `with_sens`; rows).
    #[doc(hidden)]
    pub fn rollup_tables(
        &mut self,
        nodes: &[Node],
        with_sens: bool,
    ) -> Vec<Vec<(Vec<String>, u32)>> {
        let words = self.base(with_sens).words();
        let mut cache = Cache::new(words);
        let mut out = Vec::new();
        for node in nodes {
            let t = self.table_cached(&mut cache, node, with_sens);
            let q = self.qi.len();
            out.push(
                (0..t.len())
                    .map(|e| {
                        let mut key: Vec<String> = (0..q)
                            .map(|i| {
                                self.qi[i].labels[node[i] as usize][t.cols[i][e] as usize].clone()
                            })
                            .collect();
                        for j in 0..t.cols.len() - q {
                            key.push(self.sens_labels[j][t.cols[q + j][e] as usize].clone());
                        }
                        (key, t.counts[e])
                    })
                    .collect(),
            );
            cache.put(t);
        }
        out
    }

    /// Unread values of each quasi column (columns with none are left out).
    pub fn unknown(&self, cols: &[Column]) -> Vec<Unknown> {
        let mut out = Vec::new();
        for q in &self.qi {
            let c = &cols[q.col];
            let Role::Quasi(h) = &c.role else { continue };
            let mut u = Unknown {
                column: q.col,
                count: 0,
                examples: Vec::new(),
            };
            // judge each distinct value once
            let mut seen = StrIntern::new();
            let mut verdict: Vec<bool> = Vec::new();
            for v in &c.values {
                let t = v.trim();
                if t.is_empty() {
                    continue;
                }
                let before = seen.len();
                let id = seen.id(t) as usize;
                if seen.len() > before {
                    verdict.push(h.generalize(t, 0).is_none());
                }
                if verdict[id] {
                    u.count += 1;
                    if u.examples.len() < 5 && !u.examples.iter().any(|e| e == t) {
                        u.examples.push(String::from(t));
                    }
                }
            }
            if u.count > 0 {
                out.push(u);
            }
        }
        out
    }
}

/// Rows that may be suppressed: floor(share × rows), share clamped to [0, 1].
pub(crate) fn suppress_rows(share: f64, rows: usize) -> usize {
    let s = if share.is_nan() {
        0.0
    } else {
        share.clamp(0.0, 1.0)
    };
    (s * rows as f64 + 1e-9) as usize
}

pub(crate) fn risk_of(c: &Classes, k: usize, l: Option<usize>, rows: usize) -> Risk {
    let n = c.size.len();
    Risk {
        classes: n,
        unique: c.size.iter().filter(|&&s| s == 1).count(),
        below_k_rows: c
            .size
            .iter()
            .filter(|&&s| s < k as u64)
            .map(|&s| s as usize)
            .sum(),
        below_l_classes: match l {
            Some(l) => (0..n)
                .filter(|&i| c.size[i] >= k as u64 && c.distinct[i] < l)
                .count(),
            None => 0,
        },
        avg_class: if n == 0 { 0.0 } else { rows as f64 / n as f64 },
        max_risk: c.size.iter().min().map_or(0.0, |&m| 1.0 / m as f64),
    }
}

/// Encodes one quasi column. Level ids are interned top-down on (text at
/// the level, id one level up), so a level's id always determines the ids
/// above it and roll-up is exact. (For the built-in hierarchies the text at
/// a level already determines the levels above; a partial custom table may
/// not, and then equal texts with different parents stay apart.)
fn encode<'a>(col: usize, h: &Hierarchy, cells: impl Iterator<Item = &'a str>) -> Qi {
    let levels = h.levels();
    // distinct raw values first
    let mut raw = StrIntern::new();
    let row_raw: Vec<u32> = cells.map(|v| raw.id(v.trim())).collect();
    let nraw = raw.len();
    // per level, per raw value: the id at that level
    let mut ids: Vec<Vec<u32>> = vec![vec![0; nraw]; levels];
    let mut labels: Vec<Vec<String>> = vec![Vec::new(); levels];
    labels[levels - 1].push(String::from("*"));
    for v in (0..levels - 1).rev() {
        let mut texts = StrIntern::new();
        let mut map = TupleMap::with_capacity(2, nraw);
        for (r, s) in raw.items.iter().enumerate() {
            let (text, _) = h.key(s, v);
            let t = texts.id(&text);
            let (id, new) = map.id(&[t, ids[v + 1][r]]);
            if new {
                labels[v].push(text);
            }
            ids[v][r] = id;
        }
    }
    // jump[a][b - a - 1]: level a id -> level b id
    let mut jump: Vec<Vec<Vec<u32>>> = Vec::with_capacity(levels);
    for a in 0..levels {
        let mut per = Vec::new();
        for b in a + 1..levels {
            let mut m = vec![0u32; labels[a].len()];
            for r in 0..nraw {
                m[ids[a][r] as usize] = ids[b][r];
            }
            per.push(m);
        }
        jump.push(per);
    }
    let row = row_raw.iter().map(|&r| ids[0][r as usize]).collect();
    Qi {
        col,
        levels,
        row,
        jump,
        labels,
    }
}

/// Heights from the middle out by halves (P34 `bisect_order`).
pub(crate) fn bisect_order(lo: usize, hi: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut q: alloc::collections::VecDeque<(isize, isize)> = alloc::collections::VecDeque::new();
    q.push_back((lo as isize, hi as isize));
    while let Some((a, b)) = q.pop_front() {
        if a > b {
            continue;
        }
        let m = (a + b).div_euclid(2);
        out.push(m as usize);
        q.push_back((a, m - 1));
        q.push_back((m + 1, b));
    }
    out
}

/// Tables of evaluated nodes kept for roll-up, within a word budget; the
/// largest go first when it is exceeded.
pub(crate) struct Cache {
    tabs: Vec<Tab>,
    pub(crate) rolled: u64,
    words: usize,
    budget: usize,
}

impl Cache {
    pub(crate) fn new(base_words: usize) -> Cache {
        Cache {
            tabs: Vec::new(),
            rolled: 0,
            words: 0,
            budget: (base_words * 8).clamp(1 << 16, 1 << 24),
        }
    }

    fn exact(&self, node: &[u8]) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.node == node)
    }

    fn best_below(&self, node: &[u8]) -> Option<&Tab> {
        self.tabs
            .iter()
            .filter(|t| t.node.iter().zip(node).all(|(a, b)| a <= b))
            .min_by_key(|t| t.len())
    }

    pub(crate) fn put(&mut self, t: Tab) {
        let w = t.words();
        if w > self.budget / 4 {
            return;
        }
        self.words += w;
        self.tabs.push(t);
        while self.words > self.budget {
            let (i, _) = self
                .tabs
                .iter()
                .enumerate()
                .max_by_key(|(_, t)| t.len())
                .unwrap();
            let t = self.tabs.swap_remove(i);
            self.words -= t.words();
        }
        // keep the scan short: many small tables are rarely all useful
        if self.tabs.len() > 256 {
            let t = self.tabs.remove(0);
            self.words -= t.words();
        }
    }
}
