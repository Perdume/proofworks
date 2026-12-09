//! The round-4 probe's month (research/nondev/probes4/p13_roster.py): 25 nurses x 31 days x
//! {D, E, N, O}, D and E at least 5, N at least 4, no N→D / N→E / E→D, at most 3 nights in a
//! row, 2 days off after a night block, 8-10 days off. The probe's sequential-counter CNF has
//! 79,050 variables and 159,641 clauses; this encoding must be smaller, solve, and give a
//! roster the checker accepts.
//!
//! The understaffed month (D, E at least 7, N at least 6: 620 shifts against 575 possible)
//! has no roster with hard cover; with soft cover (10 per missing nurse) and four requested
//! days off per nurse (1 each) the solver's best roster within a few seconds is checked:
//! solver cost = checker cost, and the shortfall is at least the capacity bound (45).

mod common;

use std::time::{Duration, Instant};

use common::*;
use rostermodel::{Model, ViolationKind, capacity, check, decode, encode};
use satkit::maxsat::Outcome;

const P13_VARS: u32 = 79_050;
const P13_CLAUSES: usize = 159_641;

fn load(name: &str) -> Model {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Model::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn p13_month() {
    let m = load("p13.json");
    let t = Instant::now();
    let (w, dec) = encode(&m).unwrap();
    let enc_ms = t.elapsed().as_secs_f64() * 1e3;
    let lits = w.hard.num_lits() + w.soft.num_lits();
    assert!(w.num_vars < P13_VARS && w.hard.len() < P13_CLAUSES, "{} vars, {} clauses", w.num_vars, w.hard.len());
    let cap = capacity(&m).unwrap();
    assert_eq!(cap.bound, 0, "{}", cap.message());
    let t = Instant::now();
    let res = solve(&w, &[], Some(Duration::from_secs(30)));
    let solve_ms = t.elapsed().as_millis();
    assert_eq!(res.outcome, Outcome::Optimum, "p13 must solve");
    let r = decode(&dec, &res.model).unwrap();
    let rep = check(&m, &r).unwrap();
    assert!(rep.violations.is_empty(), "{:?}", rep.violations.first());
    println!(
        "roster p13: {} variables, {} clauses, {} literals (probe CNF: {P13_VARS} variables, {P13_CLAUSES} clauses; {:.0}% / {:.0}%), encoded in {enc_ms:.1} ms, solved in {solve_ms} ms, roster checked: 0 violations",
        w.num_vars,
        w.hard.len(),
        lits,
        100.0 * w.num_vars as f64 / P13_VARS as f64,
        100.0 * w.hard.len() as f64 / P13_CLAUSES as f64,
    );
}

#[test]
fn understaffed_month() {
    let m = load("p13-understaffed.json");
    let cap = capacity(&m).unwrap();
    assert_eq!((cap.needed, cap.available, cap.bound), (620, 575, 45), "{}", cap.message());
    // With hard cover there is no roster at all; the capacity bound says so before solving.
    let mut hard = m.clone();
    for r in hard.rules.iter_mut().take(3) {
        r.weight = None;
    }
    let hc = capacity(&hard).unwrap();
    assert!(hc.cover_hard && hc.bound == 45);
    let (w, dec) = encode(&m).unwrap();
    let t = Instant::now();
    let limit = Duration::from_secs(4);
    let res = solve(&w, &[], Some(limit));
    let ms = t.elapsed().as_millis();
    let cost = res.cost.expect("a roster within the time limit");
    let r = decode(&dec, &res.model).unwrap();
    let rep = check(&m, &r).unwrap();
    assert!(rep.feasible());
    assert_eq!(rep.cost, cost, "solver cost = checker cost");
    let short: u64 = rep.violations.iter().filter(|v| v.kind == ViolationKind::Short).map(|v| v.how_much).sum();
    let req: u64 = rep.violations.iter().filter(|v| v.kind == ViolationKind::Request).count() as u64;
    assert!(short >= cap.bound, "shortfall {short} below the bound {}", cap.bound);
    assert_eq!(cost, 10 * short + req);
    let first = rep.violations.iter().find(|v| v.kind == ViolationKind::Short).unwrap();
    println!(
        "roster understaffed: capacity \"{}\"; MaxSAT {:?} in {ms} ms (limit {} s): cost {cost} = {short} missing nurse-shifts x 10 + {req} unmet requests (lower bound {}), checker agrees; e.g. \"{}\"",
        cap.message(),
        res.outcome,
        limit.as_secs(),
        res.lower_bound,
        first.message
    );
}
