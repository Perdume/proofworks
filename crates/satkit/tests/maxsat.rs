//! MaxSAT against enumeration: every algorithm must reach the true optimum, report the
//! violated soft clauses of its model, and stop cleanly when asked.

mod common;

use common::{Rng, brute_maxsat, random_cnf};
use satkit::maxsat::{self, Algorithm, Hooks, Options, Outcome};
use satkit::{Lit, Wcnf};

fn random_wcnf(rng: &mut Rng) -> (Wcnf, u32) {
    let n = 1 + rng.below(10) as u32;
    let nh = rng.below(2 * n as u64) as usize;
    let hard = random_cnf(rng, n, nh);
    let mut w = Wcnf::new();
    w.hard = hard;
    w.hard.reserve_vars(n);
    let ns = 1 + rng.below(3 * n as u64 + 3) as usize;
    let style = rng.below(4);
    for i in 0..ns {
        let len = rng.below(4) as usize; // empty soft clauses too
        let c: Vec<Lit> = (0..len).map(|_| rng.lit(n)).collect();
        let wt = match style {
            0 => 1,                         // unweighted
            1 => 1 + rng.below(5),          // few weights
            2 => [1, 10, 100, 1000][i % 4], // lexicographic-ish classes
            _ => 1 + rng.below(1_000_000),  // diverse
        };
        w.add_soft(&c, wt);
    }
    (w, n)
}

fn options() -> Vec<(&'static str, Options)> {
    let d = Options::default();
    vec![
        ("linear", Options { algorithm: Algorithm::Linear, ..d.clone() }),
        ("linear+speculative", Options { algorithm: Algorithm::Linear, step_conflicts: 50, ..d.clone() }),
        ("oll", Options { algorithm: Algorithm::Oll, ..d.clone() }),
        ("oll-unstratified", Options { algorithm: Algorithm::Oll, stratify: false, core_trim_rounds: 0, ..d }),
    ]
}

#[test]
fn optimum_matches_enumeration() {
    let mut rng = Rng(0x3a5);
    let mut solved = 0;
    let mut hard_unsat = 0;
    for case in 0..5_000 {
        let (w, n) = random_wcnf(&mut rng);
        let expect = brute_maxsat(&w, n);
        for (name, opts) in options() {
            let r = maxsat::solve(&w, &opts, &mut Hooks::default());
            match expect {
                None => assert_eq!(r.outcome, Outcome::HardUnsat, "case {case} {name}"),
                Some(opt) => {
                    assert_eq!(r.outcome, Outcome::Optimum, "case {case} {name}");
                    assert_eq!(r.cost, Some(opt), "case {case} {name}: cost");
                    assert_eq!(r.lower_bound, opt, "case {case} {name}: lower bound");
                    assert_eq!(w.cost(&r.model), Some(opt), "case {case} {name}: model cost");
                    assert_eq!(r.violated, w.violated(&r.model), "case {case} {name}: violated list");
                    let paid: u64 = r.violated.iter().map(|&i| w.weights[i]).sum();
                    assert_eq!(paid, opt);
                }
            }
        }
        if expect.is_some() {
            solved += 1;
        } else {
            hard_unsat += 1;
        }
    }
    println!(
        "maxsat vs enumeration: 5000 instances x 4 algorithms ({solved} optimum equal to enumeration, {hard_unsat} hard-UNSAT detected)"
    );
}

