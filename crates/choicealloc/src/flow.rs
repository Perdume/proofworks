//! The assignment network and its minimum-cost flow.
//!
//! People have a demand (how many places each needs: 1 for a club or a time slot, r for a
//! panel of r reviewers), places have a capacity, every allowed (person, place) pair has a
//! cost (a pair that is absent is forbidden), every unit of unmet demand has a cost, and a
//! place may charge a convex load cost (the k-th seat taken costs `k × load_step`, which
//! evens the loads out). The network:
//!
//! ```text
//! source → person (demand, 0) → place (1, pair cost) → sink (capacity; seat k costs k·step)
//!                    person → sink (demand, cost of a unit left unmet)
//! ```
//!
//! Every unit of demand reaches the sink, so the flow value is fixed and a minimum-cost flow
//! is the best assignment. Costs are exact integers ([`Cost`] = `i128`); a lexicographic
//! policy stacks its layers as digits with [`layer_weights`].
//!
//! [`solve`] routes one unit of demand at a time along a shortest path (successive shortest
//! paths with potentials). The paths are found on the places alone: moving a person from
//! place `u` to place `v` is one arc `u → v` whose cost is the cheapest such move among the
//! people at `u`, kept in an ordered set per pair of places. With m places that is a dense
//! Dijkstra on m + 1 nodes per unit, independent of the number of people.
//!
//! The final potentials are the certificate. [`verify`](crate::check::verify) (module
//! `check`, which shares no code with this one) confirms that every residual arc has a
//! non-negative reduced cost, which proves that no assignment costs less.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub use crate::check::{Why, verify};

/// Costs are exact integers; lexicographic policies stack layers as digits.
pub type Cost = i128;

/// An assignment problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instance {
    /// Places each person needs (1 for a club or a time slot, r for a panel).
    pub demand: Vec<u32>,
    /// Capacity of each place.
    pub cap: Vec<u32>,
    /// Allowed places of each person with the pair's cost, in input order. A place appears
    /// at most once per person; a place that does not appear is forbidden.
    pub arcs: Vec<Vec<(u32, Cost)>>,
    /// Cost of each unit of demand left unmet, per person.
    pub missing_cost: Vec<Cost>,
    /// Load step: the k-th seat taken at a place (k = 0, 1, ...) costs `k * load_step`, so
    /// among otherwise equal assignments the loads are as even as they can be. 0 for none.
    pub load_step: Cost,
}

/// An assignment and its certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Solution {
    /// Places given to each person, in the order of the person's arcs.
    pub assign: Vec<Vec<u32>>,
    /// Unmet demand of each person.
    pub missing: Vec<u32>,
    /// Total cost ([`cost_of`]).
    pub cost: Cost,
    /// Potential of every node: people `0..n`, places `n..n+m`, source `n+m`, sink `n+m+1`.
    pub potentials: Vec<Cost>,
}

/// Largest problem the solver takes: allowed (person, place) pairs.
pub const MAX_ARCS: usize = 2_000_000;
/// Largest total demand.
pub const MAX_UNITS: u64 = 1_000_000;
/// Most places.
pub const MAX_PLACES: usize = 65_535;
/// Largest cost of one arc (a pair, a unit left unmet, the dearest seat). Totals over a
/// million units and the potentials then stay far inside `i128`.
pub const MAX_COST: Cost = Cost::MAX >> 24;

