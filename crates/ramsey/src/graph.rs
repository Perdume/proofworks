//! Simple graphs on at most 64 vertices, stored as one `u64` neighbour mask per vertex.
//!
//! A two-colouring of the edges of `K_n` is the same thing as a graph on `n`
//! vertices (red = edge, blue = non-edge), so "no monochromatic `K_s`/`K_t`"
//! is "no clique of size `s` and no independent set of size `t`".

use std::fmt;

/// Largest supported order.
pub const MAX_N: usize = 64;

/// Mask with the low `n` bits set.
#[inline]
pub fn full_mask(n: usize) -> u64 {
    if n >= 64 { u64::MAX } else { (1u64 << n) - 1 }
}

/// Undirected simple graph, `n <= 64`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Graph {
    n: usize,
    adj: Vec<u64>,
}

/// Error from [`Graph::from_graph6`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Graph6Error {
    Empty,
    TooLarge(usize),
    BadByte(u8),
    WrongLength { expected: usize, got: usize },
    NonZeroPadding,
}

impl fmt::Display for Graph6Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Graph6Error::Empty => write!(f, "empty graph6 line"),
            Graph6Error::TooLarge(n) => write!(f, "order {n} is larger than {MAX_N}"),
            Graph6Error::BadByte(b) => write!(f, "byte 0x{b:02x} is outside the graph6 range 63..=126"),
            Graph6Error::WrongLength { expected, got } => {
                write!(f, "graph6 body has {got} bytes, expected {expected}")
            }
            Graph6Error::NonZeroPadding => write!(f, "graph6 padding bits are not zero"),
        }
    }
}

impl std::error::Error for Graph6Error {}

impl fmt::Debug for Graph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Graph({})", self.to_graph6())
    }
}

impl Graph {
    /// Edgeless graph on `n` vertices.
    pub fn empty(n: usize) -> Graph {
        assert!(n <= MAX_N, "order {n} > {MAX_N}");
        Graph { n, adj: vec![0; n] }
    }

    /// Order (number of vertices).
    #[inline]
    pub fn n(&self) -> usize {
        self.n
    }

    /// Neighbour mask of `v`.
    #[inline]
    pub fn nbrs(&self, v: usize) -> u64 {
        self.adj[v]
    }

    /// All neighbour masks.
    #[inline]
    pub fn adj(&self) -> &[u64] {
        &self.adj
    }

    /// Mask of all vertices.
    #[inline]
    pub fn all(&self) -> u64 {
        full_mask(self.n)
    }

    #[inline]
    pub fn has_edge(&self, u: usize, v: usize) -> bool {
        (self.adj[u] >> v) & 1 == 1
    }

    pub fn set_edge(&mut self, u: usize, v: usize, on: bool) {
        assert!(u != v && u < self.n && v < self.n);
        if on {
            self.adj[u] |= 1 << v;
            self.adj[v] |= 1 << u;
        } else {
            self.adj[u] &= !(1 << v);
            self.adj[v] &= !(1 << u);
        }
    }

    pub fn degree(&self, v: usize) -> u32 {
        self.adj[v].count_ones()
    }

    pub fn edge_count(&self) -> usize {
        self.adj.iter().map(|m| m.count_ones() as usize).sum::<usize>() / 2
    }

    /// Complement graph (swap the two colours).
    pub fn complement(&self) -> Graph {
        let all = self.all();
        let adj = (0..self.n).map(|v| !self.adj[v] & all & !(1u64 << v)).collect();
        Graph { n: self.n, adj }
    }

    /// Induced subgraph on the vertices of `keep`, renumbered in increasing order.
    pub fn induced(&self, keep: u64) -> Graph {
        let verts: Vec<usize> = bits(keep & self.all()).collect();
        let mut g = Graph::empty(verts.len());
        for (i, &u) in verts.iter().enumerate() {
            for (j, &v) in verts.iter().enumerate().skip(i + 1) {
                if self.has_edge(u, v) {
                    g.set_edge(i, j, true);
                }
            }
        }
        g
    }

    /// Graph with vertex `v` of `self` renamed `perm[v]`.
    pub fn relabel(&self, perm: &[usize]) -> Graph {
        assert_eq!(perm.len(), self.n);
        let mut g = Graph::empty(self.n);
        for u in 0..self.n {
            for v in bits(self.adj[u]) {
                if u < v {
                    g.set_edge(perm[u], perm[v], true);
                }
            }
        }
        g
    }

    /// Add a new vertex `n` adjacent to the vertices of `nbrs`.
    pub fn extend(&self, nbrs: u64) -> Graph {
        assert!(self.n < MAX_N);
        assert_eq!(nbrs & !self.all(), 0);
        let mut g = self.clone();
        g.n += 1;
        g.adj.push(nbrs);
        for v in bits(nbrs) {
            g.adj[v] |= 1 << self.n;
        }
        g
    }

