//! CNF formulas, DIMACS text, and the symmetric Ramsey encoding.
//!
//! # Symmetric encoding
//!
//! Let `sigma` be a permutation of `{0..n-1}` made of `k` cycles of prime
//! length `p` and `f = n - k p` fixed points. Up to relabelling it is the
//! *standard* permutation: cycle `i` is `i p .. i p + p - 1` with
//! `i p + a -> i p + (a + 1 mod p)`, and the fixed points are `k p .. n - 1`.
//! A graph has `sigma` as an automorphism exactly when its edge set is a union
//! of `sigma`-orbits of vertex pairs, so it is described by one boolean per
//! pair-orbit:
//!
//! * inside cycle `i`: the pair `{ip+a, ip+b}` belongs to the orbit given by `min(d, p-d)` with `d = b-a mod p`;
//! * between cycles `i < j`: `{ip+a, jp+b}` belongs to the orbit given by `b-a mod p`;
//! * cycle `i` and fixed point `x`: one orbit per `(i, x)`;
//! * two fixed points: one orbit per pair.
//!
//! [`ramsey_symmetric`] numbers the pair-orbits `1, 2, ...` in order of first
//! appearance when the pairs `(u, v)`, `u < v`, are scanned in lexicographic
//! order, and emits for every `s`-subset the clause "some pair is not an edge"
//! and for every `t`-subset "some pair is an edge" (duplicate literals and
//! duplicate clauses removed, clauses sorted). The formula is satisfiable iff
//! some `(s,t,n)`-graph has an automorphism with this cycle type. With `p = 1`
//! (and `k = 0`) it is the plain Ramsey formula with one variable per edge.

use std::collections::BTreeSet;
use std::fmt::Write as _;

/// A CNF formula in DIMACS conventions (variables `1..=nvars`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cnf {
    pub nvars: u32,
    pub clauses: Vec<Vec<i32>>,
}

/// Error from [`Cnf::parse_dimacs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimacsError(pub String);

impl std::fmt::Display for DimacsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DIMACS: {}", self.0)
    }
}

impl std::error::Error for DimacsError {}

impl Cnf {
    /// DIMACS text with a `p cnf` header.
    pub fn to_dimacs(&self) -> String {
        let mut s = String::with_capacity(self.clauses.len() * 24);
        let _ = writeln!(s, "p cnf {} {}", self.nvars, self.clauses.len());
        for c in &self.clauses {
            for l in c {
                let _ = write!(s, "{l} ");
            }
            s.push_str("0\n");
        }
        s
    }

    /// Parse DIMACS CNF. Comment lines (`c ...`) are skipped; the header is
    /// required and its clause count must match.
    pub fn parse_dimacs(text: &str) -> Result<Cnf, DimacsError> {
        let mut nvars: Option<u32> = None;
        let mut nclauses = 0usize;
        let mut clauses = Vec::new();
        let mut cur = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('c') || line.starts_with('%') {
                continue;
            }
            if let Some(rest) = line.strip_prefix('p') {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() != 3 || parts[0] != "cnf" {
                    return Err(DimacsError(format!("bad header {line:?}")));
                }
                nvars = Some(parts[1].parse().map_err(|_| DimacsError("bad variable count".into()))?);
                nclauses = parts[2].parse().map_err(|_| DimacsError("bad clause count".into()))?;
                continue;
            }
            let nv = nvars.ok_or_else(|| DimacsError("clause before header".into()))?;
            for tok in line.split_whitespace() {
                let l: i32 = tok.parse().map_err(|_| DimacsError(format!("bad literal {tok:?}")))?;
                if l == 0 {
                    clauses.push(std::mem::take(&mut cur));
                } else {
                    if l.unsigned_abs() > nv {
                        return Err(DimacsError(format!("literal {l} exceeds {nv} variables")));
                    }
                    cur.push(l);
                }
            }
        }
        if !cur.is_empty() {
            return Err(DimacsError("last clause is not terminated by 0".into()));
        }
        let nvars = nvars.ok_or_else(|| DimacsError("missing header".into()))?;
        if clauses.len() != nclauses {
            return Err(DimacsError(format!("header says {nclauses} clauses, found {}", clauses.len())));
        }
        Ok(Cnf { nvars, clauses })
    }

    /// Evaluate under a full assignment (`assign[v]` for variable `v`, index 0 unused).
    pub fn satisfied_by(&self, assign: &[bool]) -> bool {
        self.clauses.iter().all(|c| c.iter().any(|&l| assign[l.unsigned_abs() as usize] == (l > 0)))
    }
}

