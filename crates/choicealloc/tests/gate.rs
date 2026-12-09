//! The choicealloc gate: exhaustive enumeration, three independent optimum oracles
//! (Hungarian and MaxSAT from the probes' Python, satkit MaxSAT in process), the
//! certificate checker against corrupted claims, determinism, speed and weight headroom.

mod common;

use std::time::{Duration, Instant};

use choicealloc::cert::Certificate;
use choicealloc::flow::{self, Cost};
use choicealloc::json::{self, Value};
use choicealloc::pairs::{self, Scores};
use choicealloc::prefs::{self, Instance, Policy};
use common::*;
use satkit::encode::at_most_k;
use satkit::maxsat::{self, Hooks, Options, Outcome};
use satkit::{ClauseSink, Lit};

fn count(name: &str) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}

// ---------------------------------------------------------------- flow, by enumeration

fn tiny_flow(r: &mut Rng, case: usize) -> flow::Instance {
    let n = 1 + r.below(4) as usize;
    let m = 1 + r.below(4) as usize;
    let mut inst = flow::Instance {
        demand: (0..n).map(|_| r.below(3) as u32).collect(),
        cap: (0..m).map(|_| r.below(3) as u32).collect(),
        arcs: vec![],
        missing_cost: (0..n).map(|_| r.below(20) as Cost).collect(),
        load_step: if case % 3 == 0 { r.below(4) as Cost } else { 0 },
    };
    for _ in 0..n {
        let mut a = vec![];
        let mut places: Vec<u32> = (0..m as u32).collect();
        r.shuffle(&mut places);
        for j in places {
            if r.below(3) > 0 {
                a.push((j, r.below(15) as Cost));
            }
        }
        inst.arcs.push(a);
    }
    inst
}

/// Potentials moved by one at a node with a tight arc in the direction that breaks it.
fn tight_moves(inst: &flow::Instance, sol: &flow::Solution) -> Vec<(usize, Cost)> {
    let (n, m) = (inst.demand.len(), inst.cap.len());
    let (s, t) = (n + m, n + m + 1);
    let pi = &sol.potentials;
    let mut arcs: Vec<(usize, usize, Cost)> = Vec::new(); // residual arcs u → v with cost
    let mut load = vec![0u32; m];
    for i in 0..n {
        if inst.demand[i] > 0 {
            arcs.push((i, s, 0));
        }
        for &(j, c) in &inst.arcs[i] {
            if sol.assign[i].contains(&j) {
                arcs.push((n + j as usize, i, -c));
                load[j as usize] += 1;
            } else {
                arcs.push((i, n + j as usize, c));
            }
        }
        if sol.missing[i] < inst.demand[i] {
            arcs.push((i, t, inst.missing_cost[i]));
        }
        if sol.missing[i] > 0 {
            arcs.push((t, i, -inst.missing_cost[i]));
        }
    }
    for j in 0..m {
        if load[j] > 0 {
            arcs.push((t, n + j, -inst.load_step * (load[j] as Cost - 1)));
        }
        if load[j] < inst.cap[j] {
            arcs.push((n + j, t, inst.load_step * load[j] as Cost));
        }
    }
    let mut out = Vec::new();
    for (u, v, c) in arcs {
        if c + pi[u] - pi[v] == 0 {
            out.push((v, 1)); // raising π(v) makes u → v negative
            out.push((u, -1)); // lowering π(u) too
        }
    }
    out
}