#[test]
fn hint_is_the_first_solution() {
    // A hint that satisfies the hard clauses is the first solution reported (the solver
    // follows it without a conflict), and the optimum is the same with or without it.
    let mut rng = Rng(0x41a7);
    let mut checked = 0;
    for case in 0..3_000 {
        let (w, n) = random_wcnf(&mut rng);
        let Some(opt) = brute_maxsat(&w, n) else { continue };
        let all = 1u64 << n;
        let start = rng.below(all);
        let hint = (0..all)
            .map(|k| (start + k) % all)
            .map(|x| (0..n).map(|v| x >> v & 1 == 1).collect::<Vec<bool>>())
            .find(|a| w.cost(a).is_some())
            .unwrap();
        let hint_cost = w.cost(&hint).unwrap();
        for (name, opts) in options() {
            let opts = Options { hint: hint.clone(), ..opts };
            let mut first = None;
            let mut imp = |c: u64, _: &[bool]| {
                first.get_or_insert(c);
            };
            let r = maxsat::solve(&w, &opts, &mut Hooks { terminate: None, improved: Some(&mut imp) });
            assert_eq!(r.outcome, Outcome::Optimum, "case {case} {name}");
            assert_eq!(r.cost, Some(opt), "case {case} {name}: cost");
            assert_eq!(first, Some(hint_cost), "case {case} {name}: first solution");
        }
        checked += 1;
    }
    println!("maxsat hint: {checked} instances x 4 algorithms start from the hint and reach the same optimum");
}

#[test]
fn stopping_returns_best_so_far() {
    // Understaffed toy roster: 6 people x 7 days, 3 needed per day (soft), at most 3 days each.
    let (people, days, need, cap) = (6u32, 7u32, 3usize, 3usize);
    let mut w = Wcnf::new();
    let x = |p: u32, d: u32| satkit::Var::new(p * days + d).pos();
    w.hard.reserve_vars(people * days);
    for p in 0..people {
        let row: Vec<Lit> = (0..days).map(|d| x(p, d)).collect();
        satkit::encode::at_most_k(&mut w, &row, cap);
    }
    for d in 0..days {
        let col: Vec<Lit> = (0..people).map(|p| x(p, d)).collect();
        // Soft: each of the `need` slots of the day filled.
        let slots: Vec<Lit> = (0..need).map(|_| satkit::ClauseSink::new_var(&mut w).pos()).collect();
        let mut t = satkit::encode::Totalizer::new(&mut w, &col, need, true);
        for (j, &s) in slots.iter().enumerate() {
            let lit = t.at_least(&mut w, j + 1).unwrap();
            w.add_hard(&[!s, lit]);
            w.add_soft(&[s], 10);
        }
    }
    // 18 person-days of capacity for 21 needed: 3 slots unfilled at best.
    let full = maxsat::solve(&w, &Options::default(), &mut Hooks::default());
    assert_eq!(full.outcome, Outcome::Optimum);
    assert_eq!(full.cost, Some(30));
    assert_eq!(full.violated.len(), 3);

    // Stopped right away: still a solution, flagged as not proven, with a valid lower bound.
    for (name, opts) in options() {
        let mut calls = 0;
        let mut stop = || {
            calls += 1;
            calls > 3
        };
        let mut seen = Vec::new();
        let mut improved = |c: u64, _: &[bool]| seen.push(c);
        let r = maxsat::solve(&w, &opts, &mut Hooks { terminate: Some(&mut stop), improved: Some(&mut improved) });
        assert!(matches!(r.outcome, Outcome::Feasible | Outcome::Optimum), "{name}: {:?}", r.outcome);
        let c = r.cost.expect("a solution");
        assert!(c >= 30 && r.lower_bound <= 30, "{name}: cost {c} lb {}", r.lower_bound);
        assert_eq!(w.cost(&r.model), Some(c));
        assert_eq!(seen.last(), Some(&c), "{name}: improvement callback");
    }
}

#[test]
fn hard_unsat_and_trivial() {
    let mut w = Wcnf::new();
    w.add_hard(&satkit::lits(&[1]));
    w.add_hard(&satkit::lits(&[-1]));
    w.add_soft(&satkit::lits(&[2]), 3);
    assert_eq!(maxsat::solve(&w, &Options::default(), &mut Hooks::default()).outcome, Outcome::HardUnsat);

    let mut w = Wcnf::new();
    w.add_soft(&[], 4); // empty soft clause: always paid
    w.add_soft(&satkit::lits(&[1]), 2);
    w.add_soft(&satkit::lits(&[-1]), 5);
    let r = maxsat::solve(&w, &Options::default(), &mut Hooks::default());
    assert_eq!((r.outcome, r.cost), (Outcome::Optimum, Some(6)));
    assert_eq!(r.violated, vec![0, 1]);
}
