//! Assignment by minimum-cost flow, with a certificate of optimality and its checker.
//!
//! **Stand-in.** This module follows the API that the `choicealloc` engine (R10-03, "b-매칭과
//! 쌍별 비용") is adding: people with a demand (how many places each needs), places with a
//! capacity, a cost per allowed (person, place) pair (a pair that is absent is forbidden),
//! a cost per unit of unmet demand, and optionally a convex load cost per place. When
//! `choicealloc` is merged, the bundle calls it instead and this module goes away; the gate
//! tests stay and check the engine the same way.
//!
//! The network: source → person (demand), person → place (1, pair cost), person → sink
//! (demand, the cost of leaving a seat empty), place → sink (capacity; with a load step,
//! one unit arc per seat whose cost grows by the step). Every unit of demand reaches the
//! sink, so the flow value is fixed and a minimum-cost flow is the best assignment.
//!
//! Solving is successive shortest paths with potentials (Dijkstra on reduced costs), then
//! a blocking flow on the zero-reduced-cost arcs before the next Dijkstra. The final
//! potentials are the certificate: [`verify`] checks the assignment's limits and that no
//! residual arc has a negative reduced cost, which proves no cheaper assignment exists. It
//! is written apart from the solver and shares no code with it.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Costs are exact integers; lexicographic policies stack layers as digits.
pub type Cost = i128;

/// An assignment problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instance {
    /// Places each person needs (1 for a time slot, r for a panel).
    pub demand: Vec<u32>,
    /// Capacity of each place.
    pub cap: Vec<u32>,
    /// Allowed places of each person with the pair's cost, in input order. A place appears
    /// at most once per person; a place that does not appear is forbidden.
    pub arcs: Vec<Vec<(u32, Cost)>>,
    /// Cost of each unit of demand left unmet, per person.
    pub missing_cost: Vec<Cost>,
    /// Load step: the k-th seat taken at a place (k = 0, 1, ...) costs `k * load_step`, so
    /// among equal assignments the loads are as even as they can be. 0 for none.
    pub load_step: Cost,
}

/// An assignment and its certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Solution {
    /// Places given to each person, in the order of the person's arcs.
    pub assign: Vec<Vec<u32>>,
    /// Unmet demand of each person.
    pub missing: Vec<u32>,
    /// Total cost.
    pub cost: Cost,
    /// Potential of every node: people `0..n`, places `n..n+m`, source `n+m`, sink `n+m+1`.
    pub potentials: Vec<Cost>,
}

#[derive(Clone, Copy)]
struct Edge {
    to: usize,
    cap: u32,
    cost: Cost,
}

struct Net {
    e: Vec<Edge>,
    adj: Vec<Vec<usize>>,
}

impl Net {
    fn add(&mut self, a: usize, b: usize, cap: u32, cost: Cost) -> usize {
        let k = self.e.len();
        self.e.push(Edge { to: b, cap, cost });
        self.e.push(Edge { to: a, cap: 0, cost: -cost });
        self.adj[a].push(k);
        self.adj[b].push(k + 1);
        k
    }
}

/// Largest problem the solver takes (people × places pairs, units of demand).
pub const MAX_ARCS: usize = 2_000_000;
/// Largest total demand.
pub const MAX_UNITS: u64 = 1_000_000;

/// Check the shape of an instance: arcs per person, places in range and not repeated.
pub fn check_shape(inst: &Instance) -> Result<(), String> {
    let (n, m) = (inst.demand.len(), inst.cap.len());
    if inst.arcs.len() != n || inst.missing_cost.len() != n {
        return Err(format!("arcs for {} people, demand for {n}", inst.arcs.len()));
    }
    let mut seen = vec![usize::MAX; m];
    let mut total = 0usize;
    for (i, a) in inst.arcs.iter().enumerate() {
        total += a.len();
        for &(j, c) in a {
            let j = j as usize;
            if j >= m {
                return Err(format!("person {i}: place {j} out of range"));
            }
            if seen[j] == i {
                return Err(format!("person {i}: place {j} twice"));
            }
            if c < 0 {
                return Err(format!("person {i}: negative cost"));
            }
            seen[j] = i;
        }
    }
    if total > MAX_ARCS {
        return Err("too many pairs".into());
    }
    if inst.demand.iter().map(|&d| d as u64).sum::<u64>() > MAX_UNITS {
        return Err("too much demand".into());
    }
    if inst.missing_cost.iter().any(|&c| c < 0) || inst.load_step < 0 {
        return Err("negative cost".into());
    }
    Ok(())
}