/// Check the shape of an instance: lengths agree, places in range and not repeated per
/// person, costs between 0 and [`MAX_COST`], sizes within the limits.
pub fn check_shape(inst: &Instance) -> Result<(), String> {
    let (n, m) = (inst.demand.len(), inst.cap.len());
    if inst.arcs.len() != n || inst.missing_cost.len() != n {
        return Err(format!(
            "{n} people in demand, {} in arcs, {} in missing_cost",
            inst.arcs.len(),
            inst.missing_cost.len()
        ));
    }
    if m > MAX_PLACES {
        return Err(format!("{m} places, at most {MAX_PLACES}"));
    }
    let units: u64 = inst.demand.iter().map(|&d| d as u64).sum();
    if units > MAX_UNITS {
        return Err(format!("total demand {units}, at most {MAX_UNITS}"));
    }
    let mut seen = vec![usize::MAX; m];
    let mut total = 0usize;
    for (i, a) in inst.arcs.iter().enumerate() {
        total += a.len();
        for &(j, c) in a {
            let j = j as usize;
            if j >= m {
                return Err(format!("person {i}: place {j} out of range ({m} places)"));
            }
            if seen[j] == i {
                return Err(format!("person {i}: place {j} twice"));
            }
            if !(0..=MAX_COST).contains(&c) {
                return Err(format!("person {i}: cost of place {j} is negative or too large"));
            }
            seen[j] = i;
        }
    }
    if total > MAX_ARCS {
        return Err(format!("{total} pairs, at most {MAX_ARCS}"));
    }
    if let Some(i) = inst.missing_cost.iter().position(|c| !(0..=MAX_COST).contains(c)) {
        return Err(format!("person {i}: cost of unmet demand is negative or too large"));
    }
    if !(0..=MAX_COST).contains(&inst.load_step) {
        return Err("load step is negative or too large".into());
    }
    if inst.load_step > 0 {
        let seats = inst.cap.iter().map(|&c| (c as u64).min(units)).max().unwrap_or(0);
        if seats > 1 && inst.load_step.checked_mul(seats as Cost - 1).is_none_or(|x| x > MAX_COST) {
            return Err("load step times capacity is too large".into());
        }
    }
    Ok(())
}

/// The cost of an assignment, from the instance alone (pairs, unmet units, seats). A place
/// that is not an allowed arc of its person adds nothing ([`verify`] refuses such answers).
pub fn cost_of(inst: &Instance, assign: &[Vec<u32>], missing: &[u32]) -> Cost {
    let mut c: Cost = 0;
    let mut load = vec![0 as Cost; inst.cap.len()];
    for (i, a) in assign.iter().enumerate() {
        for &j in a {
            if let Some(arc) = inst.arcs.get(i).and_then(|x| x.iter().find(|x| x.0 == j)) {
                c = c.saturating_add(arc.1);
            }
            if let Some(l) = load.get_mut(j as usize) {
                *l += 1;
            }
        }
    }
    for (i, &x) in missing.iter().enumerate() {
        c = c.saturating_add(inst.missing_cost.get(i).copied().unwrap_or(0).saturating_mul(x as Cost));
    }
    for l in load {
        c = c.saturating_add(inst.load_step.saturating_mul(l * (l - 1).max(0) / 2));
    }
    c
}

/// Weights of lexicographic layers. `maxes[l]` bounds layer `l`'s total over any assignment
/// (layer 0 the most important); the weight of a layer exceeds everything the layers below
/// can add up to, so one unit of a higher layer outweighs any change below it. The last
/// layer weighs 1. Refused when the stacked total would pass [`MAX_COST`].
pub fn layer_weights(maxes: &[Cost]) -> Result<Vec<Cost>, String> {
    const BIG: &str = "너무 큰 문제예요 (우선순위 층이 많거나 사람이 너무 많아요)";
    let mut w = vec![0 as Cost; maxes.len()];
    let mut below: Cost = 0; // largest total of the layers below
    for l in (0..maxes.len()).rev() {
        if maxes[l] < 0 {
            return Err("negative layer bound".into());
        }
        w[l] = below.checked_add(1).ok_or(BIG)?;
        below = w[l].checked_mul(maxes[l]).and_then(|x| x.checked_add(below)).ok_or(BIG)?;
        if below > MAX_COST {
            return Err(BIG.into());
        }
    }
    Ok(w)
}

/// A person whose demand is not fully met, and why no further place was open to them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unfilled {
    /// The person.
    pub person: u32,
    /// Units of demand left unmet.
    pub missing: u32,
    /// Places the person may not take (no arc: excluded, conflicted, not chosen).
    pub forbidden: u32,
    /// Allowed places the person did not get that are full.
    pub full: u32,
}