#[test]
fn flow_tiny_against_enumeration() {
    let cases = count("CHOICEALLOC_TINY").max(3000);
    let mut r = Rng(7);
    let (mut worse, mut over, mut moved) = (0, 0, 0);
    for case in 0..cases {
        let inst = tiny_flow(&mut r, case);
        let sol = flow::solve(&inst).unwrap();
        let all = enumerate_flow(&inst);
        let best = all.iter().map(|(a, m)| flow::cost_of(&inst, a, m)).min().unwrap();
        assert_eq!(sol.cost, best, "case {case}: {inst:?} {sol:?}");
        assert_eq!(flow::cost_of(&inst, &sol.assign, &sol.missing), sol.cost);
        flow::verify(&inst, &sol.assign, &sol.missing, &sol.potentials)
            .unwrap_or_else(|w| panic!("case {case}: {w} {inst:?} {sol:?}"));
        for (a, ms) in &all {
            let c = flow::cost_of(&inst, a, ms);
            if flow::verify(&inst, a, ms, &sol.potentials).is_ok() {
                assert_eq!(c, best, "case {case}: a worse answer accepted");
            } else {
                assert!(c > best || (a, ms) != (&sol.assign, &sol.missing));
                worse += usize::from(c > best);
            }
        }
        // one more person in a full place
        for (i, a) in sol.assign.iter().enumerate() {
            if let Some(&(j, _)) = inst.arcs[i].iter().find(|(j, _)| {
                !a.contains(j) && sol.assign.iter().filter(|x| x.contains(j)).count() as u32 >= inst.cap[*j as usize]
            }) {
                if sol.missing[i] > 0 {
                    let (mut a2, mut m2) = (sol.assign.clone(), sol.missing.clone());
                    a2[i].push(j);
                    m2[i] -= 1;
                    assert!(
                        flow::verify(&inst, &a2, &m2, &sol.potentials).is_err(),
                        "case {case}: over capacity accepted"
                    );
                    over += 1;
                }
            }
        }
        // a potential moved by one across a tight arc
        for (v, d) in tight_moves(&inst, &sol).into_iter().take(4) {
            let mut p = sol.potentials.clone();
            p[v] += d;
            assert!(
                flow::verify(&inst, &sol.assign, &sol.missing, &p).is_err(),
                "case {case}: moved potential accepted"
            );
            moved += 1;
        }
    }
    println!(
        "flow tiny: {cases} networks = enumeration; refused {worse} worse answers, {over} over capacity, {moved} moved potentials"
    );
}

// ---------------------------------------------------------------- choices, by enumeration

#[test]
fn choices_tiny_against_enumeration() {
    let cases = count("CHOICEALLOC_TINY").max(4000);
    let mut r = Rng(11);
    let mut strict = 0;
    for case in 0..cases {
        let n = 1 + r.below(5) as usize;
        let m = 1 + r.below(3) as usize;
        let mut inst = tiny_prefs(&mut r, n, m, 3, true);
        inst.strict_lottery = case % 4 == 3 && inst.demand.is_empty();
        let out = solve_ok(&inst);
        let all = enumerate_prefs(&inst);
        let tie = !inst.strict_lottery;
        let best = all.iter().map(|a| objective(&inst, a, tie)).min().unwrap();
        assert_eq!(objective(&inst, &out.assign, tie), best, "case {case}: {inst:?} {out:?}");
        assert_eq!(prefs::summarize(&inst, &out.assign), out.summary);
        prefs::verify(&inst, &out.assign, &out.potentials, Some(out.cost))
            .unwrap_or_else(|w| panic!("case {case}: {w} {inst:?}"));
        if inst.strict_lottery {
            strict += 1;
            let pol = objective(&inst, &out.assign, false);
            let first =
                all.iter().filter(|a| objective(&inst, a, false) == pol).map(|a| draw_ranks(&inst, a)).min().unwrap();
            assert_eq!(draw_ranks(&inst, &out.assign), first, "case {case} strict: {inst:?} {out:?}");
        }
        for a in &all {
            if prefs::verify(&inst, a, &out.potentials, None).is_ok() {
                assert_eq!(objective(&inst, a, tie), best, "case {case}: a worse answer accepted");
            }
        }
        // the unfilled report: every choice not given is forbidden or full
        for u in &out.unfilled {
            let i = u.person as usize;
            let k = inst.prefs[i].iter().filter(|j| !out.assign[i].contains(j)).count() as u32;
            assert_eq!(u.forbidden + u.full, k, "case {case}: unfilled reasons {u:?}");
        }
    }
    println!(
        "choices tiny: {cases} problems = enumeration (groups, draws, fixed, forbidden, demand 2; {strict} strict draws)"
    );
}

/// Many people with the same choices and few seats: the strict draw order decides a lot.
#[test]
fn strict_lottery_against_enumeration_with_ties() {
    let mut r = Rng(23);
    let (mut differ, cases) = (0, 1500);
    for case in 0..cases {
        let n = 3 + r.below(5) as usize;
        let m = 2 + r.below(2) as usize;
        let lists: Vec<Vec<u32>> = (0..2)
            .map(|_| {
                let mut p: Vec<u32> = (0..m as u32).collect();
                r.shuffle(&mut p);
                p.truncate(1 + r.below(m as u64) as usize);
                p
            })
            .collect();
        let mut inst = Instance {
            cap: (0..m).map(|_| 1 + r.below(2) as u32).collect(),
            prefs: (0..n).map(|_| lists[r.below(2) as usize].clone()).collect(),
            policy: if case % 2 == 0 { Policy::MinUnassigned } else { Policy::RankMaximal },
            ..Instance::default()
        };
        let mut l: Vec<u32> = (0..n as u32).collect();
        r.shuffle(&mut l);
        inst.lottery = l;
        if case % 3 == 0 {
            inst.tier = (0..n).map(|_| r.below(2) as u32).collect();
        }
        let soft = solve_ok(&inst);
        inst.strict_lottery = true;
        let out = solve_ok(&inst);
        let all = enumerate_prefs(&inst);
        let pol = all.iter().map(|a| objective(&inst, a, false)).min().unwrap();
        assert_eq!(objective(&inst, &out.assign, false), pol, "case {case}");
        let first =
            all.iter().filter(|a| objective(&inst, a, false) == pol).map(|a| draw_ranks(&inst, a)).min().unwrap();
        assert_eq!(draw_ranks(&inst, &out.assign), first, "case {case}: {inst:?} {out:?}");
        prefs::verify(&inst, &out.assign, &out.potentials, Some(out.cost)).unwrap();
        differ += usize::from(draw_ranks(&inst, &soft.assign) != first);
    }
    println!(
        "strict draw: {cases} tied problems = enumeration; the tie-break layer differs from the strict order in {differ}"
    );
}

