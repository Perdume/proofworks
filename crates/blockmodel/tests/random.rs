//! Random models against brute force.
//!
//! Small models (at most 40,000 placements of the students' choices): the MaxSAT optimum
//! of the encoding equals the fewest choices brute force leaves out over every plan; "no
//! plan" is exactly "hard clauses unsatisfiable"; the solver's plan passes the independent
//! checker at that cost; [`bound`] never exceeds the optimum; models and plans survive a
//! JSON round trip.
//!
//! Pinned plans: random plans (valid or not) pinned into the encoding are satisfiable
//! exactly when the checker finds no hard violation, at the checker's cost.
//!
//! Medium models (3-6 blocks, 4-10 courses, 8-40 students): whatever plan the solver
//! returns within its time limit passes the checker at the solver's cost.
//!
//! 선택군 blocks: small models whose courses are kept to sets of blocks that share none,
//! every block with few rooms: [`bound`] never exceeds the optimum, and its rooms reason
//! for the courses kept to some blocks shows up and is often exact.

mod common;

use std::time::Duration;

use blockmodel::{Model, Plan, bound, check, decode, encode};
use common::*;
use satkit::maxsat::Outcome;

fn small(seed: u64, n: u64) -> (u64, u64, u64, u64) {
    let (mut with_plan, mut no_plan, mut dropping, mut bound_hits) = (0, 0, 0, 0);
    for i in 0..n {
        let mut rng = Rng::new(seed * 1_000_003 + i);
        let m = random_model(&mut rng, SMALL);
        let ctx = || format!("seed {seed} case {i}: {}", m.to_json());
        let back = Model::from_json(&m.to_json()).unwrap_or_else(|e| panic!("{}: {e}", ctx()));
        assert_eq!(back, m, "JSON round trip, {}", ctx());
        let (w, dec) = encode(&m).unwrap();
        let truth = brute(&m);
        let res = solve(&w, &[], None);
        let b = bound(&m).unwrap();
        match truth {
            None => {
                assert_eq!(res.outcome, Outcome::HardUnsat, "{}", ctx());
                no_plan += 1;
            }
            Some(opt) => {
                assert_eq!(res.outcome, Outcome::Optimum, "{}", ctx());
                assert_eq!(res.cost, Some(opt), "{}", ctx());
                let plan = decode(&dec, &res.model).unwrap_or_else(|e| panic!("{}: {e}", ctx()));
                let rep = check(&m, &plan).unwrap();
                assert!(rep.feasible(), "{}: {:?}", ctx(), rep.violations);
                assert_eq!(rep.cost, opt, "{}", ctx());
                let again = Plan::from_json(&m, &plan.to_json(&m)).unwrap();
                assert_eq!(again, plan, "plan JSON round trip, {}", ctx());
                assert!(b.drops <= opt, "bound {} > optimum {opt}, {}", b.drops, ctx());
                with_plan += 1;
                if opt > 0 {
                    dropping += 1;
                    if b.drops == opt {
                        bound_hits += 1;
                    }
                }
            }
        }
        // Without drops a positive bound means no plan.
        if !m.allow_drop && b.drops > 0 {
            assert_eq!(truth, None, "{}", ctx());
        }
    }
    (with_plan, no_plan, dropping, bound_hits)
}

#[test]
fn small_against_brute_force() {
    let mut t = (0, 0, 0, 0);
    for seed in 1..=4 {
        let r = small(seed, cases(500));
        t = (t.0 + r.0, t.1 + r.1, t.2 + r.2, t.3 + r.3);
    }
    println!(
        "random vs brute force: {} models, {} with a plan ({} must leave choices out, bound exact on {}), {} with none",
        cases(2000),
        t.0,
        t.2,
        t.3,
        t.1
    );
    assert!(t.1 > 50 && t.2 > 100, "the generator should produce models without plans and models that must drop");
}

#[test]
fn pinned_plans_against_checker() {
    let (mut ok, mut bad) = (0u64, 0u64);
    for i in 0..cases(3000) {
        let mut rng = Rng::new(77_000_000 + i);
        let m = random_model(&mut rng, SMALL);
        let (w, dec) = encode(&m).unwrap();
        let (plan, pins) = random_plan(&mut rng, &m, &dec);
        let rep = check(&m, &plan).unwrap();
        let res = solve(&w, &pins, None);
        let ctx = || format!("case {i}: {}\nplan {}\n{:?}", m.to_json(), plan.to_json(&m), rep.violations);
        if rep.feasible() {
            assert_eq!(res.outcome, Outcome::Optimum, "{}", ctx());
            assert_eq!(res.cost, Some(rep.cost), "{}", ctx());
            ok += 1;
        } else {
            assert_eq!(res.outcome, Outcome::HardUnsat, "{}", ctx());
            bad += 1;
        }
    }
    println!(
        "pinned plans: {} random plans, {ok} valid at the checker's cost, {bad} invalid and unsatisfiable",
        cases(3000)
    );
    assert!(ok > 300 && bad > 300);
}