/// People with unmet demand in `sol`, with the count of forbidden places and of full
/// allowed places for each. In an optimal answer these two add up to every place the
/// person did not get: no allowed place with a free seat is left over.
pub fn unfilled(inst: &Instance, sol: &Solution) -> Vec<Unfilled> {
    let m = inst.cap.len();
    let mut load = vec![0u32; m];
    for a in &sol.assign {
        for &j in a {
            load[j as usize] += 1;
        }
    }
    let mut out = Vec::new();
    for (i, &x) in sol.missing.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let arcs = &inst.arcs[i];
        let full = arcs
            .iter()
            .filter(|(j, _)| !sol.assign[i].contains(j) && load[*j as usize] >= inst.cap[*j as usize])
            .count();
        out.push(Unfilled { person: i as u32, missing: x, forbidden: (m - arcs.len()) as u32, full: full as u32 });
    }
    out
}

/// Solve: the cheapest assignment and its potentials. Ties are broken the same way every
/// time (people in input order, places by index), so the same instance gives the same
/// answer byte for byte.
pub fn solve(inst: &Instance) -> Result<Solution, String> {
    check_shape(inst)?;
    let mut st = State::new(inst);
    st.route_all();
    Ok(st.finish())
}

const NONE: u32 = u32::MAX;
const INF: Cost = Cost::MAX;

/// How the shortest path reached a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Via {
    None,
    /// The first arc, from the person being routed: an arc index, or `NONE` for "unmet".
    Start(u32),
    /// A person moving from the previous node to this one.
    Person(u32),
    /// A seat: one more unit from the previous place to the sink.
    Seat,
    /// A seat given back: one unit less from this place to the sink.
    SeatBack,
}

/// Solver state: flow, potentials on the places and the sink, and the cheapest move per
/// pair of nodes. Node `m` is the sink (which also stands for "unmet").
pub(crate) struct State<'a> {
    inst: &'a Instance,
    n: usize,
    m: usize,
    /// Arcs of person p are `start[p]..start[p + 1]` in `place`, `cost`, `used`.
    start: Vec<usize>,
    place: Vec<u32>,
    cost: Vec<Cost>,
    used: Vec<bool>,
    missing: Vec<u32>,
    routed: Vec<u32>,
    frozen: Vec<bool>,
    load: Vec<u32>,
    /// Potentials of places `0..m` and the sink `m`; the sink is kept at 0.
    pi: Vec<Cost>,
    /// Per pair `u * (m + 1) + v`: (cost of the move u → v, person) for people at `u`.
    sets: Vec<BTreeSet<(Cost, u32)>>,
    best: Vec<(Cost, u32)>,
    keys: Vec<Vec<(u32, Cost)>>,
    stamp: Vec<u32>,
    clock: u32,
    touched: Vec<u32>,
    dist: Vec<Cost>,
    prev: Vec<u32>,
    via: Vec<Via>,
    done: Vec<bool>,
}

impl<'a> State<'a> {
    pub(crate) fn new(inst: &'a Instance) -> Self {
        let (n, m) = (inst.demand.len(), inst.cap.len());
        let mut start = Vec::with_capacity(n + 1);
        let (mut place, mut cost) = (Vec::new(), Vec::new());
        start.push(0);
        for a in &inst.arcs {
            for &(j, c) in a {
                place.push(j);
                cost.push(c);
            }
            start.push(place.len());
        }
        let pairs = (m + 1) * (m + 1);
        let arcs = place.len();
        State {
            inst,
            n,
            m,
            start,
            place,
            cost,
            used: vec![false; arcs],
            missing: vec![0; n],
            routed: vec![0; n],
            frozen: vec![false; n],
            load: vec![0; m],
            pi: vec![0; m + 1],
            sets: (0..pairs).map(|_| BTreeSet::new()).collect(),
            best: vec![(INF, NONE); pairs],
            keys: vec![Vec::new(); n],
            stamp: vec![0; pairs],
            clock: 0,
            touched: Vec::new(),
            dist: vec![INF; m + 1],
            prev: vec![NONE; m + 1],
            via: vec![Via::None; m + 1],
            done: vec![false; m + 1],
        }
    }