    /// Parse one graph6 line (no `>>graph6<<` header, trailing whitespace ignored).
    pub fn from_graph6(line: &str) -> Result<Graph, Graph6Error> {
        let b = line.trim_end().as_bytes();
        if b.is_empty() {
            return Err(Graph6Error::Empty);
        }
        for &c in b {
            if !(63..=126).contains(&c) {
                return Err(Graph6Error::BadByte(c));
            }
        }
        let (n, body) = if b[0] != 126 {
            ((b[0] - 63) as usize, &b[1..])
        } else if b.len() >= 4 && b[1] != 126 {
            let n = (((b[1] - 63) as usize) << 12) | (((b[2] - 63) as usize) << 6) | ((b[3] - 63) as usize);
            (n, &b[4..])
        } else {
            return Err(Graph6Error::TooLarge(usize::MAX));
        };
        if n > MAX_N {
            return Err(Graph6Error::TooLarge(n));
        }
        let nbits = n * n.saturating_sub(1) / 2;
        let expected = nbits.div_ceil(6);
        if body.len() != expected {
            return Err(Graph6Error::WrongLength { expected, got: body.len() });
        }
        let mut g = Graph::empty(n);
        let mut k = 0usize;
        for j in 1..n {
            for i in 0..j {
                let byte = body[k / 6] - 63;
                if (byte >> (5 - k % 6)) & 1 == 1 {
                    g.set_edge(i, j, true);
                }
                k += 1;
            }
        }
        while k < expected * 6 {
            let byte = body[k / 6] - 63;
            if (byte >> (5 - k % 6)) & 1 == 1 {
                return Err(Graph6Error::NonZeroPadding);
            }
            k += 1;
        }
        Ok(g)
    }

    /// graph6 encoding (orders up to 62 use the one-byte header).
    pub fn to_graph6(&self) -> String {
        let n = self.n;
        let mut out = Vec::new();
        if n <= 62 {
            out.push(n as u8 + 63);
        } else {
            out.extend_from_slice(&[126, ((n >> 12) & 63) as u8 + 63, ((n >> 6) & 63) as u8 + 63, (n & 63) as u8 + 63]);
        }
        let mut cur = 0u8;
        let mut k = 0usize;
        for j in 1..n {
            for i in 0..j {
                cur = (cur << 1) | self.has_edge(i, j) as u8;
                k += 1;
                if k % 6 == 0 {
                    out.push(cur + 63);
                    cur = 0;
                }
            }
        }
        if k % 6 != 0 {
            cur <<= 6 - k % 6;
            out.push(cur + 63);
        }
        String::from_utf8(out).expect("graph6 is ASCII")
    }

    /// Some clique of size `k` inside `cand`, as a vertex mask.
    pub fn find_clique_in(&self, cand: u64, k: usize) -> Option<u64> {
        find_clique(&self.adj, cand, k)
    }

    /// Some clique of size `k`.
    pub fn find_clique(&self, k: usize) -> Option<u64> {
        find_clique(&self.adj, self.all(), k)
    }

    /// Some independent set of size `k`.
    pub fn find_independent(&self, k: usize) -> Option<u64> {
        self.complement().find_clique(k)
    }

    /// Number of `k`-cliques inside `cand`.
    pub fn count_cliques_in(&self, cand: u64, k: usize) -> u64 {
        count_cliques(&self.adj, cand, k)
    }

    /// All `k`-cliques inside `cand`, as vertex masks (in lexicographic order of
    /// their sorted vertex lists).
    pub fn cliques_in(&self, cand: u64, k: usize) -> Vec<u64> {
        let mut out = Vec::new();
        list_cliques(&self.adj, cand, k, 0, &mut out);
        out
    }

    /// `true` when the graph has no `K_s` and no independent `t`-set,
    /// i.e. it is a Ramsey `(s,t,n)`-graph.
    pub fn is_ramsey(&self, s: usize, t: usize) -> bool {
        self.find_clique(s).is_none() && self.find_independent(t).is_none()
    }
}