/// Solve: the cheapest assignment and its potentials.
pub fn solve(inst: &Instance) -> Result<Solution, String> {
    check_shape(inst)?;
    let (n, m) = (inst.demand.len(), inst.cap.len());
    let (s, t) = (n + m, n + m + 1);
    let mut g = Net { e: Vec::new(), adj: vec![Vec::new(); n + m + 2] };
    let mut pair_edges: Vec<Vec<usize>> = Vec::with_capacity(n);
    let mut miss_edge = Vec::with_capacity(n);
    for i in 0..n {
        g.add(s, i, inst.demand[i], 0);
    }
    for i in 0..n {
        pair_edges.push(inst.arcs[i].iter().map(|&(j, c)| g.add(i, n + j as usize, 1, c)).collect());
        miss_edge.push(g.add(i, t, inst.demand[i], inst.missing_cost[i]));
    }
    for j in 0..m {
        if inst.load_step == 0 || inst.cap[j] <= 1 {
            g.add(n + j, t, inst.cap[j], 0);
        } else {
            for k in 0..inst.cap[j] {
                g.add(n + j, t, 1, inst.load_step * k as Cost);
            }
        }
    }
    let need: u64 = inst.demand.iter().map(|&d| d as u64).sum();
    let v = n + m + 2;
    let mut pot = vec![0 as Cost; v];
    let mut flow = 0u64;
    let mut dist = vec![Cost::MAX; v];
    let mut done = vec![false; v];
    let mut level = vec![u32::MAX; v];
    let mut it = vec![0usize; v];
    while flow < need {
        // Dijkstra on reduced costs, stopping when the sink is settled
        dist.fill(Cost::MAX);
        done.fill(false);
        dist[s] = 0;
        let mut heap = BinaryHeap::new();
        heap.push(Reverse((0 as Cost, s)));
        while let Some(Reverse((d, u))) = heap.pop() {
            if done[u] {
                continue;
            }
            done[u] = true;
            if u == t {
                break;
            }
            for &k in &g.adj[u] {
                let e = g.e[k];
                if e.cap == 0 || done[e.to] {
                    continue;
                }
                let nd = d + e.cost + pot[u] - pot[e.to];
                if nd < dist[e.to] {
                    dist[e.to] = nd;
                    heap.push(Reverse((nd, e.to)));
                }
            }
        }
        if !done[t] {
            return Err("the sink cannot be reached (internal error)".into());
        }
        let dt = dist[t];
        for x in 0..v {
            pot[x] += if done[x] { dist[x] } else { dt };
        }
        // blocking flow on arcs of zero reduced cost (levels keep it acyclic)
        loop {
            level.fill(u32::MAX);
            level[s] = 0;
            let mut q = std::collections::VecDeque::from([s]);
            while let Some(u) = q.pop_front() {
                for &k in &g.adj[u] {
                    let e = g.e[k];
                    if e.cap > 0 && level[e.to] == u32::MAX && e.cost + pot[u] - pot[e.to] == 0 {
                        level[e.to] = level[u] + 1;
                        q.push_back(e.to);
                    }
                }
            }
            if level[t] == u32::MAX {
                break;
            }
            it.fill(0);
            let mut pushed_any = false;
            loop {
                let f = push(&mut g, &pot, &level, &mut it, s, t, (need - flow).min(u32::MAX as u64) as u32);
                if f == 0 {
                    break;
                }
                flow += f as u64;
                pushed_any = true;
                if flow == need {
                    break;
                }
            }
            if !pushed_any || flow == need {
                break;
            }
        }
    }
    let mut assign = Vec::with_capacity(n);
    let mut missing = Vec::with_capacity(n);
    let mut cost: Cost = 0;
    for i in 0..n {
        let mut a = Vec::new();
        for (x, &k) in pair_edges[i].iter().enumerate() {
            if g.e[k].cap == 0 {
                a.push(inst.arcs[i][x].0);
                cost += inst.arcs[i][x].1;
            }
        }
        let miss = g.e[miss_edge[i] + 1].cap;
        cost += inst.missing_cost[i] * miss as Cost;
        assign.push(a);
        missing.push(miss);
    }
    let mut load = vec![0u32; m];
    for a in &assign {
        for &j in a {
            load[j as usize] += 1;
        }
    }
    for j in 0..m {
        let l = load[j] as Cost;
        cost += inst.load_step * l * (l - 1).max(0) / 2;
    }
    Ok(Solution { assign, missing, cost, potentials: pot })
}

