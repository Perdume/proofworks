//! Shared test helpers: a seeded generator and exhaustive enumeration of small answers.
#![allow(dead_code)]

use choicealloc::flow::{self, Cost};
use choicealloc::prefs::{self, Instance, Policy};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            v.swap(i, j);
        }
    }
}

/// Every feasible answer of a flow instance: (places per person, unmet per person).
pub fn enumerate_flow(inst: &flow::Instance) -> Vec<(Vec<Vec<u32>>, Vec<u32>)> {
    let n = inst.demand.len();
    let mut opts: Vec<Vec<(Vec<u32>, u32)>> = Vec::new();
    for i in 0..n {
        let k = inst.arcs[i].len();
        let mut o = Vec::new();
        for mask in 0u32..(1 << k) {
            let c = mask.count_ones();
            if c <= inst.demand[i] {
                o.push((
                    (0..k).filter(|b| mask >> b & 1 == 1).map(|b| inst.arcs[i][b].0).collect(),
                    inst.demand[i] - c,
                ));
            }
        }
        opts.push(o);
    }
    let mut out = Vec::new();
    let mut idx = vec![0usize; n];
    loop {
        let a: Vec<Vec<u32>> = (0..n).map(|i| opts[i][idx[i]].0.clone()).collect();
        let ms: Vec<u32> = (0..n).map(|i| opts[i][idx[i]].1).collect();
        let mut load = vec![0u32; inst.cap.len()];
        for x in &a {
            for &j in x {
                load[j as usize] += 1;
            }
        }
        if load.iter().zip(&inst.cap).all(|(l, c)| l <= c) {
            out.push((a, ms));
        }
        let mut k = 0;
        loop {
            if k == n {
                return out;
            }
            idx[k] += 1;
            if idx[k] < opts[k].len() {
                break;
            }
            idx[k] = 0;
            k += 1;
        }
    }
}

/// Every feasible assignment of a choice problem (fixed places first, then any subset of
/// the allowed choices up to the demand), written without the library's network.
pub fn enumerate_prefs(inst: &Instance) -> Vec<Vec<Vec<u32>>> {
    let n = inst.prefs.len();
    let demand = |i: usize| if inst.demand.is_empty() { 1 } else { inst.demand[i] };
    let mut opts: Vec<Vec<Vec<u32>>> = Vec::new();
    for i in 0..n {
        let fixed: Vec<u32> = inst.fixed.iter().filter(|f| f.0 as usize == i).map(|f| f.1).collect();
        let free: Vec<u32> = inst.prefs[i]
            .iter()
            .copied()
            .filter(|&j| !fixed.contains(&j) && !inst.forbid.contains(&(i as u32, j)))
            .collect();
        let room = demand(i) as usize - fixed.len();
        let mut o = Vec::new();
        for mask in 0u32..(1 << free.len()) {
            if mask.count_ones() as usize <= room {
                let mut a = fixed.clone();
                a.extend((0..free.len()).filter(|b| mask >> b & 1 == 1).map(|b| free[b]));
                o.push(a);
            }
        }
        opts.push(o);
    }
    let mut out = Vec::new();
    let mut idx = vec![0usize; n];
    loop {
        let a: Vec<Vec<u32>> = (0..n).map(|i| opts[i][idx[i]].clone()).collect();
        let mut load = vec![0u32; inst.cap.len()];
        for x in &a {
            for &j in x {
                load[j as usize] += 1;
            }
        }
        if load.iter().zip(&inst.cap).all(|(l, c)| l <= c) {
            out.push(a);
        }
        let mut k = 0;
        loop {
            if k == n {
                return out;
            }
            idx[k] += 1;
            if idx[k] < opts[k].len() {
                break;
            }
            idx[k] = 0;
            k += 1;
        }
    }
}