// ---------------------------------------------------------------- probe oracles

fn corpus(name: &str) -> Vec<Value> {
    let p = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let text = std::env::var("CHOICEALLOC_CORPUS")
        .ok()
        .filter(|_| name.starts_with("hungarian"))
        .map_or_else(|| std::fs::read_to_string(&p).unwrap(), |f| std::fs::read_to_string(f).unwrap());
    text.lines().map(|l| json::parse(l).unwrap()).collect()
}

fn nums(v: &Value) -> Vec<u32> {
    v.as_arr().unwrap().iter().map(|x| x.as_u32().unwrap()).collect()
}

fn pairs_of(v: &Value) -> Vec<(u32, u32)> {
    v.as_arr()
        .unwrap()
        .iter()
        .map(|p| (p.as_arr().unwrap()[0].as_u32().unwrap(), p.as_arr().unwrap()[1].as_u32().unwrap()))
        .collect()
}

fn policy_of(v: &Value) -> Policy {
    match v.get("policy") {
        Some(Value::Str(s)) => Policy::parse(s).unwrap(),
        _ => panic!("policy"),
    }
}

fn values(v: &Value) -> Vec<i64> {
    v.get("value").unwrap().as_arr().unwrap().iter().map(|x| x.as_i128().unwrap() as i64).collect()
}

#[test]
fn hungarian_oracle() {
    let rows = corpus("hungarian-200.jsonl");
    for (k, row) in rows.iter().enumerate() {
        let inst = Instance {
            cap: nums(row.get("cap").unwrap()),
            prefs: row.get("prefs").unwrap().as_arr().unwrap().iter().map(nums).collect(),
            fixed: pairs_of(row.get("fixed").unwrap()),
            forbid: pairs_of(row.get("forbid").unwrap()),
            policy: policy_of(row),
            ..Instance::default()
        };
        let out = solve_ok(&inst);
        assert_eq!(objective(&inst, &out.assign, false), values(row), "case {k}: Kuhn-Munkres optimum differs");
        prefs::verify(&inst, &out.assign, &out.potentials, Some(out.cost)).unwrap();
    }
    println!("oracle Hungarian (p31_alloc.hungarian): {}/{} policy values equal", rows.len(), rows.len());
}

#[test]
fn maxsat_oracle() {
    let rows = corpus("maxsat-40.jsonl");
    let mut proved = 0;
    for (k, row) in rows.iter().enumerate() {
        if row.get("proved") != Some(&Value::Bool(true)) {
            continue;
        }
        proved += 1;
        let inst = Instance {
            cap: nums(row.get("cap").unwrap()),
            prefs: row.get("prefs").unwrap().as_arr().unwrap().iter().map(nums).collect(),
            policy: policy_of(row),
            ..Instance::default()
        };
        let out = solve_ok(&inst);
        assert_eq!(objective(&inst, &out.assign, false), values(row), "case {k}: MaxSAT optimum differs");
    }
    assert!(proved >= rows.len() * 9 / 10);
    println!("oracle MaxSAT (p31_alloc.wcnf + satkit CLI): {proved}/{} proved optima equal", rows.len());
}

