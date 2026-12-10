//! Restart policy probe (research/dutyroster/README.md, "Restarts"): on each fixture ward,
//! the SAT calls a roster search makes, under satkit's Glucose restarts and under Luby:
//! the first roster (hard clauses), "no shortfall" (hard + every soft clause of weight
//! 60 or more as hard), and "a perfect roster" (every soft clause as hard). Prints
//! status, conflicts, restarts and time per call (100,000-conflict cap). Then a linear
//! search like the MaxSAT one (SAT, then "fewer violated soft clauses than that", again
//! and again) for 10 s per policy: the long run of SAT calls where a restart policy that
//! never fires would stall.
//!
//! `cargo run --release -p dutyroster --example restarts`

use std::time::Instant;

use dutyroster::model::{encode, model_from_json};
use satkit::encode::Totalizer;
use satkit::solver::{Config, Limits, Restarts, Solver, Status};

fn main() {
    for ward in ["enough", "tight", "short"] {
        let path = format!("{}/tests/data/ward-{ward}.json", env!("CARGO_MANIFEST_DIR"));
        let m = model_from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        let (w, _) = encode(&m).unwrap();
        for (what, min_w) in [("first roster", u64::MAX), ("no shortfall", 60), ("perfect", 0)] {
            for policy in [Restarts::Glucose, Restarts::Luby] {
                let mut s = Solver::with_config(Config { restarts: policy, ..Config::default() });
                s.reserve_vars(w.num_vars() as usize);
                for c in w.hard.clauses() {
                    s.add_clause(c);
                }
                for (i, c) in w.soft.clauses().enumerate() {
                    if w.weights[i] >= min_w {
                        s.add_clause(c);
                    }
                }
                let t = Instant::now();
                let st = s.solve_limited(&[], Limits { conflicts: Some(100_000), propagations: None }, None);
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let x = s.stats();
                println!(
                    "{ward:6} {what:12} {policy:8?} {st:8?} conflicts {:6} restarts {:5} {ms:8.1} ms",
                    x.conflicts, x.restarts
                );
            }
        }
        for policy in [Restarts::Glucose, Restarts::Luby] {
            let mut s = Solver::with_config(Config { restarts: policy, ..Config::default() });
            s.reserve_vars(w.num_vars() as usize);
            for c in w.hard.clauses() {
                s.add_clause(c);
            }
            let mut relax = Vec::new();
            for c in w.soft.clauses() {
                let r = s.new_var().pos();
                let mut cl = c.to_vec();
                cl.push(r);
                s.add_clause(&cl);
                relax.push(r);
            }
            let mut tot = Totalizer::new(&mut s, &relax, 1, false);
            let t = Instant::now();
            let (mut steps, mut best, mut last) = (0, usize::MAX, Status::Unknown);
            while t.elapsed().as_secs_f64() < 10.0 {
                last = s.solve_limited(&[], Limits { conflicts: Some(100_000), propagations: None }, None);
                if last != Status::Sat {
                    break;
                }
                steps += 1;
                best = relax.iter().filter(|&&r| s.model_value(r) == Some(true)).count();
                if best == 0 {
                    break;
                }
                match tot.at_most(&mut s, best - 1) {
                    Some(l) => {
                        s.add_clause(&[l]);
                    }
                    None => break,
                }
            }
            let x = s.stats();
            println!(
                "{ward:6} linear 10 s {policy:8?} {steps:3} steps, fewest violated {best:4}, last {last:?}, conflicts {:7} restarts {:5} ({:.0} conflicts/restart) {:6.0} ms",
                x.conflicts,
                x.restarts,
                x.conflicts as f64 / x.restarts.max(1) as f64,
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}
