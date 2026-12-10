//! Record hunt at a fixed size: anneal `(1bar,t)` arrays with `rows` rows from random
//! starts on several threads until one is locating or the time is up.
//!
//!   cargo run --release -p locarr --example hunt -- <levels> <t> <rows> <secs> [threads] [seed] [moves] [t_start] [t_end] [sweep] [focus]
//!
//! levels as in `2^13` or `2^10 3^2`. Writes the array (if found) to stdout in .la form.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use locarr::anneal::{Params, anneal};
use locarr::array::{Spec, levels_name, parse_levels, to_la};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let levels = parse_levels(&a[0]).unwrap();
    let t: usize = a[1].parse().unwrap();
    let rows: usize = a[2].parse().unwrap();
    let secs: u64 = a[3].parse().unwrap();
    let threads: usize = a.get(4).map_or(4, |x| x.parse().unwrap());
    let seed: u64 = a.get(5).map_or(1, |x| x.parse().unwrap());
    let moves: u64 = a.get(6).map_or(50_000_000, |x| x.parse().unwrap());
    let mut p = Params { seed, moves, ..Params::default() };
    if let Some(x) = a.get(7) {
        p.t_start = x.parse().unwrap();
    }
    if let Some(x) = a.get(8) {
        p.t_end = x.parse().unwrap();
    }
    if let Some(x) = a.get(9) {
        p.sweep = x.parse().unwrap();
    }
    if let Some(x) = a.get(10) {
        p.focus = x.parse().unwrap();
    }
    let spec = Spec { d: 1, t, bar: true };
    let deadline = Instant::now() + Duration::from_secs(secs);
    let done = AtomicBool::new(false);
    let start = Instant::now();
    let found = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|i| {
                let (levels, done, p) = (&levels, &done, p.clone());
                sc.spawn(move || {
                    let mut round = 0u64;
                    let mut best = i64::MAX;
                    let mut total = 0u64;
                    loop {
                        let mut q = p.clone();
                        q.seed = p.seed.wrapping_mul(1_000_003).wrapping_add(i as u64 * 7_777_777 + round);
                        let mut stop = || done.load(Ordering::Relaxed) || Instant::now() >= deadline;
                        let o = anneal(levels, &spec, rows, None, &q, &mut stop);
                        total += o.moves;
                        best = best.min(o.cost);
                        if o.cost == 0 {
                            done.store(true, Ordering::Relaxed);
                            return (Some(o.array), total, best, round + 1);
                        }
                        round += 1;
                        if done.load(Ordering::Relaxed) || Instant::now() >= deadline {
                            return (None, total, best, round);
                        }
                    }
                })
            })
            .collect();
        let res: Vec<_> = hs.into_iter().map(|h| h.join().unwrap()).collect();
        let el = start.elapsed().as_secs_f64();
        let total: u64 = res.iter().map(|r| r.1).sum();
        let best = res.iter().map(|r| r.2).min().unwrap();
        let rounds: u64 = res.iter().map(|r| r.3).sum();
        eprintln!("hunt {} t={} rows={}: {:.1}s, {} moves ({:.2} M/s), {} restarts, best cost {}", levels_name(&levels), t, rows, el, total, total as f64 / el / 1e6, rounds, best);
        res.into_iter().find_map(|r| r.0)
    });
    if let Some(arr) = found {
        assert!(locarr::verify::check(&arr, &spec).is_ok());
        print!("{}", to_la(&arr, &spec, &[format!("(1bar,{t})-LA found by examples/hunt.rs seed {seed}")]));
    } else {
        std::process::exit(1);
    }
}