/// The objective written as weighted partial MaxSAT straight from its definition (no
/// network), solved by satkit in process: x[i][r] = person i gets choice r (demand 1).
fn maxsat_choices(inst: &Instance) -> Vec<Vec<u32>> {
    let n = inst.prefs.len();
    let m = inst.cap.len();
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    let pos = inst.positions();
    let mut tiers: Vec<u32> = if inst.tier.is_empty() { vec![0] } else { inst.tier.clone() };
    tiers.sort_unstable();
    tiers.dedup();
    let free = |i: usize| -> bool { !inst.fixed.iter().any(|f| f.0 as usize == i) };
    // digit weights from the least significant: tie, then per group (last group first)
    let per = match inst.policy {
        Policy::MinUnassigned => k.max(1),
        Policy::RankMaximal => k,
    };
    let people = (0..n).filter(|&i| free(i)).count() as u64;
    let mut w_tie = 1u64;
    let tie_max: u64 = (0..n).filter(|&i| free(i)).map(|i| (n as u64 - pos[i] as u64) * k as u64).sum();
    let mut unit = tie_max + 1; // weight of the lowest policy digit
    let mut digit = vec![vec![0u64; per]; tiers.len()];
    for g in (0..tiers.len()).rev() {
        for d in (0..per).rev() {
            digit[g][d] = unit;
            unit = unit * (people + 1);
        }
    }
    if k == 0 || n <= 1 {
        w_tie = 0;
    }
    let cost = |i: usize, r: usize| -> u64 {
        // r = k means unassigned
        let g = tiers.binary_search(&inst.tier.get(i).copied().unwrap_or(0)).unwrap();
        let mut c = w_tie * (n as u64 - pos[i] as u64) * r as u64;
        match inst.policy {
            Policy::MinUnassigned => {
                if r == k {
                    c += digit[g][0];
                }
                for t in 1..k {
                    if r >= t {
                        c += digit[g][t];
                    }
                }
            }
            Policy::RankMaximal => {
                for t in 1..=k {
                    if r >= t {
                        c += digit[g][t - 1];
                    }
                }
            }
        }
        c
    };
    let mut w = satkit::Wcnf::new();
    let mut x: Vec<Vec<Option<Lit>>> = vec![vec![]; n];
    let mut seats: Vec<Vec<Lit>> = vec![vec![]; m];
    let mut cap = inst.cap.clone();
    for &(_, j) in &inst.fixed {
        cap[j as usize] -= 1;
    }
    for i in 0..n {
        if !free(i) {
            continue;
        }
        let mut row = Vec::new();
        let mut lits = Vec::new();
        for (r, &j) in inst.prefs[i].iter().enumerate() {
            if inst.forbid.contains(&(i as u32, j)) {
                row.push(None);
                continue;
            }
            let v = w.new_var().pos();
            row.push(Some(v));
            lits.push(v);
            seats[j as usize].push(v);
            let c = cost(i, r);
            if c > 0 {
                w.add_soft(&[!v], c);
            }
        }
        // at most one choice; no choice costs the unassigned weight
        at_most_k(&mut w, &lits, 1);
        let c = cost(i, k);
        if c > 0 {
            w.add_soft(&lits, c);
        }
        x[i] = row;
    }
    for j in 0..m {
        at_most_k(&mut w, &seats[j], cap[j] as usize);
    }
    let res = maxsat::solve(&w, &Options::default(), &mut Hooks::default());
    assert_eq!(res.outcome, Outcome::Optimum);
    (0..n)
        .map(|i| {
            let mut a: Vec<u32> = inst.fixed.iter().filter(|f| f.0 as usize == i).map(|f| f.1).collect();
            for (r, v) in x[i].iter().enumerate() {
                if let Some(v) = v {
                    if res.model[v.var().index()] {
                        a.push(inst.prefs[i][r]);
                    }
                }
            }
            a
        })
        .collect()
}

#[test]
fn maxsat_in_process_with_groups_and_draws() {
    let mut r = Rng(31);
    let cases = 300;
    for case in 0..cases {
        let n = 2 + r.below(7) as usize;
        let m = 1 + r.below(4) as usize;
        let mut inst = tiny_prefs(&mut r, n, m, 3, true);
        inst.demand.clear();
        inst.fixed.retain(|f| f.0 % 3 == 0);
        let mut taken = vec![0u32; m];
        inst.fixed.retain(|f| {
            taken[f.1 as usize] += 1;
            taken[f.1 as usize] <= inst.cap[f.1 as usize]
        });
        let mut seen = vec![false; n];
        inst.fixed.retain(|f| !std::mem::replace(&mut seen[f.0 as usize], true));
        let out = solve_ok(&inst);
        let sat = maxsat_choices(&inst);
        assert_eq!(objective(&inst, &out.assign, true), objective(&inst, &sat, true), "case {case}: {inst:?}");
    }
    println!(
        "oracle MaxSAT in process (objective written from its definition): {cases}/{cases} equal, groups and draws included"
    );
}

fn p35_scores(row: &Value) -> Scores {
    let rows: Vec<String> = row
        .get("rows")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .map(|x| match x {
            Value::Str(s) => s.clone(),
            _ => panic!(),
        })
        .collect();
    Scores {
        score: rows.iter().map(|s| s.chars().map(|c| c.to_digit(10)).collect()).collect(),
        cap: nums(row.get("cap").unwrap()),
        per: row.get("per").unwrap().as_u32().unwrap(),
        max_score: 3,
        even: false,
    }
}