/// Iterate over the set bits of a mask, lowest first.
#[inline]
pub fn bits(mut m: u64) -> impl Iterator<Item = usize> {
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

fn find_clique(adj: &[u64], mut cand: u64, k: usize) -> Option<u64> {
    if k == 0 {
        return Some(0);
    }
    if (cand.count_ones() as usize) < k {
        return None;
    }
    while cand != 0 {
        let v = cand.trailing_zeros() as usize;
        cand &= cand - 1;
        let sub = cand & adj[v];
        if sub.count_ones() as usize + 1 >= k {
            if let Some(c) = find_clique(adj, sub, k - 1) {
                return Some(c | (1 << v));
            }
        }
        if (cand.count_ones() as usize) < k {
            break;
        }
    }
    None
}

fn count_cliques(adj: &[u64], mut cand: u64, k: usize) -> u64 {
    match k {
        0 => 1,
        1 => cand.count_ones() as u64,
        2 => {
            let mut c = 0u64;
            while cand != 0 {
                let v = cand.trailing_zeros() as usize;
                cand &= cand - 1;
                c += (cand & adj[v]).count_ones() as u64;
            }
            c
        }
        _ => {
            let mut c = 0u64;
            while cand != 0 {
                let v = cand.trailing_zeros() as usize;
                cand &= cand - 1;
                let sub = cand & adj[v];
                if sub.count_ones() as usize + 1 >= k {
                    c += count_cliques(adj, sub, k - 1);
                }
            }
            c
        }
    }
}

fn list_cliques(adj: &[u64], mut cand: u64, k: usize, acc: u64, out: &mut Vec<u64>) {
    if k == 0 {
        out.push(acc);
        return;
    }
    while cand != 0 {
        let v = cand.trailing_zeros() as usize;
        cand &= cand - 1;
        let sub = cand & adj[v];
        if sub.count_ones() as usize + 1 >= k {
            list_cliques(adj, sub, k - 1, acc | (1 << v), out);
        }
    }
}

/// Parse every non-empty line of a graph6 file.
pub fn parse_graph6_lines(text: &str) -> Result<Vec<Graph>, (usize, Graph6Error)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(">>graph6<<") && line.len() == 10 {
            continue;
        }
        let line = line.strip_prefix(">>graph6<<").unwrap_or(line);
        out.push(Graph::from_graph6(line).map_err(|e| (i + 1, e))?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle(n: usize) -> Graph {
        let mut g = Graph::empty(n);
        for i in 0..n {
            g.set_edge(i, (i + 1) % n, true);
        }
        g
    }

    #[test]
    fn graph6_roundtrip_known_strings() {
        // C5 is "Dhc" in nauty's documentation; K4 is "C~".
        assert_eq!(cycle(5).to_graph6(), "Dhc");
        let mut k4 = Graph::empty(4);
        for i in 0..4 {
            for j in i + 1..4 {
                k4.set_edge(i, j, true);
            }
        }
        assert_eq!(k4.to_graph6(), "C~");
        assert_eq!(Graph::from_graph6("Dhc").unwrap(), cycle(5));
        assert_eq!(Graph::from_graph6("C~").unwrap(), k4);
    }

    #[test]
    fn graph6_rejects_bad_input() {
        assert_eq!(Graph::from_graph6(""), Err(Graph6Error::Empty));
        assert!(matches!(Graph::from_graph6("Dh"), Err(Graph6Error::WrongLength { .. })));
        assert!(matches!(Graph::from_graph6("Dhd"), Err(Graph6Error::NonZeroPadding)));
        assert!(matches!(Graph::from_graph6("D h"), Err(Graph6Error::BadByte(b' '))));
    }

    #[test]
    fn c5_is_the_ramsey_3_3_graph() {
        let c5 = cycle(5);
        assert!(c5.is_ramsey(3, 3));
        assert!(!cycle(6).is_ramsey(3, 3));
        assert_eq!(c5.complement().edge_count(), 5);
    }

    #[test]
    fn clique_counts_match_binomials() {
        let mut k7 = Graph::empty(7);
        for i in 0..7 {
            for j in i + 1..7 {
                k7.set_edge(i, j, true);
            }
        }
        let binom = [1u64, 7, 21, 35, 35, 21, 7, 1];
        for (k, &b) in binom.iter().enumerate() {
            assert_eq!(k7.count_cliques_in(k7.all(), k), b);
            assert_eq!(k7.cliques_in(k7.all(), k).len() as u64, b);
        }
        assert!(k7.find_clique(7).is_some());
        assert!(k7.find_clique(8).is_none());
    }

    #[test]
    fn random_graphs_roundtrip_and_clique_agree() {
        let mut x = 0x9e3779b97f4a7c15u64;
        for n in [1usize, 2, 7, 13, 42, 62, 63, 64] {
            let mut g = Graph::empty(n);
            for i in 0..n {
                for j in i + 1..n {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    g.set_edge(i, j, x & 1 == 1);
                }
            }
            assert_eq!(Graph::from_graph6(&g.to_graph6()).unwrap(), g);
            // Brute-force triangle count against the bitset counter.
            if n <= 42 {
                let mut tri = 0u64;
                for a in 0..n {
                    for b in a + 1..n {
                        for c in b + 1..n {
                            if g.has_edge(a, b) && g.has_edge(a, c) && g.has_edge(b, c) {
                                tri += 1;
                            }
                        }
                    }
                }
                assert_eq!(g.count_cliques_in(g.all(), 3), tri);
            }
        }
    }
}
