//! Cyclic structured annealing: rows = `orbits` base rows under all k cyclic
//! column shifts + `free` unrestricted rows. `cyc_probe orbits free t k v seconds seed`
#![allow(clippy::needless_range_loop)]
use covarr::anneal::State;
use covarr::array::{Array, Sym};
use covarr::rng::Rng;
use covarr::space::Space;
use std::time::Instant;
fn env(k: &str, d: f64) -> f64 {
    std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d)
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<usize>().unwrap();
    let (orb, free, t, k, v) = (p(1), p(2), p(3), p(4), p(5) as u16);
    let secs: f64 = a[6].parse().unwrap();
    let mut rng = Rng::new(a[7].parse().unwrap());
    let n = orb * k + free;
    let mut x = Array::uniform(k, v);
    let base: Vec<Vec<Sym>> = (0..orb).map(|_| (0..k).map(|_| rng.below(v as usize) as Sym).collect()).collect();
    for b in &base {
        for s in 0..k {
            let row: Vec<Sym> = (0..k).map(|c| b[(c + s) % k]).collect();
            x.push_row(&row);
        }
    }
    for _ in 0..free {
        let row: Vec<Sym> = (0..k).map(|_| rng.below(v as usize) as Sym).collect();
        x.push_row(&row);
    }
    let sp = Space::uniform(&vec![v; k], t).unwrap();
    let mut st = State::new(&sp, None, &x, &[]);
    let mut temp = env("T0", 0.5);
    let cool = env("COOL", 0.9999);
    let tmin = env("TMIN", 0.05);
    let t0 = Instant::now();
    let mut moves = 0u64;
    let mut best = st.uncovered();
    let mut undo: Vec<(usize, usize, Sym)> = Vec::new();
    while st.uncovered() > 0 {
        if moves % 1024 == 0 {
            temp = (temp * cool).max(tmin);
            if t0.elapsed().as_secs_f64() > secs {
                break;
            }
        }
        moves += 1;
        undo.clear();
        let mut d = 0i64;
        let which = rng.below(orb * k + free * k);
        if which < orb * k {
            let (b, j) = (which / k, which % k);
            let old = st.to_cell(b * k, j);
            let mut nv = rng.below(v as usize - 1) as Sym;
            if nv >= old {
                nv += 1;
            }
            for s in 0..k {
                let c = (j + k - s) % k; // row b*k+s, column c holds base[(c+s)%k] = base[j]
                let r = b * k + s;
                undo.push((r, c, st.to_cell(r, c)));
                d += st.set_cell(r, c, nv);
            }
        } else {
            let w = which - orb * k;
            let (r, c) = (orb * k + w / k, w % k);
            let old = st.to_cell(r, c);
            let mut nv = rng.below(v as usize - 1) as Sym;
            if nv >= old {
                nv += 1;
            }
            undo.push((r, c, old));
            d += st.set_cell(r, c, nv);
        }
        if d > 0 && rng.unit() >= (-(d as f64) / temp).exp() {
            for &(r, c, x) in undo.iter().rev() {
                st.set_cell(r, c, x);
            }
        }
        best = best.min(st.uncovered());
    }
    let arr = st.to_array();
    println!(
        "CA({n};{t},{k},{v}) cyclic orbits={orb} free={free}: uncovered={} best={} moves={} time={:.1}s verify_missing={}",
        st.uncovered(),
        best,
        moves,
        t0.elapsed().as_secs_f64(),
        covarr::verify::verify_uniform(&arr, t).missing
    );
    if st.uncovered() == 0 {
        print!("{}", arr.to_certificate(t, &[format!("cyclic structured annealing: {orb} orbits of {k} column shifts + {free} free rows")]));
    }
}