/// The probe's objective: Y·[score 0] + (3 − score) per pair, Y = 4·I·r + 1.
fn p35_objective(s: &Scores, assign: &[Vec<u32>]) -> i128 {
    let y = 4 * s.score.len() as i128 * s.per as i128 + 1;
    let mut c = 0;
    for (i, a) in assign.iter().enumerate() {
        for &j in a {
            let x = s.score[i][j as usize].unwrap() as i128;
            c += if x == 0 { y } else { 0 } + 3 - x;
        }
    }
    c
}

fn panel_rules(s: &Scores, assign: &[Vec<u32>]) {
    let mut load = vec![0u32; s.cap.len()];
    for (i, a) in assign.iter().enumerate() {
        let mut b = a.clone();
        b.sort_unstable();
        b.dedup();
        assert_eq!(b.len(), a.len(), "person {i}: a reviewer twice");
        for &j in a {
            assert!(s.score[i][j as usize].is_some(), "person {i}: excluded reviewer {j}");
            load[j as usize] += 1;
        }
    }
    assert!(load.iter().zip(&s.cap).all(|(l, c)| l <= c), "over capacity");
}

#[test]
fn p35_cases() {
    let rows = corpus("p35.jsonl");
    let (mut small, mut large) = (0, 0);
    for row in &rows {
        let s = p35_scores(row);
        let t0 = Instant::now();
        let (net, sol, rep) = pairs::solve(&s).unwrap();
        let dt = t0.elapsed();
        flow::verify(&net, &sol.assign, &sol.missing, &sol.potentials).unwrap();
        panel_rules(&s, &sol.assign);
        let full = row.get("full") == Some(&Value::Bool(true));
        assert_eq!(rep.unfilled == 0, full);
        let ours = p35_objective(&s, &sol.assign);
        assert_eq!(ours, row.get("flow").unwrap().as_i128().unwrap(), "probe flow objective");
        match row.get("kind") {
            Some(Value::Str(k)) if k == "small" => {
                assert_eq!(row.get("proved"), Some(&Value::Bool(true)));
                assert_eq!(ours, row.get("maxsat").unwrap().as_i128().unwrap(), "MaxSAT optimum");
                small += 1;
            }
            _ => {
                let r = row.get("report").unwrap();
                assert_eq!(rep.unfilled as i128, r.get("unfilled").unwrap().as_i128().unwrap());
                assert_eq!(rep.zero as i128, r.get("zero").unwrap().as_i128().unwrap());
                assert_eq!(rep.total as i128, r.get("total").unwrap().as_i128().unwrap());
                assert!(rep.unfilled == 0 && rep.zero == 0);
                let g = pairs::report(&s, &pairs::greedy(&s, None));
                println!(
                    "p35 {}x{} per {}: unfilled 0, score-0 pairs 0, total {} in {:.1} ms; in-order greedy: unfilled {}, score-0 {}, total {}",
                    s.score.len(),
                    s.cap.len(),
                    s.per,
                    rep.total,
                    dt.as_secs_f64() * 1e3,
                    g.unfilled,
                    g.zero,
                    g.total
                );
                large += 1;
            }
        }
        // even loads as a last layer keep the first three layers
        let even = Scores { even: true, ..s.clone() };
        let (net2, sol2, rep2) = pairs::solve(&even).unwrap();
        flow::verify(&net2, &sol2.assign, &sol2.missing, &sol2.potentials).unwrap();
        assert_eq!((rep2.unfilled, rep2.zero, rep2.total), (rep.unfilled, rep.zero, rep.total));
        let squares = |l: &[u32]| l.iter().map(|&x| x as u64 * x as u64).sum::<u64>();
        assert!(squares(&rep2.load) <= squares(&rep.load));
    }
    assert_eq!((small, large), (8, 3));
    println!(
        "p35: 8/8 small cases = satkit MaxSAT optimum, 3 large cases = probe flow (no excluded pair, capacities kept, distinct reviewers)"
    );
}