/// Cycle type of the prescribed automorphism.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CycleType {
    /// Order of the graph.
    pub n: usize,
    /// Cycle length (a prime, or 1 for "no symmetry").
    pub p: usize,
    /// Number of `p`-cycles; the other `n - k p` vertices are fixed.
    pub k: usize,
}

impl CycleType {
    pub fn fixed(&self) -> usize {
        self.n - self.k * self.p
    }
}

/// The symmetric Ramsey formula and its pair-orbit numbering.
#[derive(Clone, Debug)]
pub struct SymCnf {
    pub cnf: Cnf,
    /// `edge_var[u][v]` (u != v): variable of the pair `{u, v}`.
    pub edge_var: Vec<Vec<u32>>,
    /// Number of pair-orbit variables (auxiliary variables, if any, come after).
    pub orbit_vars: u32,
}

/// Pair-orbit numbering for a cycle type (see the module documentation).
pub fn orbit_numbering(ct: CycleType) -> (Vec<Vec<u32>>, u32) {
    let CycleType { n, p, k } = ct;
    assert!(p >= 1 && k * p <= n, "bad cycle type {ct:?}");
    assert!(p == 1 || is_prime(p), "cycle length {p} is not prime");
    let moved = k * p;
    let mut ids: std::collections::HashMap<(u8, usize, usize, usize), u32> = std::collections::HashMap::new();
    let mut ev = vec![vec![0u32; n]; n];
    let mut next = 0u32;
    for u in 0..n {
        for v in u + 1..n {
            let key = if p == 1 {
                (3, u, v, 0)
            } else if v < moved {
                let (i, a) = (u / p, u % p);
                let (j, b) = (v / p, v % p);
                if i == j {
                    let d = (b + p - a) % p;
                    (0, i, d.min(p - d), 0)
                } else {
                    (1, i, j, (b + p - a) % p)
                }
            } else if u < moved {
                (2, u / p, v, 0)
            } else {
                (3, u, v, 0)
            };
            let id = *ids.entry(key).or_insert_with(|| {
                next += 1;
                next
            });
            ev[u][v] = id;
            ev[v][u] = id;
        }
    }
    (ev, next)
}

/// The symmetric `(s,t,n)` Ramsey formula for a cycle type (no auxiliary variables).
pub fn ramsey_symmetric(ct: CycleType, s: usize, t: usize) -> SymCnf {
    let (ev, nv) = orbit_numbering(ct);
    let n = ct.n;
    let mut set: BTreeSet<Vec<i32>> = BTreeSet::new();
    for (size, sign) in [(s, -1i32), (t, 1i32)] {
        if size > n {
            continue;
        }
        for_each_combination(n, size, |idx| {
            let mut c: Vec<i32> = Vec::with_capacity(size * (size - 1) / 2);
            for a in 0..size {
                for b in a + 1..size {
                    c.push(sign * ev[idx[a]][idx[b]] as i32);
                }
            }
            c.sort_unstable_by_key(|l| l.unsigned_abs());
            c.dedup();
            set.insert(c);
        });
    }
    let clauses: Vec<Vec<i32>> = set.into_iter().collect();
    SymCnf { cnf: Cnf { nvars: nv, clauses }, edge_var: ev, orbit_vars: nv }
}

