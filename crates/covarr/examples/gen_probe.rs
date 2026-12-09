//! End-to-end probe: `gen_probe t k v seconds seed threads` (env as sa_probe).
#![allow(clippy::needless_range_loop)]
use covarr::anneal::Params;
use covarr::engine::{Options, Problem};
use covarr::par::{ParOptions, generate_parallel};
use std::time::Duration;
fn env(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t: usize = a[1].parse().unwrap();
    let k: usize = a[2].parse().unwrap();
    let v: u16 = a[3].parse().unwrap();
    let secs: f64 = a[4].parse().unwrap();
    let seed: u64 = a[5].parse().unwrap();
    let threads: usize = a[6].parse().unwrap();
    let mut p = Problem::uniform(t, k, v);
    if let Ok(l) = std::env::var("LEVELS") {
        p.levels = l.split(',').map(|x| x.parse().unwrap()).collect();
    }
    let o = Options {
        seed,
        max_moves: env("MOVES", 1e18) as u64,
        patience: env("PAT", 2e6) as u64,
        greedy_candidates: 4,
        constructions: env("CONS", 1.0) > 0.0,
        params: Params {
            t0: env("T0", 1.0),
            cooling: env("COOL", 0.995),
            cool_every: env("EVERY", 2048.0) as u64,
            t_min: env("TMIN", 0.05),
            random_row: env("RR", 0.05),
            sample: env("SAMPLE", 4.0) as usize,
        },
        structured_moves: env("GROUP_MOVES", 0.0) as u64,
        coset_work: env("COSET_WORK", 0.0) as u64,
        cphf_work: env("CPHF", 3e7) as u64,
    };
    let po = ParOptions { threads, time_limit: Some(Duration::from_secs_f64(secs)), epoch_moves: env("EPOCH", 2e6) as u64 };
    let mut log = Vec::new();
    let out = generate_parallel(&p, &o, &po, &mut |pr| log.push(format!("{}@{:.1}s", pr.rows, pr.elapsed.as_secs_f64()))).unwrap();
    let ok = covarr::verify::verify_uniform(&out.array, t).ok();
    if let Ok(path) = std::env::var("OUT") {
        std::fs::write(path, out.array.to_certificate(t, &[format!("gen_probe seed={seed} threads={threads} start={} ({})", out.start_rows, out.start_how)]))
            .unwrap();
    }
    println!("CA({t},{k},{v}) N={} start={} ({}) verify={} moves={} trace: {}", out.array.rows(), out.start_rows, out.start_how, ok, out.moves, log.join(" "));
}