#[test]
fn unfillable_person_is_named_with_reasons() {
    // r = 3, but person 0 may take only 2 reviewers (the rest are excluded)
    let mut score = vec![vec![Some(2u32); 5]; 6];
    score[0] = vec![Some(3), Some(1), None, None, None];
    let s = Scores { score, cap: vec![4; 5], per: 3, max_score: 3, even: false };
    let (net, sol, rep) = pairs::solve(&s).unwrap();
    assert_eq!(rep.unfilled, 1);
    let u = flow::unfilled(&net, &sol);
    assert_eq!(u, vec![flow::Unfilled { person: 0, missing: 1, forbidden: 3, full: 0 }]);
    // a full reviewer is reported as full
    let mut s2 = s.clone();
    s2.cap = vec![1, 4, 4, 4, 4];
    s2.score[1] = vec![Some(3), None, None, None, None];
    let (net2, sol2, _) = pairs::solve(&s2).unwrap();
    let u2 = flow::unfilled(&net2, &sol2);
    // person 1 may take reviewer 0 alone, which person 0 also wants: either way every
    // reviewer person 1 did not get is excluded or full
    let p1 = u2.iter().find(|u| u.person == 1).expect("person 1 is short");
    assert_eq!(p1.forbidden, 4);
    assert_eq!(p1.forbidden + p1.full + (3 - p1.missing), 5);
}

// ---------------------------------------------------------------- certificates

fn p31_like(n: usize, m: usize, tight: f64, seed: u64) -> Instance {
    let mut r = Rng(seed);
    let mut cap = vec![0u32; m];
    for k in 0..(n as f64 * tight) as usize {
        cap[k % m] += 1;
    }
    let w: Vec<f64> = (0..m).map(|k| 1.0 / ((k + 1) as f64).powf(0.8)).collect();
    let tot: f64 = w.iter().sum();
    let mut prefs = Vec::new();
    for _ in 0..n {
        let mut c: Vec<u32> = vec![];
        while c.len() < 3 {
            let mut x = (r.next() % 1_000_000) as f64 / 1e6 * tot;
            let mut j = 0;
            while x > w[j] && j + 1 < m {
                x -= w[j];
                j += 1;
            }
            if !c.contains(&(j as u32)) {
                c.push(j as u32);
            }
        }
        prefs.push(c);
    }
    let mut lottery: Vec<u32> = (0..n as u32).collect();
    r.shuffle(&mut lottery);
    Instance { cap, prefs, lottery, ..Instance::default() }
}

#[test]
fn certificates_refuse_corrupted_claims() {
    let (mut swaps, mut overs, mut moves) = (0, 0, 0);
    for seed in 0..40u64 {
        let mut inst = p31_like(60, 6, [0.8, 1.0, 1.2][seed as usize % 3], seed);
        inst.policy = if seed % 2 == 0 { Policy::MinUnassigned } else { Policy::RankMaximal };
        let out = solve_ok(&inst);
        let cert = Certificate::choices(&inst, out.cost, &out.potentials);
        let back = Certificate::from_json(&cert.to_json()).unwrap();
        assert_eq!(back, cert);
        let inst2 = back.choice_instance(inst.cap.clone(), inst.prefs.clone()).unwrap();
        assert_eq!(inst2, inst);
        prefs::verify(&inst2, &out.assign, &back.potentials, Some(back.cost)).unwrap();
        let best = net_cost(&inst, &out.assign);
        let n = inst.prefs.len();
        // two people swap places: refused unless still feasible and no worse (then not a corruption)
        for a in 0..n {
            for b in a + 1..n {
                if out.assign[a] == out.assign[b] {
                    continue;
                }
                let mut s = out.assign.clone();
                s.swap(a, b);
                let ok = prefs::verify(&inst, &s, &out.potentials, None).is_ok();
                let feasible = s.iter().enumerate().all(|(i, x)| x.iter().all(|j| inst.prefs[i].contains(j)));
                if ok {
                    assert!(feasible && net_cost(&inst, &s) == best, "seed {seed}: swap {a}<->{b} accepted");
                } else {
                    swaps += 1;
                }
            }
        }
        // a person into a full place
        let load = &out.summary.load;
        for i in 0..n {
            if let Some(&j) =
                inst.prefs[i].iter().find(|&&j| load[j as usize] >= inst.cap[j as usize] && !out.assign[i].contains(&j))
            {
                let mut s = out.assign.clone();
                s[i] = vec![j];
                assert!(prefs::verify(&inst, &s, &out.potentials, None).is_err());
                overs += 1;
            }
        }
        // potentials moved by one across a tight arc
        let c = inst.compile().unwrap();
        let mut net_a = Vec::new();
        let mut miss = Vec::new();
        for a in &out.assign {
            net_a.push(a.clone());
            miss.push(1 - a.len() as u32);
        }
        let sol = flow::Solution { assign: net_a, missing: miss, cost: out.cost, potentials: out.potentials.clone() };
        for (v, d) in tight_moves(&c.net, &sol).into_iter().step_by(7).take(30) {
            let mut p = out.potentials.clone();
            p[v] += d;
            assert!(prefs::verify(&inst, &out.assign, &p, None).is_err(), "seed {seed}: moved potential accepted");
            moves += 1;
        }
        // a wrong claimed cost
        assert!(prefs::verify(&inst, &out.assign, &out.potentials, Some(out.cost + 1)).is_err());
        // a certificate for other settings
        let mut other = inst.clone();
        other.policy = if inst.policy == Policy::MinUnassigned { Policy::RankMaximal } else { Policy::MinUnassigned };
        let _ = prefs::verify(&other, &out.assign, &out.potentials, Some(out.cost)); // may hold or not; must not panic
    }
    println!(
        "certificates: refused {swaps} swaps of two people, {overs} people put in a full place, {moves} potentials moved by one"
    );
}