    fn open(&self, j: u32) -> bool {
        self.inst.cap[j as usize] > 0
    }

    /// Cost of the next seat at place `u`, if it has one free.
    fn seat(&self, u: usize) -> Option<Cost> {
        (self.load[u] < self.inst.cap[u]).then(|| self.inst.load_step * self.load[u] as Cost)
    }

    /// Where person p is (assigned places, and the sink when some demand is unmet) and
    /// where it could go (unused open places, and the sink when demand may still go unmet).
    fn ends(&self, p: usize) -> (Vec<(u32, Cost)>, Vec<(u32, Cost)>) {
        let t = self.m as u32;
        let mc = self.inst.missing_cost[p];
        let (mut from, mut to) = (Vec::new(), Vec::new());
        for a in self.start[p]..self.start[p + 1] {
            if self.used[a] {
                from.push((self.place[a], self.cost[a]));
            } else if self.open(self.place[a]) {
                to.push((self.place[a], self.cost[a]));
            }
        }
        if self.missing[p] > 0 {
            from.push((t, mc));
        }
        if self.missing[p] < self.inst.demand[p] {
            to.push((t, mc));
        }
        (from, to)
    }

    /// Re-file person p's moves after its place changed (or drop them when frozen).
    fn reindex(&mut self, p: usize) {
        self.clock = self.clock.wrapping_add(1);
        if self.clock == 0 {
            self.stamp.iter_mut().for_each(|s| *s = 0);
            self.clock = 1;
        }
        self.touched.clear();
        let old = core::mem::take(&mut self.keys[p]);
        for &(pair, c) in &old {
            self.sets[pair as usize].remove(&(c, p as u32));
            if self.stamp[pair as usize] != self.clock {
                self.stamp[pair as usize] = self.clock;
                self.touched.push(pair);
            }
        }
        let mut keys = old;
        keys.clear();
        if !self.frozen[p] {
            let (from, to) = self.ends(p);
            let w = self.m + 1;
            for &(u, cu) in &from {
                for &(v, cv) in &to {
                    if u == v {
                        continue;
                    }
                    let pair = u as usize * w + v as usize;
                    let c = cv - cu;
                    self.sets[pair].insert((c, p as u32));
                    keys.push((pair as u32, c));
                    if self.stamp[pair] != self.clock {
                        self.stamp[pair] = self.clock;
                        self.touched.push(pair as u32);
                    }
                }
            }
        }
        self.keys[p] = keys;
        for k in 0..self.touched.len() {
            let pair = self.touched[k] as usize;
            self.best[pair] = self.sets[pair].first().copied().unwrap_or((INF, NONE));
        }
    }

    fn arc_of(&self, p: usize, j: u32) -> usize {
        (self.start[p]..self.start[p + 1]).find(|&a| self.place[a] == j).expect("person has an arc to the place")
    }

    /// Person p leaves `u` for `v` (either may be the sink, meaning "unmet").
    fn shift(&mut self, p: usize, u: usize, v: usize) {
        if u == self.m {
            self.missing[p] -= 1;
        } else {
            let a = self.arc_of(p, u as u32);
            self.used[a] = false;
        }
        if v == self.m {
            self.missing[p] += 1;
        } else {
            let a = self.arc_of(p, v as u32);
            self.used[a] = true;
        }
    }

    pub(crate) fn route_all(&mut self) {
        for p in 0..self.n {
            for _ in 0..self.inst.demand[p] {
                self.route(p);
            }
        }
    }

