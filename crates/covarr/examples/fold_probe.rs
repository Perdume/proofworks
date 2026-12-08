//! Fold-over structured search for binary CA(2h; t, k+1, 2):
//! X = [A 0; !A 1] with A an h x k array; moves flip A[r][c] and !A[r][c] together.
//! `fold_probe h t k seconds seed`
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
    let (h, t, k) = (p(1), p(2), p(3));
    let secs: f64 = a[4].parse().unwrap();
    let mut rng = Rng::new(a[5].parse().unwrap());
    let kk = k + 1;
    let mut x = Array::uniform(kk, 2);
    let mut a0 = vec![vec![0 as Sym; k]; h];
    for r in 0..h {
        for c in 0..k {
            a0[r][c] = rng.below(2) as Sym;
        }
    }
    for half in 0..2 {
        for r in 0..h {
            let mut row: Vec<Sym> = a0[r].iter().map(|&b| b ^ half as Sym).collect();
            row.push(half as Sym);
            x.push_row(&row);
        }
    }
    let sp = Space::uniform(&vec![2; kk], t).unwrap();
    let mut st = State::new(&sp, None, &x, &[]);
    let mut temp = env("T0", 0.5);
    let cool = env("COOL", 0.99995);
    let tmin = env("TMIN", 0.05);
    let t0 = Instant::now();
    let mut moves = 0u64;
    let mut best = st.uncovered();
    while st.uncovered() > 0 {
        if moves % 4096 == 0 {
            temp = (temp * cool).max(tmin);
            if t0.elapsed().as_secs_f64() > secs {
                break;
            }
        }
        moves += 1;
        let r = rng.below(h);
        let c = rng.below(k);
        let cur = st.to_cell(r, c);
        let d = st.set_cell(r, c, cur ^ 1) + st.set_cell(r + h, c, cur);
        if d > 0 && rng.unit() >= (-(d as f64) / temp).exp() {
            st.set_cell(r, c, cur);
            st.set_cell(r + h, c, cur ^ 1);
        }
        best = best.min(st.uncovered());
    }
    let arr = st.to_array();
    println!(
        "CA({};{t},{kk},2) fold: uncovered={} best={} moves={} time={:.1}s verify_missing={}",
        2 * h,
        st.uncovered(),
        best,
        moves,
        t0.elapsed().as_secs_f64(),
        covarr::verify::verify_uniform(&arr, t).missing
    );
    if st.uncovered() == 0 {
        print!("{}", arr.to_certificate(t, &[format!("fold-over structured search h={h}")]));
    }
}