#[test]
fn certificate_json_survives_mutation() {
    let inst = p31_like(30, 4, 1.0, 3);
    let out = solve_ok(&inst);
    let mut text = Certificate::choices(&inst, out.cost, &out.potentials).to_json().into_bytes();
    let mut r = Rng(5);
    for _ in 0..20_000 {
        let mut t = text.clone();
        for _ in 0..1 + r.below(4) {
            let k = r.below(t.len() as u64) as usize;
            match r.below(3) {
                0 => t[k] = r.next() as u8,
                1 => {
                    t.remove(k);
                }
                _ => t.insert(k, b"[]{}\",:0-9e"[r.below(11) as usize]),
            }
        }
        if let Ok(s) = std::str::from_utf8(&t) {
            if let Ok(c) = Certificate::from_json(s) {
                if let Ok(i2) = c.choice_instance(inst.cap.clone(), inst.prefs.clone()) {
                    let _ = prefs::verify(&i2, &out.assign, &c.potentials, Some(c.cost));
                }
            }
        }
        if r.below(1000) == 0 {
            text = Certificate::choices(&inst, out.cost, &out.potentials).to_json().into_bytes();
        }
    }
    let deep = "[".repeat(10_000);
    assert!(json::parse(&deep).is_err());
}

// ---------------------------------------------------------------- determinism, speed, size

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
}

fn render(inst: &Instance, out: &prefs::Outcome) -> String {
    let mut s = String::new();
    for a in &out.assign {
        s.push_str(&format!("{a:?}\n"));
    }
    s + &Certificate::choices(inst, out.cost, &out.potentials).to_json()
}

#[test]
fn same_input_same_bytes() {
    let inst = p31_like(1200, 40, 1.1, 99);
    let a = render(&inst, &solve_ok(&inst));
    let b = render(&inst, &solve_ok(&inst.clone()));
    assert_eq!(a, b);
    let mut strict = inst.clone();
    strict.strict_lottery = true;
    let c = render(&strict, &solve_ok(&strict));
    assert_eq!(c, render(&strict, &solve_ok(&strict)));
    // pinned: any change to the answer or the certificate of this input shows here
    let digest = format!("{:016x} {:016x}", fnv(a.as_bytes()), fnv(c.as_bytes()));
    println!("determinism: 1,200 x 40 answer and certificate digests {digest}");
    assert_eq!(digest, include_str!("data/digest-1200x40.txt").trim());
}

fn timed<T>(f: impl Fn() -> T) -> (T, Duration) {
    let mut best = Duration::MAX;
    let mut out = None;
    for _ in 0..3 {
        let t0 = Instant::now();
        out = Some(f());
        best = best.min(t0.elapsed());
    }
    (out.unwrap(), best)
}

#[test]
fn speed_and_weight_headroom() {
    let small = p31_like(1200, 40, 1.1, 99);
    let (out, t1) = timed(|| solve_ok(&small));
    prefs::verify(&small, &out.assign, &out.potentials, Some(out.cost)).unwrap();
    let big = p31_like(5000, 100, 1.0, 7);
    let (out2, t2) = timed(|| solve_ok(&big));
    prefs::verify(&big, &out2.assign, &out2.potentials, Some(out2.cost)).unwrap();
    let mut strict = small.clone();
    strict.strict_lottery = true;
    let (out3, t3) = timed(|| solve_ok(&strict));
    assert_eq!(objective(&strict, &out3.assign, false), objective(&small, &out.assign, false));
    println!(
        "speed: 1,200 x 40 in {:.1} ms (limit 50), 5,000 x 100 in {:.1} ms (limit 1000), strict draw 1,200 x 40 in {:.1} ms",
        t1.as_secs_f64() * 1e3,
        t2.as_secs_f64() * 1e3,
        t3.as_secs_f64() * 1e3
    );
    assert!(t1 < Duration::from_millis(50) && t2 < Duration::from_secs(1));
    // the brief's case: 1,200 people, 3 choices, tie-break layer; and three priority groups
    let c = small.compile().unwrap();
    let top = c.net.missing_cost.iter().max().unwrap();
    let mut grades = small.clone();
    grades.tier = (0..1200).map(|i| i % 3).collect();
    let cg = grades.compile().unwrap();
    let topg = cg.net.missing_cost.iter().max().unwrap();
    println!(
        "weights: 1,200 x 3 choices + tie-break needs 2^{:.1}, with 3 grade groups 2^{:.1} (i128 limit for one arc 2^{:.0})",
        (*top as f64).log2(),
        (*topg as f64).log2(),
        (flow::MAX_COST as f64).log2()
    );
    let o = solve_ok(&grades);
    prefs::verify(&grades, &o.assign, &o.potentials, Some(o.cost)).unwrap();
    // too many layers: refused in words, no overflow
    let mut huge = p31_like(1200, 40, 1.0, 1);
    huge.tier = (0..1200).map(|i| i % 12).collect();
    assert!(prefs::solve(&huge).unwrap_err().contains("너무 큰"));
}

