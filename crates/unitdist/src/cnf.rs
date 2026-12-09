//! k-coloring formulas in DIMACS CNF.
//!
//! Variable `k*v + c` (vertex `v` from 0, color `c` in `1..=k`) means "v has color c".
//! Clauses: one "some color" clause per vertex, then for each edge and color one clause
//! "not both ends have this color". This matches `build.py` of the G449 repository for
//! `k = 4`. Every proper k-coloring satisfies the formula, so unsatisfiability proves
//! that the graph is not k-colorable.

use std::fmt::Write;

/// The variable "vertex `v` has color `c`" (`c` in `1..=k`).
pub fn var(v: usize, c: u32, k: u32) -> i32 {
    debug_assert!((1..=k).contains(&c));
    (k as usize * v + c as usize) as i32
}

/// DIMACS text of the k-coloring formula plus the given unit clauses.
pub fn coloring_cnf(n: usize, edges: &[(usize, usize)], k: u32, units: &[i32]) -> String {
    let clauses = n + edges.len() * k as usize + units.len();
    let mut s = String::with_capacity(clauses * 16);
    let _ = writeln!(s, "p cnf {} {}", n * k as usize, clauses);
    for v in 0..n {
        for c in 1..=k {
            let _ = write!(s, "{} ", var(v, c, k));
        }
        s.push_str("0\n");
    }
    for &(i, j) in edges {
        for c in 1..=k {
            let _ = writeln!(s, "-{} -{} 0", var(i, c, k), var(j, c, k));
        }
    }
    for &u in units {
        let _ = writeln!(s, "{u} 0");
    }
    s
}
