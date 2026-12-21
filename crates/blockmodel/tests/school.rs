//! A made-up but school-sized year (see `common::school`): 240 students choosing 5 or 6
//! electives out of 20. With one block to spare the solver proves a plan that keeps every
//! choice in seconds; with exactly as many blocks as choices (every student needs every
//! block) it must still return a checked plan within its time limit. Every plan passes the
//! checker at the solver's cost and never beats the bound.

mod common;

use std::time::{Duration, Instant};

use blockmodel::{Model, bound, check, decode, encode};
use common::*;
use satkit::maxsat::Outcome;

fn run(name: &str, m: &Model, limit: Duration) -> (Outcome, Option<u64>) {
    let t = Instant::now();
    let (w, dec) = encode(m).unwrap();
    let enc = t.elapsed();
    let b = bound(m).unwrap();
    let t = Instant::now();
    let res = solve(&w, &[], Some(limit));
    let took = t.elapsed();
    let mut sections = 0;
    if matches!(res.outcome, Outcome::Optimum | Outcome::Feasible) {
        let plan = decode(&dec, &res.model).unwrap();
        let rep = check(m, &plan).unwrap();
        assert!(rep.feasible(), "{name}: {:?}", &rep.violations[..rep.violations.len().min(5)]);
        assert_eq!(Some(rep.cost), res.cost, "{name}");
        assert!(b.drops <= rep.cost, "{name}");
        sections = plan.sections.len();
    }
    println!(
        "school: {name}: {} variables, {} hard clauses (encoded in {:.0?}), bound {}; {:?}, {:?} choices left out, {sections} sections, {:.1?}",
        w.num_vars,
        w.hard.len(),
        enc,
        b.drops,
        res.outcome,
        res.cost,
        took
    );
    (res.outcome, res.cost)
}

#[test]
fn spare_block() {
    let m = school(1, 240, 6, 5);
    assert_eq!(run("240 students x 5 choices, 6 blocks", &m, Duration::from_secs(30)), (Outcome::Optimum, Some(0)));
    let m = school(2, 240, 7, 6);
    assert_eq!(run("240 students x 6 choices, 7 blocks", &m, Duration::from_secs(30)), (Outcome::Optimum, Some(0)));
}

#[test]
fn every_block_needed() {
    let m = school(1, 240, 5, 5);
    let limit = Duration::from_secs(if full() { 60 } else { 5 });
    let (outcome, cost) = run("240 students x 5 choices, 5 blocks", &m, limit);
    assert!(matches!(outcome, Outcome::Optimum | Outcome::Feasible), "no plan in {limit:?}");
    assert!(cost.is_some_and(|c| c < 240), "{cost:?}");
}
