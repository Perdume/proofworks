//! Random models against brute force.
//!
//! Small models (at most 1,024 possible rosters): the MaxSAT optimum of the encoding equals
//! the smallest cost the independent checker finds over every roster; "no roster" is
//! exactly "hard clauses unsatisfiable"; the solver's roster passes the checker at that
//! cost; pinning a random roster gives the checker's cost for it; the capacity bound never
//! exceeds the real shortfall of a roster that keeps the hard rules.
//!
//! Medium models (4-8 people, 5-10 days, 3-5 shifts): whatever assignment the solver
//! returns within its time limit costs exactly what the checker says about its roster.

mod common;

use std::time::Duration;

use common::*;
use rostermodel::{Kind, Model, Roster, capacity, check, decode, encode, score};
use satkit::maxsat::Outcome;

/// Missing people summed over every cover rule (test-side re-count).
fn cover_short(m: &Model, r: &Roster) -> u64 {
    let mut total = 0;
    for rule in &m.rules {
        if rule.weight == Some(0) {
            continue;
        }
        if let Kind::Cover { shifts, min, days, .. } = &rule.kind {
            for d in 0..m.days {
                if m.selects(days, d) {
                    let c =
                        (0..m.people.len()).filter(|&p| m.applies(rule, p) && shifts >> r.get(p, d) & 1 == 1).count();
                    total += (*min as u64).saturating_sub(c as u64);
                }
            }
        }
    }
    total
}

fn small(seed: u64, n: u64) -> (u64, u64, u64) {
    let (mut feasible, mut unsat, mut rosters) = (0, 0, 0);
    for i in 0..n {
        let mut rng = Rng::new(seed * 1_000_003 + i);
        let m = random_model(&mut rng, SMALL);
        let back = Model::from_json(&m.to_json()).unwrap_or_else(|e| panic!("seed {seed} case {i}: {e}"));
        assert_eq!(back, m, "JSON round trip, seed {seed} case {i}");
        let (w, dec) = encode(&m).unwrap();
        let cap = capacity(&m).unwrap();
        let mut best: Option<u64> = None;
        let mut min_short = u64::MAX;
        for_each_roster(&m, |r| {
            rosters += 1;
            let (hard, cost) = score(&m, r).unwrap();
            if hard == 0 {
                best = Some(best.map_or(cost, |b| b.min(cost)));
                min_short = min_short.min(cover_short(&m, r));
            }
        });
        let res = solve(&w, &[], None);
        let ctx = || format!("seed {seed} case {i}: {}", m.to_json());
        match best {
            None => {
                assert_eq!(res.outcome, Outcome::HardUnsat, "{}", ctx());
                unsat += 1;
            }
            Some(b) => {
                assert_eq!(res.outcome, Outcome::Optimum, "{}", ctx());
                assert_eq!(res.cost, Some(b), "optimum vs brute force, {}", ctx());
                let r = decode(&dec, &res.model).unwrap();
                let rep = check(&m, &r).unwrap();
                assert!(rep.feasible(), "{}", ctx());
                assert_eq!(rep.cost, b, "{}", ctx());
                assert_eq!(w.cost(&res.model), Some(b), "{}", ctx());
                assert!(cap.bound <= min_short, "capacity bound {} > shortfall {min_short}, {}", cap.bound, ctx());
                feasible += 1;
            }
        }
        if best.is_some() || !cap.cover_hard {
            // A hard cover rule with a positive bound has no roster at all.
        } else if cap.bound > 0 {
            assert!(best.is_none(), "{}", ctx());
        }
        for _ in 0..2 {
            let r = random_roster(&mut rng, &m);
            let (hard, cost) = score(&m, &r).unwrap();
            let res = solve(&w, &pin(&dec, &m, &r), None);
            if hard == 0 {
                assert_eq!(res.outcome, Outcome::Optimum, "pinned, {}", ctx());
                assert_eq!(res.cost, Some(cost), "pinned cost, {}", ctx());
                assert_eq!(max_cost(&w, &pin(&dec, &m, &r)), Some(cost), "pinned highest cost, {}", ctx());
            } else {
                assert_eq!(res.outcome, Outcome::HardUnsat, "pinned infeasible, {}", ctx());
            }
        }
    }
    (feasible, unsat, rosters)
}

fn report(name: &str, seed: u64, n: u64) {
    let t = std::time::Instant::now();
    let (f, u, r) = small(seed, n);
    println!(
        "random vs brute force ({name}): {n} models ({f} with a roster, optimum equal; {u} without, hard UNSAT), {r} rosters enumerated, {} ms",
        t.elapsed().as_millis()
    );
}

#[test]
fn small_a() {
    report("a", 1, 5000);
}

#[test]
fn small_b() {
    report("b", 2, 5000);
}

#[test]
fn small_c() {
    report("c", 3, 5000);
}

#[test]
fn small_d() {
    report("d", 4, 5000);
}

#[test]
fn medium_anytime() {
    let t = std::time::Instant::now();
    let (mut solved, mut unsat, mut pinned) = (0, 0, 0);
    for i in 0..300u64 {
        let mut rng = Rng::new(77_000 + i);
        let m = random_model(&mut rng, MEDIUM);
        let (w, dec) = encode(&m).unwrap();
        let res = solve(&w, &[], Some(Duration::from_millis(150)));
        if res.cost.is_some() {
            let r = decode(&dec, &res.model).unwrap();
            let rep = check(&m, &r).unwrap();
            assert!(rep.feasible(), "medium {i}");
            assert_eq!(Some(rep.cost), res.cost, "medium {i}: solver cost vs checker, {}", m.to_json());
            assert_eq!(w.cost(&res.model), Some(rep.cost));
            solved += 1;
        } else if res.outcome == Outcome::HardUnsat {
            unsat += 1;
        }
        for _ in 0..3 {
            let r = random_roster(&mut rng, &m);
            let (hard, cost) = score(&m, &r).unwrap();
            let res = solve(&w, &pin(&dec, &m, &r), Some(Duration::from_secs(5)));
            if hard == 0 {
                assert_eq!(res.cost, Some(cost), "medium {i} pinned, {}", m.to_json());
                assert_eq!(max_cost(&w, &pin(&dec, &m, &r)), Some(cost), "medium {i} pinned highest cost");
            } else {
                assert_eq!(res.outcome, Outcome::HardUnsat, "medium {i} pinned infeasible");
            }
            pinned += 1;
        }
    }
    println!(
        "random medium: 300 models ({solved} solved within 150 ms, solver cost = checker cost; {unsat} hard UNSAT), {pinned} pinned rosters with lowest = highest cost = checker cost, {} ms",
        t.elapsed().as_millis()
    );
}