#[test]
fn rank_maximal_meets_the_first_choice_bound() {
    // The most 1st choices possible is Σ_j min(capacity, people who chose j first), and
    // Boston's first round reaches it; RankMaximal must too.
    for (n, m, tight, seed) in [(300, 15, 1.0, 1u64), (600, 25, 1.0, 2), (1200, 40, 1.1, 3), (1200, 40, 0.8, 4)] {
        let mut inst = p31_like(n, m, tight, seed);
        let mut demand = vec![0u32; m];
        for p in &inst.prefs {
            demand[p[0] as usize] += 1;
        }
        let bound: u32 = (0..m).map(|j| demand[j].min(inst.cap[j])).sum();
        inst.policy = Policy::RankMaximal;
        let rm = solve_ok(&inst);
        let b = prefs::summarize(&inst, &prefs::boston(&inst));
        let sd = prefs::summarize(&inst, &prefs::serial_dictatorship(&inst));
        inst.policy = Policy::MinUnassigned;
        let mu = solve_ok(&inst);
        assert_eq!(rm.summary.by_rank[0], bound);
        assert_eq!(b.by_rank[0], bound);
        assert!(mu.summary.unassigned <= b.unassigned.min(sd.unassigned));
        assert!(rm.summary.unassigned <= b.unassigned);
        println!(
            "compare {n} x {m} at {:.0}%: min-unassigned {:?}+{} | rank-maximal {:?}+{} | Boston {:?}+{} | serial {:?}+{}",
            tight * 100.0,
            mu.summary.by_rank,
            mu.summary.unassigned,
            rm.summary.by_rank,
            rm.summary.unassigned,
            b.by_rank,
            b.unassigned,
            sd.by_rank,
            sd.unassigned
        );
    }
}

#[test]
fn malformed_instances_are_refused_not_panicking() {
    let mut r = Rng(77);
    for _ in 0..20_000 {
        let n = r.below(5) as usize;
        let m = r.below(4) as usize;
        let inst = flow::Instance {
            demand: (0..n + r.below(2) as usize).map(|_| r.below(4) as u32).collect(),
            cap: (0..m).map(|_| r.below(4) as u32).collect(),
            arcs: (0..n)
                .map(|_| (0..r.below(4)).map(|_| (r.below(m as u64 + 2) as u32, r.below(9) as Cost - 2)).collect())
                .collect(),
            missing_cost: (0..n).map(|_| r.below(9) as Cost - 1).collect(),
            load_step: r.below(3) as Cost - 1,
        };
        if let Ok(sol) = flow::solve(&inst) {
            flow::verify(&inst, &sol.assign, &sol.missing, &sol.potentials).unwrap();
        }
        let p = Instance {
            cap: (0..m).map(|_| r.below(3) as u32).collect(),
            prefs: (0..n).map(|_| (0..r.below(3)).map(|_| r.below(m as u64 + 1) as u32).collect()).collect(),
            fixed: (0..r.below(3)).map(|_| (r.below(n as u64 + 1) as u32, r.below(m as u64 + 1) as u32)).collect(),
            forbid: (0..r.below(3)).map(|_| (r.below(n as u64 + 1) as u32, r.below(m as u64 + 1) as u32)).collect(),
            demand: if r.below(2) == 0 { vec![] } else { (0..n).map(|_| r.below(3) as u32).collect() },
            strict_lottery: r.below(2) == 0,
            ..Instance::default()
        };
        if let Ok(o) = prefs::solve(&p) {
            prefs::verify(&p, &o.assign, &o.potentials, Some(o.cost)).unwrap();
        }
    }
}
