//! Ranked choices: clubs, after-school classes, electives, field-trip courses.
//!
//! Each person lists places in order of preference (1st, 2nd, 3rd choice, ...), each place
//! has a capacity. [`solve`] finds the best assignment for a stated lexicographic
//! [`Policy`], with a certificate; [`verify`] checks a claimed assignment against the
//! certificate; [`boston`] and [`serial_dictatorship`] are the usual school methods, for
//! comparison.
//!
//! The objective, most important first:
//!
//! 1. priority groups ([`Instance::tier`], smaller first): the policy for the first group is
//!    optimized before anything about the next group is considered;
//! 2. the policy within a group: [`Policy::MinUnassigned`] (fewest people left without a
//!    place, then most 1st choices, then most 1st-or-2nd choices, ...) or
//!    [`Policy::RankMaximal`] (most 1st choices, then most 1st-or-2nd, ..., then most placed);
//! 3. a tie-break by lottery: Σ (n − lottery position) × (choice rank, unassigned = k), so
//!    among answers equal in 1 and 2 the one where earlier draws get better choices wins,
//!    the same every time. With [`Instance::strict_lottery`] this layer is replaced by a
//!    strict order: in draw order, each person gets the best choice that keeps 1 and 2
//!    optimal and keeps everyone drawn earlier where they are.
//!
//! The layers are stacked as digits of one exact integer cost ([`flow::layer_weights`]) and
//! solved as one minimum-cost flow.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::check::Why;
use crate::flow::{self, Cost, State};

/// What "best" means within a priority group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Policy {
    /// Fewest unassigned, then most 1st choices, then most 1st-or-2nd choices, ...
    #[default]
    MinUnassigned,
    /// Most 1st choices, then most 1st-or-2nd choices, ..., then most assigned.
    RankMaximal,
}

impl Policy {
    /// The name used on the command line and in certificates.
    pub fn name(self) -> &'static str {
        match self {
            Policy::MinUnassigned => "min-unassigned",
            Policy::RankMaximal => "rank-maximal",
        }
    }

    /// Parse [`name`](Self::name).
    pub fn parse(s: &str) -> Option<Policy> {
        match s {
            "min-unassigned" => Some(Policy::MinUnassigned),
            "rank-maximal" => Some(Policy::RankMaximal),
            _ => None,
        }
    }
}

/// A choice-allocation problem. People and places are indices; `prefs[i]` lists person
/// i's places, best first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instance {
    /// Capacity of each place.
    pub cap: Vec<u32>,
    /// Each person's places, best first; no place twice. May be empty.
    pub prefs: Vec<Vec<u32>>,
    /// Places each person needs; empty means 1 each.
    pub demand: Vec<u32>,
    /// Fixed (person, place) pairs: placed first, taken off the capacity. The place need not
    /// be one of the person's choices.
    pub fixed: Vec<(u32, u32)>,
    /// Forbidden (person, place) pairs: removed from the person's choices.
    pub forbid: Vec<(u32, u32)>,
    /// Priority group of each person, smaller first (e.g. 0 for the 3rd grade served
    /// first); empty means one group.
    pub tier: Vec<u32>,
    /// Draw position of each person, smaller first; empty means input order. Values need
    /// not be 0..n: people are ordered by (value, index).
    pub lottery: Vec<u32>,
    /// The policy within each group.
    pub policy: Policy,
    /// Replace the lottery tie-break layer by a strict draw order (one person at a time).
    /// Needs a demand of 1 for everyone.
    pub strict_lottery: bool,
}

/// Counts of an assignment: the numbers a school compares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Places given at each choice rank: `by_rank[0]` is the number of 1st choices.
    pub by_rank: Vec<u32>,
    /// Places needed but not given (one person with demand 1 unassigned counts 1).
    pub unassigned: u32,
    /// Fixed places.
    pub fixed: u32,
    /// Places given that are neither fixed nor among the person's choices (0 for every
    /// method here; counted when checking an edited result).
    pub other: u32,
    /// People taken by each place, fixed included.
    pub load: Vec<u32>,
    /// The same counts per priority group, in group order: (group value, by_rank,
    /// unassigned).
    pub by_tier: Vec<(u32, Vec<u32>, u32)>,
}