    /// Route one more unit of person i's demand along a shortest path to the sink.
    fn route(&mut self, i: usize) {
        let (m, t, w) = (self.m, self.m, self.m + 1);
        let (_, to) = self.ends(i);
        // the person's own potential: the largest that keeps its arcs' reduced costs >= 0
        let pi_i = to.iter().map(|&(v, c)| self.pi[v as usize] - c).max().expect("the sink is always open");
        self.dist.iter_mut().for_each(|d| *d = INF);
        self.done.iter_mut().for_each(|d| *d = false);
        self.via.iter_mut().for_each(|v| *v = Via::None);
        for &(v, c) in &to {
            let v = v as usize;
            let rc = c + pi_i - self.pi[v];
            if rc < self.dist[v] {
                self.dist[v] = rc;
                self.prev[v] = NONE;
                self.via[v] = Via::Start(if v == t { NONE } else { self.arc_of(i, v as u32) as u32 });
            }
        }
        loop {
            let mut u = usize::MAX;
            let mut du = INF;
            for v in 0..=m {
                if !self.done[v] && self.dist[v] < du {
                    du = self.dist[v];
                    u = v;
                }
            }
            if u == usize::MAX || u == t {
                break;
            }
            self.done[u] = true;
            let pu = self.pi[u];
            for v in 0..=m {
                if v == u || self.done[v] {
                    continue;
                }
                let (c, p) = self.best[u * w + v];
                let mut cand = if p != NONE { (c + pu - self.pi[v], Via::Person(p)) } else { (INF, Via::None) };
                if v == t {
                    if let Some(sc) = self.seat(u) {
                        let rc = sc + pu - self.pi[t];
                        if rc < cand.0 {
                            cand = (rc, Via::Seat);
                        }
                    }
                }
                if cand.0 != INF {
                    let nd = du + cand.0;
                    if nd < self.dist[v] {
                        self.dist[v] = nd;
                        self.prev[v] = u as u32;
                        self.via[v] = cand.1;
                    }
                }
            }
        }
        let big = self.dist[t];
        debug_assert!(big != INF);
        // walk the path back from the sink and apply it
        let mut changed: Vec<usize> = vec![i];
        let mut v = t;
        loop {
            let u = self.prev[v];
            match self.via[v] {
                Via::Start(a) => {
                    if a == NONE {
                        self.missing[i] += 1;
                    } else {
                        self.used[a as usize] = true;
                    }
                    break;
                }
                Via::Person(p) => {
                    self.shift(p as usize, u as usize, v);
                    changed.push(p as usize);
                }
                Via::Seat => self.load[u as usize] += 1,
                Via::SeatBack | Via::None => unreachable!("a shortest path to the sink"),
            }
            v = u as usize;
        }
        self.routed[i] += 1;
        changed.sort_unstable();
        changed.dedup();
        for p in changed {
            self.reindex(p);
        }
        // potentials: + min(dist, D), then the sink back to 0
        for v in 0..=m {
            let d = if self.dist[v] < big { self.dist[v] } else { big };
            self.pi[v] += d - big;
        }
    }

    /// Tight arcs (reduced cost 0) out of node `u` in the residual graph, for the
    /// zero-cost cycles of the strict lottery.
    fn tight_out(&self, u: usize, out: &mut Vec<(usize, Via)>) {
        let (m, t, w) = (self.m, self.m, self.m + 1);
        out.clear();
        for v in 0..=m {
            if v == u {
                continue;
            }
            let (c, p) = self.best[u * w + v];
            if p != NONE && c + self.pi[u] - self.pi[v] == 0 {
                out.push((v, Via::Person(p)));
                continue;
            }
            if v == t && u != t {
                if let Some(sc) = self.seat(u) {
                    if sc + self.pi[u] - self.pi[t] == 0 {
                        out.push((v, Via::Seat));
                    }
                }
            }
            if u == t && v != t && self.load[v] > 0 {
                let back = -(self.inst.load_step * (self.load[v] as Cost - 1));
                if back + self.pi[t] - self.pi[v] == 0 {
                    out.push((v, Via::SeatBack));
                }
            }
        }
    }

