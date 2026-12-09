//! Canonical labelling by individualisation and refinement.
//!
//! The search tree is the textbook one (no automorphism pruning): start from a
//! vertex-invariant colouring, refine to an equitable colouring (colour
//! refinement / 1-WL with the colours kept in a canonical order), then branch
//! on every vertex of the first non-singleton cell. Every leaf is a discrete
//! colouring and therefore a relabelling; the canonical form is the
//! lexicographically smallest relabelled adjacency matrix over all leaves.
//! Because every step depends only on the isomorphism type, two graphs are
//! isomorphic iff their canonical forms are equal.
//!
//! Without pruning the number of leaves is at least the order of the
//! automorphism group, so this is meant for graphs with small groups (the
//! Ramsey graphs handled here have groups of order 1 or 2). [`canonical`]
//! gives up and returns `None` after `leaf_limit` leaves.

use crate::graph::{Graph, bits};

/// Canonical form and a labelling that produces it.
#[derive(Clone, Debug)]
pub struct Canon {
    /// The canonically relabelled graph.
    pub graph: Graph,
    /// `perm[v]` is the new label of vertex `v` (one leaf achieving the minimum).
    pub perm: Vec<usize>,
    /// Number of leaves visited.
    pub leaves: u64,
    /// Leaves whose relabelled graph equals the canonical form; this is the
    /// order of the automorphism group when the tree is complete.
    pub min_leaves: u64,
}

fn vertex_invariant(g: &Graph, v: usize) -> u64 {
    let n = g.n();
    let all = g.all();
    let nb = g.nbrs(v);
    let non = all & !nb & !(1u64 << v);
    let mut tri = 0u64;
    for u in bits(nb) {
        tri += (g.nbrs(u) & nb).count_ones() as u64;
    }
    let mut itri = 0u64;
    for u in bits(non) {
        itri += (!g.nbrs(u) & non & !(1u64 << u)).count_ones() as u64;
    }
    let _ = n;
    ((nb.count_ones() as u64) << 40) | ((tri / 2) << 20) | (itri / 2)
}

/// Equitable refinement of `color` (colours are cell start positions).
fn refine(g: &Graph, color: &mut [u32]) {
    let n = g.n();
    let mut ncells = distinct(color);
    loop {
        // Distinct colours in increasing order.
        let mut cols: Vec<u32> = color.to_vec();
        cols.sort_unstable();
        cols.dedup();
        let idx = |c: u32| cols.binary_search(&c).unwrap();
        let mut sigs: Vec<(Vec<u32>, usize)> = (0..n)
            .map(|v| {
                let mut s = vec![0u32; cols.len() + 1];
                s[0] = color[v];
                for u in bits(g.nbrs(v)) {
                    s[1 + idx(color[u])] += 1;
                }
                (s, v)
            })
            .collect();
        sigs.sort();
        let mut pos = 0usize;
        for i in 0..n {
            if i > 0 && sigs[i].0 != sigs[i - 1].0 {
                pos = i;
            }
            color[sigs[i].1] = pos as u32;
        }
        let nc = distinct(color);
        if nc == ncells {
            return;
        }
        ncells = nc;
    }
}

fn distinct(color: &[u32]) -> usize {
    let mut c = color.to_vec();
    c.sort_unstable();
    c.dedup();
    c.len()
}

fn initial_coloring(g: &Graph) -> Vec<u32> {
    let n = g.n();
    let inv: Vec<u64> = (0..n).map(|v| vertex_invariant(g, v)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&v| inv[v]);
    let mut color = vec![0u32; n];
    let mut pos = 0usize;
    for i in 0..n {
        if i > 0 && inv[order[i]] != inv[order[i - 1]] {
            pos = i;
        }
        color[order[i]] = pos as u32;
    }
    color
}

struct Search<'a> {
    g: &'a Graph,
    best: Option<(Vec<u64>, Vec<usize>)>,
    leaves: u64,
    min_leaves: u64,
    limit: u64,
}