/// The objective of an assignment straight from its definition, as a vector compared
/// lexicographically: per priority group (smaller first) the policy counts, then the
/// lottery tie-break Σ (n − position) × rank (unassigned = k). Fixed places do not count.
pub fn objective(inst: &Instance, a: &[Vec<u32>], with_tie: bool) -> Vec<i64> {
    let n = inst.prefs.len();
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    let demand = |i: usize| if inst.demand.is_empty() { 1 } else { inst.demand[i] } as usize;
    let pos = inst.positions();
    let mut tiers: Vec<u32> = if inst.tier.is_empty() { vec![0] } else { inst.tier.clone() };
    tiers.sort_unstable();
    tiers.dedup();
    let mut v = Vec::new();
    let mut tie = 0i64;
    for &t in &tiers {
        // ranks of every slot of the group (k for an unmet slot)
        let mut ranks = Vec::new();
        for i in 0..n {
            if inst.tier.get(i).copied().unwrap_or(0) != t {
                continue;
            }
            let fixed = inst.fixed.iter().filter(|f| f.0 as usize == i).count();
            let mut got = 0;
            for &j in &a[i] {
                if inst.fixed.contains(&(i as u32, j)) {
                    continue;
                }
                let r = inst.prefs[i].iter().position(|&x| x == j).expect("a choice");
                ranks.push(r);
                tie += (n - pos[i] as usize) as i64 * r as i64;
                got += 1;
            }
            for _ in got + fixed..demand(i) {
                ranks.push(k);
                tie += (n - pos[i] as usize) as i64 * k as i64;
            }
        }
        let not_top = |t: usize| ranks.iter().filter(|&&r| r >= t).count() as i64;
        match inst.policy {
            Policy::MinUnassigned => {
                v.push(not_top(k));
                for t in 1..k {
                    v.push(not_top(t));
                }
            }
            Policy::RankMaximal => {
                for t in 1..=k {
                    v.push(not_top(t));
                }
            }
        }
    }
    if with_tie {
        v.push(tie);
    }
    v
}

/// Rank of each person's single place in draw order (k when unassigned, k + 1 when fixed).
pub fn draw_ranks(inst: &Instance, a: &[Vec<u32>]) -> Vec<usize> {
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    let pos = inst.positions();
    let mut order: Vec<usize> = (0..inst.prefs.len()).collect();
    order.sort_by_key(|&i| pos[i]);
    order
        .iter()
        .map(|&i| match a[i].first() {
            None => k,
            Some(&j) => inst.prefs[i].iter().position(|&x| x == j).unwrap_or(k + 1),
        })
        .collect()
}

/// A random small choice problem.
pub fn tiny_prefs(r: &mut Rng, n: usize, m: usize, kmax: usize, extras: bool) -> Instance {
    let mut inst = Instance { cap: (0..m).map(|_| r.below(3) as u32).collect(), ..Instance::default() };
    for _ in 0..n {
        let mut places: Vec<u32> = (0..m as u32).collect();
        r.shuffle(&mut places);
        let k = r.below(kmax.min(m) as u64 + 1) as usize;
        inst.prefs.push(places[..k].to_vec());
    }
    inst.policy = if r.below(2) == 0 { Policy::MinUnassigned } else { Policy::RankMaximal };
    if extras {
        if r.below(3) == 0 {
            inst.tier = (0..n).map(|_| r.below(3) as u32 * 5).collect();
        }
        if r.below(2) == 0 {
            let mut l: Vec<u32> = (0..n as u32).collect();
            r.shuffle(&mut l);
            inst.lottery = l;
        }
        if r.below(3) == 0 {
            inst.demand = (0..n).map(|_| 1 + r.below(2) as u32).collect();
        }
        for i in 0..n {
            if r.below(6) == 0 {
                let j = r.below(m as u64) as u32;
                let cap_left = inst.cap[j as usize] > inst.fixed.iter().filter(|f| f.1 == j).count() as u32;
                let d = if inst.demand.is_empty() { 1 } else { inst.demand[i] };
                if cap_left && d > inst.fixed.iter().filter(|f| f.0 == i as u32).count() as u32 {
                    inst.fixed.push((i as u32, j));
                }
            }
            if r.below(5) == 0 && !inst.prefs[i].is_empty() {
                let j = r.pick(&inst.prefs[i]);
                if !inst.fixed.contains(&(i as u32, j)) {
                    inst.forbid.push((i as u32, j));
                }
            }
        }
    }
    inst
}

/// Policy objective of a prefs answer through the library's compiled network, for oracles.
pub fn net_cost(inst: &Instance, a: &[Vec<u32>]) -> Cost {
    let c = inst.compile().unwrap();
    let mut net_a = Vec::new();
    let mut missing = Vec::new();
    for (i, x) in a.iter().enumerate() {
        let rest: Vec<u32> = x.iter().copied().filter(|j| !c.fixed[i].contains(j)).collect();
        missing.push(c.net.demand[i] - rest.len() as u32);
        net_a.push(rest);
    }
    flow::cost_of(&c.net, &net_a, &missing)
}

pub fn solve_ok(inst: &Instance) -> prefs::Outcome {
    prefs::solve(inst).unwrap_or_else(|e| panic!("{e}: {inst:?}"))
}
