//! Fixed-size annealing probe: `sa_probe N t k v seconds seed`.
//! Env overrides: T0, COOL, EVERY, TMIN, RR.
#![allow(clippy::needless_range_loop)]
use covarr::anneal::{Params, State, Stop};
use covarr::array::{Array, Sym};
use covarr::rng::Rng;
use covarr::space::Space;
use std::time::Instant;

struct Deadline(Instant, f64);
impl Stop for Deadline {
    fn expired(&mut self) -> bool {
        self.0.elapsed().as_secs_f64() > self.1
    }
}
fn env(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: usize = a[1].parse().unwrap();
    let t: usize = a[2].parse().unwrap();
    let k: usize = a[3].parse().unwrap();
    let v: u16 = a[4].parse().unwrap();
    let secs: f64 = a[5].parse().unwrap();
    let seed: u64 = a[6].parse().unwrap();
    let levels = vec![v; k];
    let sp = Space::uniform(&levels, t).unwrap();
    let mut rng = Rng::new(seed);
    let mut arr = Array::new(levels.clone());
    for _ in 0..n {
        let row: Vec<Sym> = (0..k).map(|_| rng.below(v as usize) as Sym).collect();
        arr.push_row(&row);
    }
    let fixcols = env("FIXCOLS", 0.0) as usize;
    for c in 0..fixcols {
        for r in 0..n {
            // column c: binary expansion pattern (balanced, independent)
            arr.set(r, c, (((r * (v as usize)) >> c) / n % (v as usize)) as Sym);
        }
    }
    let mut st = State::new(&sp, None, &arr, &[]);
    if fixcols > 0 {
        let cells: Vec<(usize, usize)> = (0..n).flat_map(|r| (0..fixcols).map(move |c| (r, c))).collect();
        st.pin(0, &cells);
    }
    let p = Params {
        t0: env("T0", 1.0),
        cooling: env("COOL", 0.995),
        cool_every: env("EVERY", 2048.0) as u64,
        t_min: env("TMIN", 0.05),
        random_row: env("RR", 0.05),
        sample: env("SAMPLE", 1.0) as usize,
    };
    let t0 = Instant::now();
    let mut stop = Deadline(t0, secs);
    let ok = st.anneal(&p, &mut rng, u64::MAX, u64::MAX, &mut stop);
    let el = t0.elapsed().as_secs_f64();
    let out = st.to_array();
    let miss = covarr::verify::verify_uniform(&out, t).missing;
    println!(
        "CA(N={n};t={t},k={k},v={v}) {} moves={} time={:.2}s rate={:.0}/s uncovered={} verify_missing={}",
        if ok == covarr::anneal::Outcome::Solved { "FOUND" } else { "FAIL" },
        st.moves,
        el,
        st.moves as f64 / el,
        st.uncovered(),
        miss
    );
}
