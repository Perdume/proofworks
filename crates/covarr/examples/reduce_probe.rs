//! `reduce_probe cert.ca t seconds seed [threads]`: post-optimises a
//! certificate with the annealing reducer (row deletion + repair) and writes
//! the smallest array found to $OUT.
#![allow(clippy::needless_range_loop)]
use covarr::anneal::{Params, Reducer, State};
use covarr::array::Array;
use covarr::par::Deadline;
use covarr::rng::Rng;
use covarr::space::Space;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).unwrap();
    let (arr, _) = Array::parse_certificate(&text).unwrap();
    let t: usize = a[2].parse().unwrap();
    let secs: f64 = a[3].parse().unwrap();
    let seed: u64 = a[4].parse().unwrap();
    let sp = Space::uniform(arr.levels(), t).unwrap();
    let st = State::new(&sp, None, &arr, &[]);
    assert_eq!(st.uncovered(), 0, "input is not a covering array");
    let mut red = Reducer::new(st, Params::default(), 2_000_000);
    let mut rng = Rng::new(seed);
    let t0 = Instant::now();
    let mut dl = Deadline(Some(t0 + Duration::from_secs_f64(secs)));
    let start = arr.rows();
    red.run(&mut rng, u64::MAX / 4, 0, &mut dl, &mut |b: &Array| eprintln!("{:.1}s {} rows", t0.elapsed().as_secs_f64(), b.rows()));
    println!("{} -> {} rows in {:.1}s", start, red.best.rows(), t0.elapsed().as_secs_f64());
    if let Ok(p) = std::env::var("OUT") {
        std::fs::write(p, red.best.to_certificate(t, &[format!("reduce_probe from {} rows, seed {}", start, seed)])).unwrap();
    }
}
