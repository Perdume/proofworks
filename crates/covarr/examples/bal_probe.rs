//! Column-balanced annealing at fixed N: every column keeps its symbol
//! counts (moves swap two cells of one column). `bal_probe N t k v seconds seed`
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
    let (n, t, k, v) = (p(1), p(2), p(3), p(4) as u16);
    let secs: f64 = a[5].parse().unwrap();
    let mut rng = Rng::new(a[6].parse().unwrap());
    let mut cols: Vec<Vec<Sym>> = (0..k)
        .map(|_| {
            let mut c: Vec<Sym> = (0..n).map(|r| (r % v as usize) as Sym).collect();
            rng.shuffle(&mut c);
            c
        })
        .collect();
    let _ = &mut cols;
    let mut x = Array::uniform(k, v);
    for r in 0..n {
        let row: Vec<Sym> = (0..k).map(|c| cols[c][r]).collect();
        x.push_row(&row);
    }
    let sp = Space::uniform(&vec![v; k], t).unwrap();
    let mut st = State::new(&sp, None, &x, &[]);
    let mut temp = env("T0", 0.5);
    let cool = env("COOL", 0.99995);
    let tmin = env("TMIN", 0.05);
    let t0 = Instant::now();
    let mut moves = 0u64;
    let mut best = st.uncovered();
    let mut tup = Vec::new();
    while st.uncovered() > 0 {
        if moves % 4096 == 0 {
            temp = (temp * cool).max(tmin);
            if t0.elapsed().as_secs_f64() > secs {
                break;
            }
        }
        moves += 1;
        let g = st.uncovered_at(rng.below(st.uncovered()));
        let s = sp.decode(g, &mut tup);
        let sc = sp.set_cols(s);
        // best-matching row
        let mut bm = usize::MAX;
        let mut cand = Vec::new();
        for r in 0..n {
            let m = sc.iter().enumerate().filter(|&(j, &c)| st.to_cell(r, c as usize) != tup[j]).count();
            if m < bm {
                bm = m;
                cand.clear();
            }
            if m == bm {
                cand.push(r);
            }
        }
        let r = cand[rng.below(cand.len())];
        let mis: Vec<usize> = (0..sc.len()).filter(|&j| st.to_cell(r, sc[j] as usize) != tup[j]).collect();
        let j = mis[rng.below(mis.len())];
        let c = sc[j] as usize;
        let want = tup[j];
        let old = st.to_cell(r, c);
        // partner row holding `want` in column c
        let partners: Vec<usize> = (0..n).filter(|&q| q != r && st.to_cell(q, c) == want).collect();
        let r2 = partners[rng.below(partners.len())];
        let d = st.set_cell(r, c, want) + st.set_cell(r2, c, old);
        if d > 0 && rng.unit() >= (-(d as f64) / temp).exp() {
            st.set_cell(r2, c, want);
            st.set_cell(r, c, old);
        }
        best = best.min(st.uncovered());
    }
    let arr = st.to_array();
    println!(
        "CA({n};{t},{k},{v}) balanced: uncovered={} best={} moves={} time={:.1}s verify_missing={}",
        st.uncovered(),
        best,
        moves,
        t0.elapsed().as_secs_f64(),
        covarr::verify::verify_uniform(&arr, t).missing
    );
    if st.uncovered() == 0 {
        print!("{}", arr.to_certificate(t, &["column-balanced annealing".to_string()]));
    }
}