#[test]
fn medium_models_solver_plan_is_checked() {
    let (mut optimum, mut feasible, mut none) = (0, 0, 0);
    for i in 0..cases(60) {
        let mut rng = Rng::new(5_000_000 + i);
        let m = random_model(&mut rng, MEDIUM);
        let (w, dec) = encode(&m).unwrap();
        let res = solve(&w, &[], Some(Duration::from_millis(1500)));
        let ctx = || format!("case {i}: {}", m.to_json());
        match res.outcome {
            Outcome::Optimum | Outcome::Feasible => {
                let plan = decode(&dec, &res.model).unwrap_or_else(|e| panic!("{}: {e}", ctx()));
                let rep = check(&m, &plan).unwrap();
                assert!(rep.feasible(), "{}: {:?}", ctx(), rep.violations);
                assert_eq!(Some(rep.cost), res.cost, "{}", ctx());
                if res.outcome == Outcome::Optimum {
                    assert!(bound(&m).unwrap().drops <= rep.cost, "{}", ctx());
                    optimum += 1;
                } else {
                    feasible += 1;
                }
            }
            Outcome::HardUnsat => {
                assert!(!m.allow_drop || m.courses.iter().any(|c| c.min_sections > 0), "{}", ctx());
                none += 1;
            }
            Outcome::Unknown => {}
        }
    }
    println!(
        "random medium: {} models, {optimum} solved to optimum, {feasible} best found in time, {none} without a plan",
        cases(60)
    );
}

/// A small school with its blocks split into 선택군 (sets sharing no block), every block
/// with one or two rooms, each course kept to one set (or, now and then, free).
fn kept_model(rng: &mut Rng) -> Model {
    let nb = rng.range(3, 4) as usize;
    let sets: Vec<Vec<usize>> = if nb == 3 { vec![vec![0], vec![1, 2]] } else { vec![vec![0], vec![1], vec![2, 3]] };
    let name = |b: usize| format!("{}", (b'A' + b as u8) as char);
    let blocks: Vec<String> =
        (0..nb).map(|b| format!(r#"{{"id": "{}", "rooms": {}}}"#, name(b), rng.range(1, 2))).collect();
    let nc = rng.range(3, 5) as usize;
    let courses: Vec<String> = (0..nc)
        .map(|c| {
            let keep = if rng.chance(1, 6) {
                String::new()
            } else {
                let set = &sets[rng.below(sets.len() as u64) as usize];
                format!(
                    r#", "blocks": [{}]"#,
                    set.iter().map(|&b| format!(r#""{}""#, name(b))).collect::<Vec<_>>().join(", ")
                )
            };
            format!(r#"{{"id": "과목{c}", "max": {}{keep}}}"#, rng.range(1, 3))
        })
        .collect();
    let ns = rng.range(3, 6) as usize;
    let students: Vec<String> = (0..ns)
        .map(|s| {
            let k = rng.range(1, 2) as usize;
            let picks = rng.subset(nc, k);
            let list: Vec<String> = picks.iter().map(|c| format!(r#""과목{c}""#)).collect();
            format!(r#"{{"id": "{s}", "courses": [{}]}}"#, list.join(", "))
        })
        .collect();
    let text = format!(
        r#"{{"blocks": [{}], "courses": [{}], "students": [{}]}}"#,
        blocks.join(", "),
        courses.join(", "),
        students.join(", ")
    );
    Model::from_json(&text).unwrap()
}

#[test]
fn kept_blocks_rooms_against_brute_force() {
    let (mut fired, mut exact, mut dropping) = (0, 0, 0);
    for i in 0..cases(600) {
        let mut rng = Rng::new(91_000_000 + i);
        let m = kept_model(&mut rng);
        let ctx = || format!("case {i}: {}", m.to_json());
        let opt = brute(&m).unwrap_or_else(|| panic!("drops are allowed, so there is a plan: {}", ctx()));
        let b = bound(&m).unwrap();
        assert!(b.drops <= opt, "bound {} > optimum {opt}, {}", b.drops, ctx());
        dropping += u64::from(opt > 0);
        let kept = b.reasons.iter().any(|r| matches!(r, blockmodel::Reason::Rooms { kept, .. } if !kept.is_empty()));
        if kept {
            fired += 1;
            exact += u64::from(b.drops == opt);
        }
    }
    println!(
        "선택군 blocks vs brute force: {} models, {dropping} must leave choices out, the kept-blocks rooms reason in {fired} (exact in {exact})",
        cases(600)
    );
    assert!(fired > 30 && exact * 2 > fired, "{fired} {exact}");
}
