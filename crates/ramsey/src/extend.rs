//! Exact one-vertex extension of a Ramsey graph.
//!
//! Adding a vertex `x` to a `(s,t)`-graph `G` keeps it a `(s,t)`-graph exactly
//! when the neighbourhood `S` of `x` contains no `(s-1)`-clique of `G` and the
//! non-neighbourhood `V \ S` contains no independent `(t-1)`-set of `G`. With
//! one boolean per old vertex ("`x` is adjacent to `v`") this is a CNF with one
//! all-negative clause per `(s-1)`-clique and one all-positive clause per
//! independent `(t-1)`-set.
//!
//! [`ExtProblem::search`] is a plain DPLL (unit propagation + branching, no
//! learning) that enumerates every solution. When the instance is
//! unsatisfiable it can also log a RUP refutation: each closed search node
//! contributes the negation of its decision path, which is RUP with respect to
//! the clauses of its two children (or, at a leaf, with respect to the original
//! clauses, because the solver's propagation is unit propagation). The root
//! node contributes the empty clause. [`crate::drat`] checks such a log.

use crate::cnf::Cnf;
use crate::graph::{Graph, bits};

/// The one-vertex extension problem for a graph and a pair `(s,t)`.
#[derive(Clone, Debug)]
pub struct ExtProblem {
    n: usize,
    /// Vertex sets that may not all be neighbours of the new vertex.
    no_all_in: Vec<u64>,
    /// Vertex sets that may not all be non-neighbours of the new vertex.
    no_all_out: Vec<u64>,
    occ_in: Vec<Vec<u32>>,
    occ_out: Vec<Vec<u32>>,
}

/// Result of a search.
#[derive(Clone, Debug, Default)]
pub struct SearchStats {
    pub solutions: u64,
    pub nodes: u64,
    pub conflicts: u64,
}

impl ExtProblem {
    /// Problem for adding one vertex to `g` while avoiding `K_s` and independent `t`-sets.
    pub fn new(g: &Graph, s: usize, t: usize) -> ExtProblem {
        assert!(s >= 2 && t >= 2);
        let no_all_in = g.cliques_in(g.all(), s - 1);
        let no_all_out = g.complement().cliques_in(g.all(), t - 1);
        ExtProblem::from_sets(g.n(), no_all_in, no_all_out)
    }

    /// Problem from explicit forbidden sets on `n` variables.
    pub fn from_sets(n: usize, no_all_in: Vec<u64>, no_all_out: Vec<u64>) -> ExtProblem {
        let mut occ_in = vec![Vec::new(); n];
        let mut occ_out = vec![Vec::new(); n];
        for (i, &m) in no_all_in.iter().enumerate() {
            for v in bits(m) {
                occ_in[v].push(i as u32);
            }
        }
        for (i, &m) in no_all_out.iter().enumerate() {
            for v in bits(m) {
                occ_out[v].push(i as u32);
            }
        }
        ExtProblem { n, no_all_in, no_all_out, occ_in, occ_out }
    }

    pub fn n(&self) -> usize {
        self.n
    }

    pub fn forbidden_in(&self) -> &[u64] {
        &self.no_all_in
    }

    pub fn forbidden_out(&self) -> &[u64] {
        &self.no_all_out
    }

    /// DIMACS form: variable `v+1` true means "the new vertex is adjacent to `v`".
    /// Clauses: all `no_all_in` sets (negative) first, then `no_all_out` (positive),
    /// each with literals in increasing variable order.
    pub fn to_cnf(&self) -> Cnf {
        let mut clauses = Vec::with_capacity(self.no_all_in.len() + self.no_all_out.len());
        for &m in &self.no_all_in {
            clauses.push(bits(m).map(|v| -(v as i32 + 1)).collect());
        }
        for &m in &self.no_all_out {
            clauses.push(bits(m).map(|v| v as i32 + 1).collect());
        }
        Cnf { nvars: self.n as u32, clauses }
    }

    /// `true` when `nbrs` is a valid neighbourhood for the new vertex.
    pub fn is_solution(&self, nbrs: u64) -> bool {
        let all = crate::graph::full_mask(self.n);
        let out = !nbrs & all;
        self.no_all_in.iter().all(|&m| m & nbrs != m) && self.no_all_out.iter().all(|&m| m & out != m)
    }