/// A solved problem: the assignment, its counts, who is left out and why, the certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Places of each person: fixed places first, then choices in order of preference.
    pub assign: Vec<Vec<u32>>,
    /// The counts.
    pub summary: Summary,
    /// People with fewer places than they need: (person, missing, forbidden choices, full
    /// choices). In an optimal answer every choice the person did not get is one of the two.
    pub unfilled: Vec<flow::Unfilled>,
    /// Total cost of the stacked objective (cost of the network flow).
    pub cost: Cost,
    /// The certificate: potentials of the network (see [`flow::Solution::potentials`]).
    pub potentials: Vec<Cost>,
}

/// The problem as a network, and what is needed to map answers back.
pub struct Compiled {
    /// The flow problem: people keep their index, demand reduced by fixed places.
    pub net: flow::Instance,
    /// Longest list of choices (k).
    pub k: usize,
    /// Choice rank of each arc of `net.arcs[i]`.
    pub rank: Vec<Vec<u32>>,
    /// Fixed places of each person.
    pub fixed: Vec<Vec<u32>>,
    /// Draw position of each person, 0..n.
    pub pos: Vec<u32>,
    /// Priority group values, in order.
    pub tiers: Vec<u32>,
    /// Group index of each person.
    pub group: Vec<u32>,
}

impl Instance {
    fn demand_of(&self, i: usize) -> u32 {
        if self.demand.is_empty() { 1 } else { self.demand[i] }
    }

    fn check(&self) -> Result<(), String> {
        let (n, m) = (self.prefs.len(), self.cap.len());
        for (what, len) in [("demand", self.demand.len()), ("tier", self.tier.len()), ("lottery", self.lottery.len())] {
            if len != 0 && len != n {
                return Err(format!("{what} has {len} entries for {n} people"));
            }
        }
        for (i, p) in self.prefs.iter().enumerate() {
            for (r, &j) in p.iter().enumerate() {
                if j as usize >= m {
                    return Err(format!("person {i}: choice {} is place {j}, there are {m} places", r + 1));
                }
                if p[..r].contains(&j) {
                    return Err(format!("person {i}: place {j} chosen twice"));
                }
            }
        }
        for (what, list) in [("fixed", &self.fixed), ("forbidden", &self.forbid)] {
            for (x, &(i, j)) in list.iter().enumerate() {
                if i as usize >= n || j as usize >= m {
                    return Err(format!("{what} pair ({i}, {j}) out of range"));
                }
                if list[..x].contains(&(i, j)) {
                    return Err(format!("{what} pair ({i}, {j}) twice"));
                }
            }
        }
        let (forb, _) = self.per_person();
        if let Some(&(i, j)) = self.fixed.iter().find(|&&(i, j)| forb[i as usize].contains(&j)) {
            return Err(format!("person {i}: place {j} is both fixed and forbidden"));
        }
        let mut nf = vec![0u32; n];
        for &(i, _) in &self.fixed {
            nf[i as usize] += 1;
        }
        if let Some(i) = (0..n).find(|&i| nf[i] > self.demand_of(i)) {
            return Err(format!("person {i}: {} fixed places, needs {}", nf[i], self.demand_of(i)));
        }
        let mut taken = vec![0u64; m];
        for &(_, j) in &self.fixed {
            taken[j as usize] += 1;
        }
        if let Some(j) = (0..m).find(|&j| taken[j] > self.cap[j] as u64) {
            return Err(format!("place {j}: {} fixed, capacity {}", taken[j], self.cap[j]));
        }
        if self.strict_lottery && (0..n).any(|i| self.demand_of(i) > 1) {
            return Err("the strict lottery needs one place per person".into());
        }
        Ok(())
    }