impl Search<'_> {
    fn go(&mut self, color: Vec<u32>) -> bool {
        let n = self.g.n();
        // First non-singleton cell (smallest colour with more than one vertex).
        let mut counts = vec![0u32; n];
        for &c in &color {
            counts[c as usize] += 1;
        }
        let target = (0..n).find(|&c| counts[c] > 1);
        match target {
            None => {
                self.leaves += 1;
                let perm: Vec<usize> = color.iter().map(|&c| c as usize).collect();
                let h = self.g.relabel(&perm);
                let key = h.adj().to_vec();
                match &self.best {
                    Some((b, _)) if key > *b => {}
                    Some((b, _)) if key == *b => self.min_leaves += 1,
                    _ => {
                        self.best = Some((key, perm));
                        self.min_leaves = 1;
                    }
                }
                self.leaves < self.limit
            }
            Some(c) => {
                let cell: Vec<usize> = (0..n).filter(|&v| color[v] as usize == c).collect();
                for &v in &cell {
                    let mut col = color.clone();
                    for &u in &cell {
                        if u != v {
                            col[u] = c as u32 + 1;
                        }
                    }
                    refine(self.g, &mut col);
                    if !self.go(col) {
                        return false;
                    }
                }
                true
            }
        }
    }
}

/// Canonical form of `g`, or `None` if more than `leaf_limit` leaves are needed.
pub fn canonical(g: &Graph, leaf_limit: u64) -> Option<Canon> {
    let mut color = initial_coloring(g);
    refine(g, &mut color);
    let mut s = Search { g, best: None, leaves: 0, min_leaves: 0, limit: leaf_limit };
    if !s.go(color) {
        return None;
    }
    let (_, perm) = s.best.expect("at least one leaf");
    Some(Canon { graph: g.relabel(&perm), perm, leaves: s.leaves, min_leaves: s.min_leaves })
}

/// Canonical graph6 string (panics if the leaf limit of 10^6 is exceeded).
pub fn canonical_g6(g: &Graph) -> String {
    canonical(g, 1_000_000).expect("automorphism group too large for the plain search").graph.to_graph6()
}

/// An isomorphism `perm` with `a.relabel(perm) == b`, if one exists.
pub fn isomorphism(a: &Graph, b: &Graph) -> Option<Vec<usize>> {
    if a.n() != b.n() || a.edge_count() != b.edge_count() {
        return None;
    }
    let ca = canonical(a, 1_000_000)?;
    let cb = canonical(b, 1_000_000)?;
    if ca.graph != cb.graph {
        return None;
    }
    // a --pa--> C <--pb-- b, so a -> b is pb^-1 . pa.
    let n = a.n();
    let mut inv_b = vec![0usize; n];
    for v in 0..n {
        inv_b[cb.perm[v]] = v;
    }
    let perm: Vec<usize> = (0..n).map(|v| inv_b[ca.perm[v]]).collect();
    debug_assert_eq!(&a.relabel(&perm), b);
    Some(perm)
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

    fn shuffle(n: usize, x: &mut u64) -> Vec<usize> {
        let mut p: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = (xorshift(x) % (i as u64 + 1)) as usize;
            p.swap(i, j);
        }
        p
    }

    #[test]
    fn canonical_form_is_invariant_under_relabelling() {
        let mut x = 99u64;
        for n in [5usize, 9, 16, 30, 42] {
            for _ in 0..10 {
                let mut g = Graph::empty(n);
                for i in 0..n {
                    for j in i + 1..n {
                        g.set_edge(i, j, xorshift(&mut x) % 3 == 0);
                    }
                }
                let c = canonical_g6(&g);
                for _ in 0..5 {
                    let h = g.relabel(&shuffle(n, &mut x));
                    assert_eq!(canonical_g6(&h), c);
                    let p = isomorphism(&g, &h).unwrap();
                    assert_eq!(g.relabel(&p), h);
                }
            }
        }
    }

    #[test]
    fn symmetric_graphs_and_group_order() {
        // C_n has 2n automorphisms; the plain search visits all of them.
        for n in [5usize, 8, 13] {
            let mut g = Graph::empty(n);
            for i in 0..n {
                g.set_edge(i, (i + 1) % n, true);
            }
            let c = canonical(&g, 1000).unwrap();
            assert_eq!(c.min_leaves, 2 * n as u64);
        }
        // Petersen graph: |Aut| = 120.
        let pet = Graph::from_graph6("IheA@GUAo").unwrap();
        let c = canonical(&pet, 100_000).unwrap();
        assert_eq!(c.min_leaves, 120);
    }

    #[test]
    fn distinguishes_non_isomorphic_graphs() {
        // Two 3-regular graphs on 6 vertices: K_{3,3} and the prism.
        let mut k33 = Graph::empty(6);
        for a in 0..3 {
            for b in 3..6 {
                k33.set_edge(a, b, true);
            }
        }
        let mut prism = Graph::empty(6);
        for (a, b) in [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3), (0, 3), (1, 4), (2, 5)] {
            prism.set_edge(a, b, true);
        }
        assert_ne!(canonical_g6(&k33), canonical_g6(&prism));
        assert!(isomorphism(&k33, &prism).is_none());
    }
}
