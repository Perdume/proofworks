//! The certificate checker, written apart from the solver and sharing no code with it.
//!
//! Given an instance, a claimed assignment and potentials π on every node, [`verify`]
//! checks three things:
//!
//! 1. the assignment keeps every limit: each person gets distinct allowed places, places +
//!    unmet units = demand, no place over capacity;
//! 2. every arc of the residual network has a non-negative reduced cost
//!    `c(u,v) + π(u) − π(v)` (an arc with room forward, the reverse of an arc with flow);
//! 3. the flow value is the total demand (every unit is placed or counted as unmet).
//!
//! Then the residual network has no negative cycle, and a flow of that value with no
//! negative residual cycle is a minimum-cost flow: no assignment of the same demand costs
//! less (the standard optimality condition for minimum-cost flow).

use alloc::format;
use alloc::string::String;
use alloc::vec;

use crate::flow::{Cost, Instance};

/// Why a claimed assignment or certificate is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why(pub String);

impl core::fmt::Display for Why {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Why {}

/// Check that `assign` / `missing` keeps every limit of `inst` and that `potentials` (people
/// `0..n`, places `n..n+m`, source `n+m`, sink `n+m+1`) prove it optimal.
pub fn verify(
    inst: &Instance,
    assign: &[alloc::vec::Vec<u32>],
    missing: &[u32],
    potentials: &[Cost],
) -> Result<(), Why> {
    let no = |s: String| Err(Why(s));
    let (n, m) = (inst.demand.len(), inst.cap.len());
    if inst.arcs.len() != n || inst.missing_cost.len() != n {
        return no(format!("the problem is malformed: {n} people, {} arc lists", inst.arcs.len()));
    }
    if assign.len() != n || missing.len() != n {
        return no(format!("assignment for {} people, the problem has {n}", assign.len()));
    }
    if potentials.len() != n + m + 2 {
        return no(format!("{} potentials, the network has {} nodes", potentials.len(), n + m + 2));
    }
    let (s, t) = (n + m, n + m + 1);
    // reduced cost c + π(u) − π(v) of arc u → v; overflow counts as a refusal
    let rc = |u: usize, v: usize, c: Cost| c.checked_add(potentials[u]).and_then(|x| x.checked_sub(potentials[v]));
    let ok = |u: usize, v: usize, c: Cost| rc(u, v, c).is_some_and(|r| r >= 0);
    let neg = |c: Cost| c.checked_neg().unwrap_or(Cost::MAX);
    let mut load = vec![0u64; m];
    let mut units: u64 = 0;
    for i in 0..n {
        let a = &assign[i];
        let d = inst.demand[i] as u64;
        // (1) limits
        if a.len() as u64 + missing[i] as u64 != d {
            return no(format!("person {i}: {} places + {} unmet, demand {d}", a.len(), missing[i]));
        }
        for (x, &j) in a.iter().enumerate() {
            if a[..x].contains(&j) {
                return no(format!("person {i}: place {j} twice"));
            }
            if !inst.arcs[i].iter().any(|y| y.0 == j) {
                return no(format!("person {i}: place {j} is not allowed"));
            }
            load[j as usize] += 1;
        }
        units += d;
        // (2) source → person carries its whole demand: only the reverse arc is residual
        if d > 0 && !ok(i, s, 0) {
            return no(format!("reduced cost of person {i} → source is negative"));
        }
        for &(j, c) in &inst.arcs[i] {
            let p = n + j as usize;
            let good = if a.contains(&j) { ok(p, i, neg(c)) } else { ok(i, p, c) };
            if !good {
                return no(format!("reduced cost of person {i} ↔ place {j} is negative"));
            }
        }
        let (x, mc) = (missing[i] as u64, inst.missing_cost[i]);
        if (x < d && !ok(i, t, mc)) || (x > 0 && !ok(t, i, neg(mc))) {
            return no(format!("reduced cost of person {i} ↔ unmet is negative"));
        }
    }
    // (3) flow value: every unit of demand ends at the sink, through a place or unmet
    let placed: u64 = load.iter().sum();
    let unmet: u64 = missing.iter().map(|&x| x as u64).sum();
    if placed + unmet != units {
        return no(format!("flow {} + {unmet}, total demand {units}", placed));
    }
    for j in 0..m {
        let (l, c) = (load[j], inst.cap[j] as u64);
        if l > c {
            return no(format!("place {j}: {l} taken, capacity {c}"));
        }
        let p = n + j;
        // seat k (0-based) is a unit arc of cost k·step; the cheapest l carry flow. The
        // dearest used seat (reverse) and the cheapest free one (forward) bound the rest.
        let step = inst.load_step;
        if l > 0 {
            let c_used = step.checked_mul(l as Cost - 1).unwrap_or(Cost::MAX);
            if !ok(t, p, neg(c_used)) {
                return no(format!("reduced cost of sink → place {j} is negative"));
            }
        }
        if l < c {
            let c_free = step.checked_mul(l as Cost).unwrap_or(Cost::MAX);
            if !ok(p, t, c_free) {
                return no(format!("reduced cost of place {j} → sink is negative"));
            }
        }
    }
    Ok(())
}