    /// Enumerate every solution. `on_solution` receives the neighbour mask; if it
    /// returns `false` the search stops early. If `proof` is given, RUP lemmas
    /// are appended for every refuted subtree (complete only when the instance
    /// has no solution at all).
    pub fn search<F: FnMut(u64) -> bool>(
        &self,
        mut on_solution: F,
        mut proof: Option<&mut Vec<Vec<i32>>>,
    ) -> SearchStats {
        let mut st = SearchStats::default();
        let mut path: Vec<i32> = Vec::new();
        let mut stop = false;
        self.node(0, 0, &[], &mut path, &mut st, &mut on_solution, &mut proof, &mut stop);
        st
    }

    /// All solutions as neighbour masks.
    pub fn all_solutions(&self) -> Vec<u64> {
        let mut v = Vec::new();
        self.search(
            |m| {
                v.push(m);
                true
            },
            None,
        );
        v
    }

    /// Number of solutions.
    pub fn count(&self) -> u64 {
        self.search(|_| true, None).solutions
    }

    /// Unit propagation from (`inm`, `outm`) with the newly assigned literals in
    /// `queue`. Returns `None` on conflict.
    fn propagate(&self, mut inm: u64, mut outm: u64, queue: &mut Vec<(usize, bool)>) -> Option<(u64, u64)> {
        while let Some((v, val)) = queue.pop() {
            if val {
                for &ci in &self.occ_in[v] {
                    let m = self.no_all_in[ci as usize];
                    if m & outm != 0 {
                        continue;
                    }
                    let rem = m & !inm;
                    if rem == 0 {
                        return None;
                    }
                    if rem & (rem - 1) == 0 {
                        outm |= rem;
                        queue.push((rem.trailing_zeros() as usize, false));
                    }
                }
            } else {
                for &ci in &self.occ_out[v] {
                    let m = self.no_all_out[ci as usize];
                    if m & inm != 0 {
                        continue;
                    }
                    let rem = m & !outm;
                    if rem == 0 {
                        return None;
                    }
                    if rem & (rem - 1) == 0 {
                        inm |= rem;
                        queue.push((rem.trailing_zeros() as usize, true));
                    }
                }
            }
        }
        Some((inm, outm))
    }

    /// Initial propagation of unit clauses (forbidden sets of size 1) and empty ones.
    fn root_units(&self) -> Option<(u64, u64, Vec<(usize, bool)>)> {
        let mut inm = 0u64;
        let mut outm = 0u64;
        let mut q = Vec::new();
        for &m in &self.no_all_in {
            if m == 0 {
                return None;
            }
            if m & (m - 1) == 0 {
                if m & inm != 0 {
                    return None;
                }
                if outm & m == 0 {
                    outm |= m;
                    q.push((m.trailing_zeros() as usize, false));
                }
            }
        }
        for &m in &self.no_all_out {
            if m == 0 {
                return None;
            }
            if m & (m - 1) == 0 {
                if m & outm != 0 {
                    return None;
                }
                if inm & m == 0 {
                    inm |= m;
                    q.push((m.trailing_zeros() as usize, true));
                }
            }
        }
        Some((inm, outm, q))
    }

    fn pick(&self, inm: u64, outm: u64) -> usize {
        // Shortest unsatisfied clauses first; among their variables the most frequent.
        let free = crate::graph::full_mask(self.n) & !(inm | outm);
        let mut best_len = u32::MAX;
        let mut score = [0u32; 64];
        let mut scan = |m: u64, sat: u64, done: u64| {
            if m & sat != 0 {
                return;
            }
            let rem = m & !done;
            let l = rem.count_ones();
            if l < best_len {
                best_len = l;
                score = [0; 64];
            }
            if l == best_len {
                for v in bits(rem) {
                    score[v] += 1;
                }
            }
        };
        for &m in &self.no_all_in {
            scan(m, outm, inm);
        }
        for &m in &self.no_all_out {
            scan(m, inm, outm);
        }
        let mut best = free.trailing_zeros() as usize;
        let mut bs = 0;
        for v in bits(free) {
            if score[v] > bs {
                bs = score[v];
                best = v;
            }
        }
        best
    }

