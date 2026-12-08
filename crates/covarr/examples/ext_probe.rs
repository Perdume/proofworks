//! Extension probe: start from a construction for (t, k0, v), add random
//! columns up to k and random rows up to N, then anneal at fixed N.
//! `ext_probe N t k v k0 seconds seed`
#![allow(clippy::needless_range_loop)]
use covarr::anneal::{Params, State, Stop};
use covarr::array::{Array, Sym};
use covarr::rng::Rng;
use covarr::seeds::Constructor;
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
    let p = |i: usize| a[i].parse::<usize>().unwrap();
    let (n, t, k, v, k0) = (p(1), p(2), p(3), p(4) as u16, p(5));
    let secs: f64 = a[6].parse().unwrap();
    let mut rng = Rng::new(a[7].parse().unwrap());
    let base = Constructor::new().best(t, k0, v).unwrap();
    eprintln!("base {} rows: {}", base.array.rows(), base.how);
    let mut arr = Array::uniform(k, v);
    for r in 0..n {
        let row: Vec<Sym> = (0..k).map(|c| if r < base.array.rows() && c < k0 { base.array.get(r, c) } else { rng.below(v as usize) as Sym }).collect();
        arr.push_row(&row);
    }
    let sp = Space::uniform(&vec![v; k], t).unwrap();
    let mut st = State::new(&sp, None, &arr, &[]);
    let par = Params { t0: env("T0", 0.5), cooling: env("COOL", 0.9999), cool_every: 4096, t_min: env("TMIN", 0.05), random_row: env("RR", 0.05), sample: 1 };
    let t0 = Instant::now();
    let out = st.anneal(&par, &mut rng, u64::MAX, u64::MAX, &mut Deadline(t0, secs));
    println!(
        "{:?} uncovered={} moves={} time={:.2}s verify={}",
        out,
        st.uncovered(),
        st.moves,
        t0.elapsed().as_secs_f64(),
        covarr::verify::verify_uniform(&st.to_array(), t).missing
    );
    if st.uncovered() == 0 {
        print!("{}", st.to_array().to_certificate(t, &[]));
    }
}