    /// Forbidden and fixed places per person.
    fn per_person(&self) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
        let n = self.prefs.len();
        let (mut forb, mut fixed) = (vec![Vec::new(); n], vec![Vec::new(); n]);
        for &(i, j) in &self.forbid {
            if let Some(f) = forb.get_mut(i as usize) {
                f.push(j);
            }
        }
        for &(i, j) in &self.fixed {
            if let Some(f) = fixed.get_mut(i as usize) {
                f.push(j);
            }
        }
        (forb, fixed)
    }

    /// Draw position of each person: people ordered by (lottery value, index).
    pub fn positions(&self) -> Vec<u32> {
        let n = self.prefs.len();
        let mut order: Vec<usize> = (0..n).collect();
        if !self.lottery.is_empty() {
            order.sort_by_key(|&i| (self.lottery[i], i));
        }
        let mut pos = vec![0u32; n];
        for (k, &i) in order.iter().enumerate() {
            pos[i] = k as u32;
        }
        pos
    }

    /// People in priority order: by (group, draw position). The order the baselines serve.
    pub fn priority_order(&self) -> Vec<usize> {
        let pos = self.positions();
        let mut order: Vec<usize> = (0..self.prefs.len()).collect();
        order.sort_by_key(|&i| (self.tier.get(i).copied().unwrap_or(0), pos[i]));
        order
    }

    /// The problem as a weighted network.
    pub fn compile(&self) -> Result<Compiled, String> {
        self.check()?;
        let n = self.prefs.len();
        let pos = self.positions();
        let (forb, fixed) = self.per_person();
        let mut cap = self.cap.clone();
        for &(_, j) in &self.fixed {
            cap[j as usize] -= 1;
        }
        let demand: Vec<u32> = (0..n).map(|i| self.demand_of(i) - fixed[i].len() as u32).collect();
        let k = self.prefs.iter().map(Vec::len).max().unwrap_or(0);
        let mut tiers: Vec<u32> = if self.tier.is_empty() { vec![0] } else { self.tier.clone() };
        tiers.sort_unstable();
        tiers.dedup();
        let group: Vec<u32> = (0..n)
            .map(|i| {
                let t = self.tier.get(i).copied().unwrap_or(0);
                tiers.binary_search(&t).unwrap_or(0) as u32
            })
            .collect();
        // digits: per group, `nd` (slots not within the top t choices, t = 1..K) and for
        // MinUnassigned a leading `unassigned` digit; then the lottery tie-break
        let big_k = match self.policy {
            Policy::MinUnassigned => k.saturating_sub(1),
            Policy::RankMaximal => k,
        };
        let lead = usize::from(self.policy == Policy::MinUnassigned);
        let per = lead + big_k;
        let mut maxes: Vec<Cost> = Vec::with_capacity(tiers.len() * per + 1);
        for g in 0..tiers.len() {
            let slots: Cost = (0..n).filter(|&i| group[i] as usize == g).map(|i| demand[i] as Cost).sum();
            maxes.extend(core::iter::repeat_n(slots, per));
        }
        let tie = !self.strict_lottery && k > 0 && n > 1;
        if tie {
            let t: Cost = (0..n).map(|i| demand[i] as Cost * (n as Cost - pos[i] as Cost) * k as Cost).sum();
            maxes.push(t);
        }
        let w = flow::layer_weights(&maxes)?;
        let tie_w = if tie { w[w.len() - 1] } else { 0 };
        let mut arcs = Vec::with_capacity(n);
        let mut rank = Vec::with_capacity(n);
        let mut missing_cost = Vec::with_capacity(n);
        for i in 0..n {
            let base = group[i] as usize * per;
            let wu = if lead == 1 { w[base] } else { 0 };
            let nd = &w[base + lead..base + per];
            let draw = (n as Cost - pos[i] as Cost) * tie_w;
            let slot = |r: usize| -> Cost { nd[..r.min(big_k)].iter().sum::<Cost>() + draw * r as Cost };
            let (mut a, mut rk) = (Vec::new(), Vec::new());
            for (r, &j) in self.prefs[i].iter().enumerate() {
                if forb[i].contains(&j) || fixed[i].contains(&j) {
                    continue;
                }
                a.push((j, slot(r)));
                rk.push(r as u32);
            }
            arcs.push(a);
            rank.push(rk);
            missing_cost.push(wu + nd.iter().sum::<Cost>() + draw * k as Cost);
        }
        let net = flow::Instance { demand, cap, arcs, missing_cost, load_step: 0 };
        flow::check_shape(&net)?;
        Ok(Compiled { net, k, rank, fixed, pos, tiers, group })
    }
}