/// Call `f` with every `k`-subset of `0..n` (sorted, lexicographic order).
pub fn for_each_combination<F: FnMut(&[usize])>(n: usize, k: usize, mut f: F) {
    if k > n {
        return;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        f(&idx);
        let mut i = k;
        while i > 0 && idx[i - 1] == i - 1 + n - k {
            i -= 1;
        }
        if i == 0 {
            return;
        }
        idx[i - 1] += 1;
        for j in i..k {
            idx[j] = idx[j - 1] + 1;
        }
    }
}

/// Append Sinz's sequential-counter encoding of `sum(lits) <= k` to `cnf`,
/// allocating fresh variables after `cnf.nvars`. Literals may repeat; each
/// occurrence counts once.
pub fn at_most(cnf: &mut Cnf, lits: &[i32], k: usize) {
    let m = lits.len();
    if k >= m {
        return;
    }
    if k == 0 {
        for &x in lits {
            cnf.clauses.push(vec![-x]);
        }
        return;
    }
    // s[i][j-1] means "at least j of lits[0..=i] are true" (only the implied direction).
    let base = cnf.nvars as i32;
    let s = |i: usize, j: usize| base + (i * k + (j - 1)) as i32 + 1;
    cnf.nvars += (m * k) as u32;
    for i in 0..m {
        let x = lits[i];
        cnf.clauses.push(vec![-x, s(i, 1)]);
        if i > 0 {
            for j in 1..=k {
                cnf.clauses.push(vec![-s(i - 1, j), s(i, j)]);
            }
            for j in 2..=k {
                cnf.clauses.push(vec![-x, -s(i - 1, j - 1), s(i, j)]);
            }
            cnf.clauses.push(vec![-x, -s(i - 1, k)]);
        }
    }
}

/// Add "every vertex has degree in `lo..=hi`" for one representative per
/// vertex orbit (cycle starts and fixed points). Sound for `(5,5,43)` with
/// `lo = 18, hi = 24` because `R(4,5) = 25`.
pub fn add_degree_bounds(sym: &mut SymCnf, ct: CycleType, lo: usize, hi: usize) {
    let n = ct.n;
    let reps: Vec<usize> = (0..ct.k).map(|i| i * ct.p).chain(ct.k * ct.p..n).collect();
    for r in reps {
        let lits: Vec<i32> = (0..n).filter(|&w| w != r).map(|w| sym.edge_var[r][w] as i32).collect();
        at_most(&mut sym.cnf, &lits, hi);
        let neg: Vec<i32> = lits.iter().map(|&l| -l).collect();
        at_most(&mut sym.cnf, &neg, n - 1 - lo);
    }
}

/// Append clauses forcing `x >=_lex y` (equal-length literal vectors), with
/// fresh "equal so far" variables `e_1 .. e_{m-1}`. Every assignment with
/// `x >=_lex y` extends to a model (set `e_i` = "x and y agree before i").
pub fn lex_geq(cnf: &mut Cnf, x: &[i32], y: &[i32]) {
    assert_eq!(x.len(), y.len());
    let m = x.len();
    if m == 0 {
        return;
    }
    let base = cnf.nvars as i32;
    cnf.nvars += (m - 1) as u32;
    let e = |i: usize| base + i as i32; // e(i) for i in 1..m
    for i in 0..m {
        let mut c = vec![x[i], -y[i]];
        if i > 0 {
            c.push(-e(i));
        }
        cnf.clauses.push(c);
        if i + 1 < m {
            let mut a = vec![-x[i], -y[i], e(i + 1)];
            let mut b = vec![x[i], y[i], e(i + 1)];
            if i > 0 {
                a.push(-e(i));
                b.push(-e(i));
            }
            cnf.clauses.push(a);
            cnf.clauses.push(b);
        }
    }
}