/// Augment one path from `u` to `t` in the level graph (iterative, so deep graphs cannot
/// overflow the stack); returns the amount pushed.
fn push(g: &mut Net, pot: &[Cost], level: &[u32], it: &mut [usize], s: usize, t: usize, limit: u32) -> u32 {
    let mut path: Vec<usize> = Vec::new(); // edge indices
    let mut u = s;
    loop {
        if u == t {
            let f = path.iter().map(|&k| g.e[k].cap).min().unwrap_or(0).min(limit);
            for &k in &path {
                g.e[k].cap -= f;
                g.e[k ^ 1].cap += f;
            }
            return f;
        }
        let mut advanced = false;
        while it[u] < g.adj[u].len() {
            let k = g.adj[u][it[u]];
            let e = g.e[k];
            if e.cap > 0 && level[e.to] == level[u] + 1 && e.cost + pot[u] - pot[e.to] == 0 {
                path.push(k);
                u = e.to;
                advanced = true;
                break;
            }
            it[u] += 1;
        }
        if !advanced {
            // dead end: retreat
            match path.pop() {
                None => return 0,
                Some(k) => {
                    u = g.e[k ^ 1].to;
                    it[u] += 1;
                }
            }
        }
    }
}

/// Why a claimed assignment or certificate is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why(pub String);

/// The cost of an assignment, from the instance alone.
pub fn cost_of(inst: &Instance, assign: &[Vec<u32>], missing: &[u32]) -> Cost {
    let mut c: Cost = 0;
    let mut load = vec![0 as Cost; inst.cap.len()];
    for (i, a) in assign.iter().enumerate() {
        for &j in a {
            c += inst.arcs[i].iter().find(|x| x.0 == j).map_or(0, |x| x.1);
            if let Some(l) = load.get_mut(j as usize) {
                *l += 1;
            }
        }
    }
    for (i, &x) in missing.iter().enumerate() {
        c += inst.missing_cost.get(i).copied().unwrap_or(0) * x as Cost;
    }
    for l in load {
        c += inst.load_step * l * (l - 1).max(0) / 2;
    }
    c
}