    /// Strict lottery step for person p (demand 1): move p to the first of `better` (arc
    /// indices in order of preference) that some assignment of the same cost gives it, with
    /// the frozen people where they are. True when p moved.
    pub(crate) fn improve(&mut self, p: usize, better: &[usize]) -> bool {
        let t = self.m;
        let (from, _) = self.ends(p);
        let Some(&(a, ca)) = from.first() else { return false };
        let a = a as usize;
        let mut out = Vec::new();
        for &arc in better {
            let b = self.place[arc] as usize;
            if self.used[arc] || !self.open(b as u32) {
                continue;
            }
            if self.cost[arc] - ca + self.pi[a] - self.pi[b] != 0 {
                continue;
            }
            // breadth-first search b ⇝ a on tight arcs
            self.prev.iter_mut().for_each(|x| *x = NONE);
            self.via.iter_mut().for_each(|x| *x = Via::None);
            self.done.iter_mut().for_each(|x| *x = false);
            self.done[b] = true;
            let mut queue = vec![b];
            let mut head = 0;
            let mut found = false;
            while head < queue.len() && !found {
                let u = queue[head];
                head += 1;
                self.tight_out(u, &mut out);
                for &(v, how) in &out {
                    if self.done[v] {
                        continue;
                    }
                    self.done[v] = true;
                    self.prev[v] = u as u32;
                    self.via[v] = how;
                    if v == a {
                        found = true;
                        break;
                    }
                    queue.push(v);
                }
            }
            if !found {
                continue;
            }
            let mut changed = vec![p];
            self.shift(p, a, b);
            let mut v = a;
            while v != b {
                let u = self.prev[v] as usize;
                match self.via[v] {
                    Via::Person(q) => {
                        self.shift(q as usize, u, v);
                        changed.push(q as usize);
                    }
                    Via::Seat => self.load[u] += 1,
                    Via::SeatBack => self.load[v] -= 1,
                    Via::Start(_) | Via::None => unreachable!("a tight path"),
                }
                v = u;
            }
            debug_assert!(t == self.m);
            changed.sort_unstable();
            changed.dedup();
            for q in changed {
                self.reindex(q);
            }
            return true;
        }
        false
    }

    /// Person p keeps its places from now on.
    pub(crate) fn freeze(&mut self, p: usize) {
        self.frozen[p] = true;
        self.reindex(p);
    }

    /// Whether arc `a` carries flow.
    pub(crate) fn is_used(&self, a: usize) -> bool {
        self.used[a]
    }

    /// Arc indices of person p, for [`improve`](Self::improve).
    pub(crate) fn arcs(&self, p: usize) -> core::ops::Range<usize> {
        self.start[p]..self.start[p + 1]
    }

    pub(crate) fn finish(&self) -> Solution {
        let (n, m, t) = (self.n, self.m, self.m);
        let mut pot = vec![0 as Cost; n + m + 2];
        for v in 0..m {
            pot[n + v] = self.pi[v];
        }
        pot[n + m + 1] = self.pi[t];
        let mut assign = Vec::with_capacity(n);
        for p in 0..n {
            let (from, to) = self.ends(p);
            // as large as the arcs into the person allow; at least what the arcs out need
            pot[p] = if from.is_empty() {
                to.iter().map(|&(v, c)| self.pi[v as usize] - c).max().unwrap_or(self.pi[t])
            } else {
                from.iter().map(|&(v, c)| self.pi[v as usize] - c).min().expect("non-empty")
            };
            assign.push(self.arcs(p).filter(|&a| self.used[a]).map(|a| self.place[a]).collect::<Vec<u32>>());
        }
        // closed places (capacity 0) take no one: low enough for every arc into them
        for v in 0..m {
            if self.inst.cap[v] == 0 {
                let mut lo = self.pi[t];
                for p in 0..n {
                    for a in self.arcs(p) {
                        if self.place[a] as usize == v {
                            lo = lo.min(self.cost[a] + pot[p]);
                        }
                    }
                }
                pot[n + v] = lo;
            }
        }
        pot[n + m] = pot[..n].iter().copied().min().unwrap_or(0);
        let cost = cost_of(self.inst, &assign, &self.missing);
        Solution { assign, missing: self.missing.clone(), cost, potentials: pot }
    }
}
