//! Multi-vertex re-extension ("`k`-swap").
//!
//! Delete a set `D` of `k` vertices from a Ramsey `(s,t)`-graph `G`, giving
//! `H = G - D`, and add back `r` new vertices in every possible way that keeps
//! the graph a Ramsey `(s,t)`-graph. With `r = k` this explores the graphs that
//! share the induced subgraph `H` with `G` (the `k`-swap neighbourhood of `G`);
//! with `r = k + 1` it asks whether some larger Ramsey graph contains `H`.
//!
//! Each new vertex is described by its neighbourhood in `H`, which must be a
//! one-vertex extension of `H` (see [`crate::extend`]). For several new
//! vertices with a chosen adjacency pattern among themselves the extra
//! condition is: for every set `X` of new vertices that is a clique, the
//! common neighbourhood in `H` has no `K_{s-|X|}`; for every set `Y` of new
//! vertices that is independent, the common non-neighbourhood has no
//! independent `(t-|Y|)`-set. (A clique of new vertices of size `>= s` is itself
//! forbidden.) These conditions are necessary and sufficient, because every
//! `K_s` of the extended graph splits into new vertices `X` and old vertices
//! forming a clique in their common neighbourhood.

use crate::extend::ExtProblem;
use crate::graph::Graph;

/// A multi-vertex extension: indices into the one-vertex extension list, and
/// the adjacency among the new vertices (`adj[i]` bit `j`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiExt {
    pub masks: Vec<u64>,
    pub adj: Vec<u32>,
}

impl MultiExt {
    /// The extended graph: `h` plus the new vertices `h.n()..`.
    pub fn build(&self, h: &Graph) -> Graph {
        let mut g = h.clone();
        for &m in &self.masks {
            g = g.extend(m);
        }
        let base = h.n();
        for i in 0..self.masks.len() {
            for j in i + 1..self.masks.len() {
                g.set_edge(base + i, base + j, (self.adj[i] >> j) & 1 == 1);
            }
        }
        g
    }
}

/// Whether `X` (common neighbourhood mask `common`) avoids `K_{s-x}` in `h`.
#[inline]
fn clique_ok(h: &Graph, common: u64, x: usize, s: usize) -> bool {
    if x >= s {
        return false;
    }
    h.find_clique_in(common, s - x).is_none()
}

/// Enumerate every way to add `r` new vertices to `h` keeping it an
/// `(s,t)`-graph. `ones` must be the complete list of one-vertex extensions
/// of `h` (each new vertex's neighbourhood is one of them). New vertices are
/// produced with non-decreasing index into `ones`, so each extended graph is
/// found at least once (possibly several times). `f` returns `false` to stop.
pub fn multi_extensions<F: FnMut(&MultiExt) -> bool>(
    h: &Graph,
    ones: &[u64],
    r: usize,
    s: usize,
    t: usize,
    mut f: F,
) -> u64 {
    let hc = h.complement();
    let all = h.all();
    let mut cur = MultiExt { masks: Vec::with_capacity(r), adj: Vec::with_capacity(r) };
    let mut count = 0u64;
    let mut stop = false;
    rec(h, &hc, all, ones, r, s, t, 0, &mut cur, &mut count, &mut f, &mut stop);
    count
}