    /// Returns `true` when the subtree was refuted (has no solution).
    #[allow(clippy::too_many_arguments)]
    fn node<F: FnMut(u64) -> bool>(
        &self,
        inm: u64,
        outm: u64,
        newly: &[(usize, bool)],
        path: &mut Vec<i32>,
        st: &mut SearchStats,
        on_solution: &mut F,
        proof: &mut Option<&mut Vec<Vec<i32>>>,
        stop: &mut bool,
    ) -> bool {
        st.nodes += 1;
        let mut queue: Vec<(usize, bool)> = newly.to_vec();
        let (inm, outm) = if path.is_empty() && newly.is_empty() {
            match self.root_units() {
                None => {
                    st.conflicts += 1;
                    if let Some(p) = proof.as_deref_mut() {
                        p.push(Vec::new());
                    }
                    return true;
                }
                Some((i, o, q)) => {
                    queue = q;
                    match self.propagate(i, o, &mut queue) {
                        Some(x) => x,
                        None => {
                            st.conflicts += 1;
                            if let Some(p) = proof.as_deref_mut() {
                                p.push(Vec::new());
                            }
                            return true;
                        }
                    }
                }
            }
        } else {
            match self.propagate(inm, outm, &mut queue) {
                Some(x) => x,
                None => {
                    st.conflicts += 1;
                    if let Some(p) = proof.as_deref_mut() {
                        p.push(path.iter().map(|&l| -l).collect());
                    }
                    return true;
                }
            }
        };
        let all = crate::graph::full_mask(self.n);
        if (inm | outm) == all {
            st.solutions += 1;
            if !on_solution(inm) {
                *stop = true;
            }
            return false;
        }
        let v = self.pick(inm, outm);
        let lit = v as i32 + 1;
        path.push(lit);
        let r1 = self.node(inm | (1 << v), outm, &[(v, true)], path, st, on_solution, proof, stop);
        path.pop();
        if *stop {
            return false;
        }
        path.push(-lit);
        let r2 = self.node(inm, outm | (1 << v), &[(v, false)], path, st, on_solution, proof, stop);
        path.pop();
        if r1 && r2 {
            if let Some(p) = proof.as_deref_mut() {
                p.push(path.iter().map(|&l| -l).collect());
            }
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drat;

    fn brute(p: &ExtProblem) -> Vec<u64> {
        (0..(1u64 << p.n())).filter(|&m| p.is_solution(m)).collect()
    }

    fn xorshift(x: &mut u64) -> u64 {
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        *x
    }

    #[test]
    fn enumeration_matches_brute_force_on_random_graphs() {
        let mut x = 12345u64;
        for trial in 0..300 {
            let n = 4 + (trial % 11);
            let mut g = Graph::empty(n);
            for i in 0..n {
                for j in i + 1..n {
                    g.set_edge(i, j, xorshift(&mut x) & 1 == 1);
                }
            }
            for (s, t) in [(3, 3), (3, 4), (4, 4), (3, 5)] {
                let p = ExtProblem::new(&g, s, t);
                let mut got = p.all_solutions();
                got.sort();
                assert_eq!(got, brute(&p), "n={n} s={s} t={t} g={}", g.to_graph6());
                for &m in &got {
                    if g.is_ramsey(s, t) {
                        assert!(g.extend(m).is_ramsey(s, t));
                    }
                }
            }
        }
    }

    #[test]
    fn refutations_check_with_the_drat_checker() {
        // C5 is the unique (3,3,5)-graph; it has no one-vertex extension.
        let c5 = Graph::from_graph6("Dhc").unwrap();
        let p = ExtProblem::new(&c5, 3, 3);
        let mut proof = Vec::new();
        let st = p.search(|_| true, Some(&mut proof));
        assert_eq!(st.solutions, 0);
        assert_eq!(proof.last().unwrap(), &Vec::<i32>::new());
        let cnf = p.to_cnf();
        let steps: Vec<drat::Step> = proof.into_iter().map(drat::Step::Add).collect();
        assert!(drat::check(&cnf, &steps).is_ok());

        // Random unsatisfiable instances.
        let mut x = 777u64;
        let mut checked = 0;
        for _ in 0..400 {
            let n = 6 + (xorshift(&mut x) % 9) as usize;
            let mut g = Graph::empty(n);
            for i in 0..n {
                for j in i + 1..n {
                    g.set_edge(i, j, xorshift(&mut x) & 1 == 1);
                }
            }
            let p = ExtProblem::new(&g, 3, 4);
            let mut proof = Vec::new();
            let st = p.search(|_| true, Some(&mut proof));
            if st.solutions == 0 {
                let steps: Vec<drat::Step> = proof.iter().cloned().map(drat::Step::Add).collect();
                assert!(drat::check(&p.to_cnf(), &steps).is_ok());
                // Dropping the final empty clause must make the check fail.
                let short: Vec<drat::Step> = steps[..steps.len() - 1].to_vec();
                assert!(drat::check(&p.to_cnf(), &short).is_err());
                checked += 1;
            }
        }
        assert!(checked > 20, "only {checked} unsatisfiable instances");
    }
}