/// Counts of any assignment (per person: its places, fixed ones included).
pub fn summarize(inst: &Instance, assign: &[Vec<u32>]) -> Summary {
    let (n, m) = (inst.prefs.len(), inst.cap.len());
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    let mut tiers: Vec<u32> = if inst.tier.is_empty() { vec![0] } else { inst.tier.clone() };
    tiers.sort_unstable();
    tiers.dedup();
    let (_, fixed) = inst.per_person();
    let mut s = Summary {
        by_rank: vec![0; k],
        load: vec![0; m],
        by_tier: tiers.iter().map(|&t| (t, vec![0; k], 0)).collect(),
        ..Summary::default()
    };
    for i in 0..n {
        let g = tiers.binary_search(&inst.tier.get(i).copied().unwrap_or(0)).unwrap_or(0);
        let a = assign.get(i).map(Vec::as_slice).unwrap_or(&[]);
        for &j in a {
            if let Some(l) = s.load.get_mut(j as usize) {
                *l += 1;
            }
            if fixed[i].contains(&j) {
                s.fixed += 1;
            } else if let Some(r) = inst.prefs[i].iter().position(|&x| x == j) {
                s.by_rank[r] += 1;
                s.by_tier[g].1[r] += 1;
            } else {
                s.other += 1;
            }
        }
        let need = inst.demand_of(i) as usize;
        let short = need.saturating_sub(a.len()) as u32;
        s.unassigned += short;
        s.by_tier[g].2 += short;
    }
    s
}

/// Solve: the best assignment for the policy, with its certificate.
pub fn solve(inst: &Instance) -> Result<Outcome, String> {
    let c = inst.compile()?;
    let mut st = State::new(&c.net);
    st.route_all();
    if inst.strict_lottery {
        let mut order: Vec<usize> = (0..c.pos.len()).collect();
        order.sort_by_key(|&i| c.pos[i]);
        for p in order {
            if c.net.demand[p] == 1 {
                let arcs = st.arcs(p);
                // arcs are in order of preference; try those better than the current one
                let better: Vec<usize> = arcs.clone().take_while(|&a| !st.is_used(a)).collect();
                st.improve(p, &better);
            }
            st.freeze(p);
        }
    }
    let sol = st.finish();
    Ok(outcome(inst, &c, &sol))
}

fn outcome(inst: &Instance, c: &Compiled, sol: &flow::Solution) -> Outcome {
    let n = inst.prefs.len();
    let assign: Vec<Vec<u32>> = (0..n)
        .map(|i| {
            let mut a = c.fixed[i].clone();
            a.extend(sol.assign[i].iter().copied());
            a
        })
        .collect();
    let summary = summarize(inst, &assign);
    let (forb, _) = inst.per_person();
    let mut unfilled = Vec::new();
    for (i, &x) in sol.missing.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let forbidden = inst.prefs[i].iter().filter(|&&j| forb[i].contains(&j)).count() as u32;
        let full = c.net.arcs[i]
            .iter()
            .filter(|(j, _)| !assign[i].contains(j) && summary.load[*j as usize] >= inst.cap[*j as usize])
            .count() as u32;
        unfilled.push(flow::Unfilled { person: i as u32, missing: x, forbidden, full });
    }
    Outcome { assign, summary, unfilled, cost: sol.cost, potentials: sol.potentials.clone() }
}