#[allow(clippy::too_many_arguments)]
fn rec<F: FnMut(&MultiExt) -> bool>(
    h: &Graph,
    hc: &Graph,
    all: u64,
    ones: &[u64],
    r: usize,
    s: usize,
    t: usize,
    start: usize,
    cur: &mut MultiExt,
    count: &mut u64,
    f: &mut F,
    stop: &mut bool,
) {
    if *stop {
        return;
    }
    let j = cur.masks.len();
    if j == r {
        *count += 1;
        if !f(cur) {
            *stop = true;
        }
        return;
    }
    for (idx, &m) in ones.iter().enumerate().skip(start) {
        // Try every adjacency pattern to the j earlier new vertices.
        for pat in 0u32..(1u32 << j) {
            // Check every subset X of earlier new vertices: X + {j}.
            let mut ok = true;
            for sub in 1u32..(1u32 << j) {
                // Clique case: all of sub adjacent to j and pairwise adjacent.
                let in_clique = sub & pat == sub && is_clique(&cur.adj, sub);
                let in_indep = sub & !pat == sub && is_indep(&cur.adj, sub);
                if !in_clique && !in_indep {
                    continue;
                }
                let x = sub.count_ones() as usize + 1;
                if in_clique {
                    let mut common = m;
                    for i in bits32(sub) {
                        common &= cur.masks[i];
                    }
                    if !clique_ok(h, common, x, s) {
                        ok = false;
                        break;
                    }
                }
                if in_indep {
                    let mut common = !m & all;
                    for i in bits32(sub) {
                        common &= !cur.masks[i] & all;
                    }
                    if !clique_ok(hc, common, x, t) {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            cur.masks.push(m);
            for i in 0..j {
                if (pat >> i) & 1 == 1 {
                    cur.adj[i] |= 1 << j;
                }
            }
            cur.adj.push(pat);
            rec(h, hc, all, ones, r, s, t, idx, cur, count, f, stop);
            cur.adj.pop();
            for i in 0..j {
                cur.adj[i] &= !(1 << j);
            }
            cur.masks.pop();
            if *stop {
                return;
            }
        }
    }
}

fn bits32(mut m: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if m == 0 {
            None
        } else {
            let v = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(v)
        }
    })
}

fn is_clique(adj: &[u32], sub: u32) -> bool {
    bits32(sub).all(|i| (adj[i] | (1 << i)) & sub == sub || sub.count_ones() == 1)
}

fn is_indep(adj: &[u32], sub: u32) -> bool {
    bits32(sub).all(|i| adj[i] & sub == 0)
}

/// One-vertex extensions of `h` for `(s,t)`.
pub fn one_vertex_extensions(h: &Graph, s: usize, t: usize) -> Vec<u64> {
    ExtProblem::new(h, s, t).all_solutions()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xorshift(x: &mut u64) -> u64 {
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        *x
    }

    /// Brute force: all graphs on h.n()+r vertices that contain h on the first
    /// h.n() vertices and are (s,t)-graphs, as a set of graph6 strings.
    fn brute(h: &Graph, r: usize, s: usize, t: usize) -> std::collections::BTreeSet<String> {
        let n0 = h.n();
        let n = n0 + r;
        let free: Vec<(usize, usize)> =
            (0..n).flat_map(|v| (0..v).map(move |u| (u, v))).filter(|&(_, v)| v >= n0).collect();
        let mut out = std::collections::BTreeSet::new();
        for m in 0u64..(1 << free.len()) {
            let mut g = Graph::empty(n);
            for u in 0..n0 {
                for v in u + 1..n0 {
                    if h.has_edge(u, v) {
                        g.set_edge(u, v, true);
                    }
                }
            }
            for (i, &(u, v)) in free.iter().enumerate() {
                if (m >> i) & 1 == 1 {
                    g.set_edge(u, v, true);
                }
            }
            if g.is_ramsey(s, t) {
                out.insert(crate::iso::canonical_g6(&g));
            }
        }
        out
    }

    #[test]
    fn multi_extensions_match_brute_force() {
        let mut x = 4242u64;
        let mut nonempty = 0;
        for trial in 0..60 {
            let n0 = 5 + trial % 4;
            let mut h = Graph::empty(n0);
            for i in 0..n0 {
                for j in i + 1..n0 {
                    h.set_edge(i, j, xorshift(&mut x) & 1 == 1);
                }
            }
            for (s, t) in [(3usize, 4usize), (4, 4)] {
                if !h.is_ramsey(s, t) {
                    continue;
                }
                let ones = one_vertex_extensions(&h, s, t);
                for r in 1..=3usize {
                    if n0 * r + r * (r - 1) / 2 > 18 {
                        continue;
                    }
                    let mut got = std::collections::BTreeSet::new();
                    multi_extensions(&h, &ones, r, s, t, |e| {
                        let g = e.build(&h);
                        assert!(g.is_ramsey(s, t));
                        got.insert(crate::iso::canonical_g6(&g));
                        true
                    });
                    let want = brute(&h, r, s, t);
                    if !want.is_empty() {
                        nonempty += 1;
                    }
                    assert_eq!(got, want, "h={} r={r} s={s} t={t}", h.to_graph6());
                }
            }
        }
        assert!(nonempty > 10);
    }
}