/// Symmetry breaking that keeps at least one graph of every isomorphism class
/// of `sigma`-invariant graphs:
///
/// 1. *Cycle rotations.* Rotating cycle `j` (`jp+b -> jp+b+r`) commutes with
///    `sigma` and rotates the vector `X_j = (B[0][j][d])_{d in Z_p}` of
///    edges between cycle 0 and cycle `j`, leaving every `X_{j'}`, `j' != j`,
///    alone. So each `X_j` (`j = 1..k-1`) may be assumed lexicographically
///    `>=` all its rotations.
/// 2. *Fixed points.* Permuting fixed points commutes with `sigma`, changes no
///    `X_j`, and permutes the vectors `Y_x = (C[i][x])_{i < k}` of edges between
///    fixed point `x` and the cycles. So the `Y_x` may be assumed
///    lexicographically non-decreasing in `x`.
///
/// Clause order: all rotation constraints (`j` ascending, `r = 1..p-1`), then
/// the fixed-point constraints (`x` ascending), each from [`lex_geq`].
pub fn add_symmetry_breaking(sym: &mut SymCnf, ct: CycleType) {
    let CycleType { n, p, k } = ct;
    if p >= 2 {
        for j in 1..k {
            let x: Vec<i32> = (0..p).map(|d| sym.edge_var[0][j * p + d] as i32).collect();
            for r in 1..p {
                let y: Vec<i32> = (0..p).map(|d| x[(d + r) % p]).collect();
                lex_geq(&mut sym.cnf, &x, &y);
            }
        }
    }
    if k >= 1 {
        for f in k * p..n.saturating_sub(1) {
            let ya: Vec<i32> = (0..k).map(|i| sym.edge_var[i * p][f] as i32).collect();
            let yb: Vec<i32> = (0..k).map(|i| sym.edge_var[i * p][f + 1] as i32).collect();
            lex_geq(&mut sym.cnf, &yb, &ya);
        }
    }
}

/// [`add_symmetry_breaking`] plus *cycle sorting*: permuting whole cycles
/// commutes with `sigma`, so the cycles may first be put in lexicographically
/// non-decreasing order of their internal vectors `W_i = (W[i][d])_{d=1..p/2}`;
/// the rotations of step 1 and the fixed-point sorting of step 2 change no `W_i`,
/// so all three normal forms can be reached one after the other. Clause order:
/// the clauses of [`add_symmetry_breaking`], then `W_{i+1} >=_lex W_i` for `i` ascending.
pub fn add_symmetry_breaking_v2(sym: &mut SymCnf, ct: CycleType) {
    add_symmetry_breaking(sym, ct);
    let CycleType { p, k, .. } = ct;
    if p >= 2 {
        let half = p / 2;
        for i in 0..k.saturating_sub(1) {
            let wa: Vec<i32> = (1..=half).map(|d| sym.edge_var[i * p][i * p + d] as i32).collect();
            let wb: Vec<i32> = (1..=half).map(|d| sym.edge_var[(i + 1) * p][(i + 1) * p + d] as i32).collect();
            lex_geq(&mut sym.cnf, &wb, &wa);
        }
    }
}

/// [`add_symmetry_breaking_v2`] plus a finer order on cycles `1..k`: cycle 0 is
/// already one with the smallest `W_i`, and the cycles after it may be sorted by
/// `V_j = W_j ++ X_j` (internal vector, then the rotation-normalised edges to
/// cycle 0). Reaching all normal forms in turn: pick cycle 0 among the cycles
/// with the smallest `W`; rotate every other cycle to make its `X_j` lex-max
/// (no `W` changes); sort cycles `1..k` by `V_j` (each `X_j` moves with its
/// cycle and stays lex-max, and `W_1 >= W_0` because `W_0` is smallest); sort
/// the fixed points (no `W` or `X` changes). `V_{j+1} >= V_j` implies the
/// `W` order of v2 for `j >= 1`, so v2's clauses stay valid. Clause order: the
/// clauses of [`add_symmetry_breaking_v2`], then `V_{j+1} >=_lex V_j` for
/// `j = 1..k-2` ascending.
pub fn add_symmetry_breaking_v3(sym: &mut SymCnf, ct: CycleType) {
    add_symmetry_breaking_v2(sym, ct);
    let CycleType { p, k, .. } = ct;
    if p >= 2 {
        let half = p / 2;
        let v = |sym: &SymCnf, j: usize| -> Vec<i32> {
            let mut out: Vec<i32> = (1..=half).map(|d| sym.edge_var[j * p][j * p + d] as i32).collect();
            out.extend((0..p).map(|d| sym.edge_var[0][j * p + d] as i32));
            out
        };
        for j in 1..k.saturating_sub(1) {
            let (va, vb) = (v(sym, j), v(sym, j + 1));
            lex_geq(&mut sym.cnf, &vb, &va);
        }
    }
}

