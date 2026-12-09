//! `coset_probe t k v d m max_moves seed`: union-of-cosets search; writes $OUT.
//! With `GENS=row,row,..` (d rows of k digits) the generator is fixed and only
//! the coset leaders move.
use covarr::anneal::NoStop;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<u64>().unwrap();
    let (t, k, v, d, m, moves, seed) = (p(1) as usize, p(2) as usize, p(3) as u16, p(4) as usize, p(5) as usize, p(6), p(7));
    let t0 = Instant::now();
    let pat: u64 = std::env::var("PAT").ok().and_then(|s| s.parse().ok()).unwrap_or(200_000);
    let e = |n: &str, d: f64| std::env::var(n).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
    let kn = covarr::coset::Knobs { t0: e("T0", 0.6), cooling: e("COOL", 0.999), t_min: e("TMIN", 0.08), gen_every: e("GEN", 4.0) as usize };
    let fixed: Option<Vec<u16>> = std::env::var("GENS").ok().map(|g| g.split(',').flat_map(|r| r.bytes().map(|b| (b - b'0') as u16)).collect());
    let res = match &fixed {
        Some(g) => covarr::coset::search_leaders(t, k, v, g, m, moves, pat, kn, &mut Rng::new(seed), &mut NoStop),
        None => covarr::coset::search_with(t, k, v, d, m, moves, pat, kn, &mut Rng::new(seed), &mut NoStop),
    };
    match res {
        Some(ca) => {
            println!("CA({};{},{},{}) ok={} {:.1}s", ca.rows(), t, k, v, verify_uniform(&ca, t).ok(), t0.elapsed().as_secs_f64());
            if let Ok(path) = std::env::var("OUT") {
                std::fs::write(path, ca.to_certificate(t, &[format!("covarr coset::search t={t} k={k} v={v} d={d} m={m} seed={seed}")])).unwrap();
            }
        }
        None => println!("none {:.1}s", t0.elapsed().as_secs_f64()),
    }
}
