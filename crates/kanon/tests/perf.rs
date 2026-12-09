//! Speed gate (release builds): 100,000 people with 8 quasi-identifiers
//! (14,400 nodes) searched within 10 s, 10,000 with 4 within 0.5 s, reading
//! the columns included. A debug build only reports.
mod common;
use common::*;
use kanon::{Data, SearchOptions};
use std::time::Instant;

fn run(n: usize, extra: bool, l: Option<usize>, budget: f64) {
    let cols = people(n, extra, 34);
    let t0 = Instant::now();
    let mut d = Data::new(&cols);
    let t1 = Instant::now();
    let o = SearchOptions {
        k: 5,
        l,
        suppress_limit: 0.01,
        max_levels: vec![],
        weights: vec![],
    };
    let (c, s) = d.search(&o).unwrap();
    let t2 = Instant::now();
    let secs = (t2 - t0).as_secs_f64();
    println!(
        "perf: {n} people, {} quasi-identifiers, k=5{}, 1% suppression: {} nodes, {} counted, {} minimal, {:.2} s (reading {:.2} s, search {:.2} s; budget {budget} s)",
        if extra { 8 } else { 4 },
        l.map_or(String::new(), |l| format!(" l={l}")),
        s.nodes,
        s.evaluated,
        c.len(),
        secs,
        (t1 - t0).as_secs_f64(),
        (t2 - t1).as_secs_f64()
    );
    assert!(!c.is_empty());
    if cfg!(debug_assertions) {
        println!("perf: debug build, budget not enforced");
    } else {
        assert!(secs <= budget, "{secs:.2} s > {budget} s");
    }
}

#[test]
fn small() {
    run(10_000, false, None, 0.5);
    run(10_000, false, Some(2), 0.5);
}

#[test]
fn large() {
    run(100_000, true, None, 10.0);
}