pub fn is_prime(p: usize) -> bool {
    p >= 2 && (2..p).take_while(|d| d * d <= p).all(|d| p % d != 0)
}

/// Every cycle type `(p prime, k >= 1)` of a nontrivial automorphism of prime
/// order on `n` vertices, by decreasing `p` then decreasing `k`.
pub fn prime_cycle_types(n: usize) -> Vec<CycleType> {
    let mut v = Vec::new();
    for p in (2..=n).rev().filter(|&p| is_prime(p)) {
        for k in (1..=n / p).rev() {
            v.push(CycleType { n, p, k });
        }
    }
    v
}

/// Decode a model of the orbit variables into a graph.
pub fn decode(sym: &SymCnf, model: &[bool]) -> crate::graph::Graph {
    let n = sym.edge_var.len();
    let mut g = crate::graph::Graph::empty(n);
    for u in 0..n {
        for v in u + 1..n {
            if model[sym.edge_var[u][v] as usize] {
                g.set_edge(u, v, true);
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimacs_roundtrip() {
        let c = Cnf { nvars: 3, clauses: vec![vec![1, -2], vec![], vec![3, 2, -1]] };
        assert_eq!(Cnf::parse_dimacs(&c.to_dimacs()).unwrap(), c);
        assert!(Cnf::parse_dimacs("p cnf 2 1\n1 3 0\n").is_err());
        assert!(Cnf::parse_dimacs("p cnf 2 2\n1 2 0\n").is_err());
        assert!(Cnf::parse_dimacs("p cnf 2 1\n1 2\n").is_err());
    }

    #[test]
    fn orbit_counts() {
        // Number of pair-orbits = k(p-1)/2 + C(k,2) p + k f + C(f,2) for odd p.
        for (n, p, k) in [(43usize, 7usize, 6usize), (43, 13, 3), (43, 43, 1), (17, 5, 3), (10, 1, 0)] {
            let f = n - k * p;
            let (_, nv) = orbit_numbering(CycleType { n, p, k });
            let expect = if p == 1 {
                n * (n - 1) / 2
            } else {
                k * (p - 1) / 2 + k * (k - 1) / 2 * p + k * f + f * (f.saturating_sub(1)) / 2
            };
            assert_eq!(nv as usize, expect, "n={n} p={p} k={k}");
        }
        // p = 2: inside a 2-cycle there is one orbit, between cycles 2 each.
        let (_, nv) = orbit_numbering(CycleType { n: 7, p: 2, k: 3 });
        assert_eq!(nv, 3 + 3 * 2 + 3 + 0);
    }

    #[test]
    fn orbits_are_sigma_invariant() {
        for (n, p, k) in [(43usize, 7usize, 5usize), (20, 3, 6), (11, 2, 5), (23, 11, 2)] {
            let (ev, _) = orbit_numbering(CycleType { n, p, k });
            let sigma = |v: usize| if v < k * p { (v / p) * p + (v % p + 1) % p } else { v };
            for u in 0..n {
                for v in 0..n {
                    if u != v {
                        assert_eq!(ev[u][v], ev[sigma(u)][sigma(v)]);
                    }
                }
            }
        }
    }

    /// Tiny DPLL for tests (no learning).
    fn brute_sat(cnf: &Cnf) -> bool {
        fn go(cl: &[Vec<i32>], a: &mut Vec<i8>) -> bool {
            // unit propagation
            let mut trail = Vec::new();
            loop {
                let mut changed = false;
                for c in cl {
                    let mut unassigned = None;
                    let mut nun = 0;
                    let mut sat = false;
                    for &l in c {
                        let v = a[l.unsigned_abs() as usize];
                        let lv = if l > 0 { v } else { -v };
                        if lv == 1 {
                            sat = true;
                            break;
                        }
                        if lv == 0 {
                            nun += 1;
                            unassigned = Some(l);
                        }
                    }
                    if sat {
                        continue;
                    }
                    if nun == 0 {
                        for v in trail {
                            a[v] = 0;
                        }
                        return false;
                    }
                    if nun == 1 {
                        let l = unassigned.unwrap();
                        a[l.unsigned_abs() as usize] = if l > 0 { 1 } else { -1 };
                        trail.push(l.unsigned_abs() as usize);
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            let free = (1..a.len()).find(|&v| a[v] == 0);
            let r = match free {
                None => true,
                Some(v) => {
                    a[v] = 1;
                    let r1 = go(cl, a);
                    if !r1 {
                        a[v] = -1;
                        let r2 = go(cl, a);
                        if !r2 {
                            a[v] = 0;
                        }
                        r2
                    } else {
                        true
                    }
                }
            };
            if !r {
                for v in trail {
                    a[v] = 0;
                }
            }
            r
        }
        let mut a = vec![0i8; cnf.nvars as usize + 1];
        go(&cnf.clauses, &mut a)
    }

    #[test]
    fn small_ramsey_numbers_from_the_plain_formula() {
        // R(3,3) = 6: K5 has a good colouring (C5), K6 does not.
        let ok5 = ramsey_symmetric(CycleType { n: 5, p: 1, k: 0 }, 3, 3);
        assert_eq!(ok5.cnf.nvars, 10);
        assert_eq!(ok5.cnf.clauses.len(), 20);
        assert!(brute_sat(&ok5.cnf));
        let bad6 = ramsey_symmetric(CycleType { n: 6, p: 1, k: 0 }, 3, 3);
        assert!(!brute_sat(&bad6.cnf));
        // Circulant on 5 vertices: C5 is circulant, so SAT.
        let c5 = ramsey_symmetric(CycleType { n: 5, p: 5, k: 1 }, 3, 3);
        assert_eq!(c5.cnf.nvars, 2);
        assert!(brute_sat(&c5.cnf));
    }

    #[test]
    fn sequential_counter_is_exact() {
        // For every assignment of 6 base literals (with a repeat), the encoding of
        // sum <= k is satisfiable iff the count is <= k.
        for k in 0..=7usize {
            for m in 0u32..(1 << 5) {
                let lits = [1, 2, 3, 4, 5, 3];
                let mut cnf = Cnf { nvars: 5, clauses: vec![] };
                at_most(&mut cnf, &lits, k);
                for v in 1..=5 {
                    cnf.clauses.push(vec![if (m >> (v - 1)) & 1 == 1 { v } else { -v }]);
                }
                let count = lits.iter().filter(|&&l| (m >> (l - 1)) & 1 == 1).count();
                assert_eq!(brute_sat(&cnf), count <= k, "k={k} m={m:05b}");
            }
        }
    }

    #[test]
    fn lex_geq_is_exact() {
        // For all assignments of 4+4 variables, the encoding is satisfiable iff x >= y.
        for m in 0u32..256 {
            let mut cnf = Cnf { nvars: 8, clauses: vec![] };
            lex_geq(&mut cnf, &[1, 2, 3, 4], &[5, 6, 7, 8]);
            for v in 1..=8i32 {
                cnf.clauses.push(vec![if (m >> (v - 1)) & 1 == 1 { v } else { -v }]);
            }
            let x: Vec<u32> = (0..4).map(|i| (m >> i) & 1).collect();
            let y: Vec<u32> = (4..8).map(|i| (m >> i) & 1).collect();
            assert_eq!(brute_sat(&cnf), x >= y, "m={m:08b}");
        }
    }

    #[test]
    fn symmetry_breaking_keeps_a_representative() {
        // Count sigma-invariant (3,4,n)-graphs up to isomorphism with and without
        // symmetry breaking: every class must still have a model.
        use crate::iso::canonical_g6;
        let mut nonempty = 0;
        for (n, p, k, s, t) in [
            (8usize, 3usize, 2usize, 3usize, 4usize),
            (8, 2, 3, 3, 4),
            (8, 2, 4, 3, 4),
            (7, 3, 2, 3, 4),
            (8, 3, 1, 3, 4),
            (7, 2, 3, 3, 4),
            (6, 2, 2, 3, 4),
            (6, 2, 3, 3, 4),
            (6, 3, 2, 3, 4),
            (7, 7, 1, 3, 4),
            (8, 5, 1, 3, 4),
            // k >= 3, where the v3 cycle order applies.
            (9, 3, 3, 3, 5),
            (10, 3, 3, 3, 5),
            (8, 2, 3, 3, 5),
            (7, 2, 3, 3, 5),
            (9, 2, 4, 3, 5),
        ] {
            let ct = CycleType { n, p, k };
            if orbit_numbering(ct).1 > 20 {
                continue;
            }
            let plain = ramsey_symmetric(ct, s, t);
            let mut variants = Vec::new();
            for level in 1..=3 {
                let mut f = plain.clone();
                match level {
                    1 => add_symmetry_breaking(&mut f, ct),
                    2 => add_symmetry_breaking_v2(&mut f, ct),
                    _ => add_symmetry_breaking_v3(&mut f, ct),
                }
                variants.push(f);
            }
            let nv = plain.orbit_vars as usize;
            let mut all = std::collections::BTreeSet::new();
            let mut kept = vec![std::collections::BTreeSet::new(); variants.len()];
            for m in 0u64..(1 << nv) {
                let model: Vec<bool> = (0..=nv).map(|v| v > 0 && (m >> (v - 1)) & 1 == 1).collect();
                if !plain.cnf.satisfied_by(&model) {
                    continue;
                }
                let c = canonical_g6(&decode(&plain, &model));
                if !all.insert(c.clone()) && kept.iter().all(|kk| kk.contains(&c)) {
                    continue;
                }
                // Is this assignment allowed by the SB formula (some aux extension)?
                for (f, kk) in variants.iter().zip(kept.iter_mut()) {
                    if kk.contains(&c) {
                        continue;
                    }
                    let mut g = f.cnf.clone();
                    for v in 1..=nv as i32 {
                        g.clauses.push(vec![if model[v as usize] { v } else { -v }]);
                    }
                    if brute_sat(&g) {
                        kk.insert(c.clone());
                    }
                }
            }
            if !all.is_empty() {
                nonempty += 1;
            }
            for (level, kk) in kept.iter().enumerate() {
                assert_eq!(&all, kk, "v{}: n={n} p={p} k={k} ({s},{t})", level + 1);
            }
        }
        assert!(nonempty >= 8, "only {nonempty} cycle types have Ramsey graphs");
    }

    #[test]
    fn prime_cycle_types_of_43() {
        let v = prime_cycle_types(43);
        assert_eq!(v[0], CycleType { n: 43, p: 43, k: 1 });
        assert!(v.contains(&CycleType { n: 43, p: 2, k: 21 }));
        // k p <= 43 with p prime: sum over primes of floor(43/p).
        let expect: usize = (2..=43).filter(|&p| is_prime(p)).map(|p| 43 / p).sum();
        assert_eq!(v.len(), expect);
    }
}