/// Check a claimed assignment (per person: its places, fixed ones included, in any order)
/// against the problem and a certificate (`potentials`, and the claimed `cost` when given).
/// `Ok` proves that no assignment is better under the instance's policy, groups and
/// lottery; with `strict_lottery` the proof covers groups and policy (the strict draw order
/// is reproducible by solving again).
pub fn verify(inst: &Instance, assign: &[Vec<u32>], potentials: &[Cost], cost: Option<Cost>) -> Result<(), Why> {
    let c = inst.compile().map_err(Why)?;
    let n = inst.prefs.len();
    if assign.len() != n {
        return Err(Why(format!("assignment for {} people, the problem has {n}", assign.len())));
    }
    let (forb, _) = inst.per_person();
    let mut net_assign = Vec::with_capacity(n);
    let mut missing = Vec::with_capacity(n);
    for i in 0..n {
        let a = &assign[i];
        for &j in &c.fixed[i] {
            if !a.contains(&j) {
                return Err(Why(format!("person {i}: fixed place {j} is missing")));
            }
        }
        let rest: Vec<u32> = a.iter().copied().filter(|j| !c.fixed[i].contains(j)).collect();
        if rest.len() + c.fixed[i].len() != a.len() {
            return Err(Why(format!("person {i}: a fixed place twice")));
        }
        for &j in &rest {
            if forb[i].contains(&j) {
                return Err(Why(format!("person {i}: place {j} is forbidden")));
            }
            if !inst.prefs[i].contains(&j) {
                return Err(Why(format!("person {i}: place {j} is not one of the choices")));
            }
        }
        if rest.len() > c.net.demand[i] as usize {
            return Err(Why(format!("person {i}: {} places, needs {}", a.len(), inst.demand_of(i))));
        }
        missing.push(c.net.demand[i] - rest.len() as u32);
        net_assign.push(rest);
    }
    crate::check::verify(&c.net, &net_assign, &missing, potentials)?;
    if let Some(claimed) = cost {
        let real = flow::cost_of(&c.net, &net_assign, &missing);
        if real != claimed {
            return Err(Why(format!("the certificate's cost is {claimed}, this assignment costs {real}")));
        }
    }
    Ok(())
}

fn start(inst: &Instance) -> (Vec<Vec<u32>>, Vec<u32>, Vec<u32>) {
    let n = inst.prefs.len();
    let mut asg = vec![Vec::new(); n];
    let mut left = inst.cap.clone();
    for &(i, j) in &inst.fixed {
        asg[i as usize].push(j);
        left[j as usize] = left[j as usize].saturating_sub(1);
    }
    let need = (0..n).map(|i| inst.demand_of(i).saturating_sub(asg[i].len() as u32)).collect();
    (asg, left, need)
}

/// The usual school method ("Boston"): everyone's 1st choice first, in priority order
/// (group, then draw) while seats last; then 2nd choices into the seats left; and so on.
pub fn boston(inst: &Instance) -> Vec<Vec<u32>> {
    let (mut asg, mut left, mut need) = start(inst);
    let (forb, _) = inst.per_person();
    let order = inst.priority_order();
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    for r in 0..k {
        for &i in &order {
            let Some(&j) = inst.prefs[i].get(r) else { continue };
            if need[i] > 0 && !forb[i].contains(&j) && !asg[i].contains(&j) && left[j as usize] > 0 {
                asg[i].push(j);
                left[j as usize] -= 1;
                need[i] -= 1;
            }
        }
    }
    asg
}

/// Serial dictatorship (random serial dictatorship with the draw as the order): in
/// priority order, each person takes the best choices that still have seats. Nobody gains
/// by misreporting their preferences under it.
pub fn serial_dictatorship(inst: &Instance) -> Vec<Vec<u32>> {
    let (mut asg, mut left, mut need) = start(inst);
    let (forb, _) = inst.per_person();
    for i in inst.priority_order() {
        for &j in &inst.prefs[i] {
            if need[i] == 0 {
                break;
            }
            if !forb[i].contains(&j) && !asg[i].contains(&j) && left[j as usize] > 0 {
                asg[i].push(j);
                left[j as usize] -= 1;
                need[i] -= 1;
            }
        }
    }
    asg
}