/// Check that `assign` / `missing` keeps every limit of `inst` and that `potentials` prove
/// it optimal: every arc of the residual network has a non-negative reduced cost
/// `c(u,v) + π(u) − π(v)`, so the network has no negative cycle and no assignment of the
/// same demand costs less.
pub fn verify(inst: &Instance, assign: &[Vec<u32>], missing: &[u32], potentials: &[Cost]) -> Result<(), Why> {
    let bad = |s: String| Err(Why(s));
    let (n, m) = (inst.demand.len(), inst.cap.len());
    if assign.len() != n || missing.len() != n || inst.arcs.len() != n || inst.missing_cost.len() != n {
        return bad(format!("assignment for {} people, problem has {n}", assign.len()));
    }
    if potentials.len() != n + m + 2 {
        return bad(format!("{} potentials, the network has {} nodes", potentials.len(), n + m + 2));
    }
    let (s, t) = (n + m, n + m + 1);
    let pi = |x: usize| potentials[x];
    // reduced cost of arc u→v with cost c must be >= 0 where the arc has room, and of the
    // reverse arc (cost −c) where it carries flow
    let fwd = |u: usize, v: usize, c: Cost| c.checked_add(pi(u)).and_then(|x| x.checked_sub(pi(v))).is_some_and(|r| r >= 0);
    let back = |u: usize, v: usize, c: Cost| pi(v).checked_sub(c).and_then(|x| x.checked_sub(pi(u))).is_some_and(|r| r >= 0);
    let mut load = vec![0u32; m];
    for i in 0..n {
        let a = &assign[i];
        if a.len() as u64 + missing[i] as u64 != inst.demand[i] as u64 {
            return bad(format!("person {i}: {} places + {} missing, demand {}", a.len(), missing[i], inst.demand[i]));
        }
        for (x, &j) in a.iter().enumerate() {
            if a[..x].contains(&j) {
                return bad(format!("person {i}: place {j} twice"));
            }
            if !inst.arcs[i].iter().any(|y| y.0 == j) {
                return bad(format!("person {i}: place {j} is not allowed"));
            }
            load[j as usize] += 1;
        }
        // source → person is full: its reverse arc
        if !back(s, i, 0) {
            return bad(format!("reduced cost of source → person {i} is negative"));
        }
        for &(j, c) in &inst.arcs[i] {
            let p = n + j as usize;
            let ok = if a.contains(&j) { back(i, p, c) } else { fwd(i, p, c) };
            if !ok {
                return bad(format!("reduced cost of person {i} → place {j} is negative"));
            }
        }
        let x = missing[i];
        let mc = inst.missing_cost[i];
        if (x < inst.demand[i] && !fwd(i, t, mc)) || (x > 0 && !back(i, t, mc)) {
            return bad(format!("reduced cost of person {i} → unmet is negative"));
        }
    }
    for j in 0..m {
        let (l, c) = (load[j], inst.cap[j]);
        if l > c {
            return bad(format!("place {j}: {l} taken, capacity {c}"));
        }
        let p = n + j;
        if inst.load_step == 0 || c <= 1 {
            if (l < c && !fwd(p, t, 0)) || (l > 0 && !back(p, t, 0)) {
                return bad(format!("reduced cost of place {j} → sink is negative"));
            }
        } else {
            // unit arcs k = 0..c, cost k·step, the cheapest l carry flow: check the dearest
            // used (reverse) and the cheapest unused (forward); the rest follow
            if l > 0 && !back(p, t, inst.load_step * (l - 1) as Cost) {
                return bad(format!("reduced cost of place {j} seat {l} → sink is negative"));
            }
            if l < c && !fwd(p, t, inst.load_step * l as Cost) {
                return bad(format!("reduced cost of place {j} seat {} → sink is negative", l + 1));
            }
        }
    }
    Ok(())
}

/// Weights of lexicographic layers. `maxes[l]` bounds layer `l`'s total over any assignment
/// (layer 0 the most important); the weight of a layer exceeds everything the layers below
/// can add up to, so one unit of a higher layer outweighs any change below it.
pub fn layer_weights(maxes: &[Cost]) -> Result<Vec<Cost>, String> {
    let mut w = vec![0 as Cost; maxes.len()];
    let mut below: Cost = 0; // largest total of the layers below
    for l in (0..maxes.len()).rev() {
        w[l] = below.checked_add(1).ok_or("too large")?;
        below = w[l].checked_mul(maxes[l]).and_then(|x| x.checked_add(below)).ok_or("너무 큰 문제예요")?;
    }
    // costs and potentials must stay well inside i128
    if below > Cost::MAX / 1024 {
        return Err("너무 큰 문제예요".into());
    }
    Ok(w)
}
