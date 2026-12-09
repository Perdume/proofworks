//! Glucose against Luby restarts on proctor's stage-1 model (research/proctor/README.md):
//! the three fixture schools under 20 seeds each, and the impossible school with the
//! counting precheck skipped (an unsatisfiable model the SAT solver must refute itself).
//!
//!   cargo run --release -p proctor --example restarts
use std::time::Instant;

use proctor::{model, problem};
use satkit::{Config, Limits, Lit, Restarts, Solver, Status};

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    println!("| school | restarts | runs | sat / unsat / unknown | conflicts (median, max) | restarts fired (median) | time (median, max) |");
    println!("|---|---|---:|---|---:|---:|---:|");
    for name in ["easy", "tight", "impossible"] {
        let text = std::fs::read_to_string(format!("{dir}/{name}.json")).unwrap();
        for (label, restarts) in [("Glucose (default)", Restarts::Glucose), ("Luby", Restarts::Luby)] {
            let (mut conf, mut fired, mut ms) = (Vec::new(), Vec::new(), Vec::new());
            let (mut sat, mut unsat, mut unknown) = (0, 0, 0);
            for seed in 1..=20u64 {
                let mut j = proctor::json::parse(&text).unwrap();
                if let proctor::json::Json::Obj(o) = &mut j {
                    o.retain(|(k, _)| k != "seed");
                    o.push(("seed".into(), proctor::json::Json::Num(seed as f64)));
                }
                let p = problem::from_json(&j).unwrap();
                let m = model::build(&p);
                let mut s = Solver::with_config(Config { restarts, ..Config::default() });
                m.cnf.load_into(&mut s);
                let sel: Vec<Lit> = m.selectors.iter().map(|x| x.0).collect();
                let t = Instant::now();
                let st = s.solve_limited(&sel, Limits { conflicts: Some(200_000), propagations: None }, None);
                ms.push(t.elapsed().as_secs_f64() * 1000.0);
                match st {
                    Status::Sat => sat += 1,
                    Status::Unsat => unsat += 1,
                    Status::Unknown => unknown += 1,
                }
                conf.push(s.stats().conflicts as f64);
                fired.push(s.stats().restarts as f64);
            }
            let med = |v: &mut Vec<f64>| {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (v[v.len() / 2], v[v.len() - 1])
            };
            let (c, cm) = med(&mut conf);
            let (f, _) = med(&mut fired);
            let (t, tm) = med(&mut ms);
            println!("| {name} | {label} | 20 | {sat} / {unsat} / {unknown} | {c:.0}, {cm:.0} | {f:.0} | {t:.0} ms, {tm:.0} ms |");
        }
    }
}
