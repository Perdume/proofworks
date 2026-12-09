//! `diff_probe t k v start_rows max_moves seed`: symbol-cyclic search.
#![allow(clippy::needless_range_loop)]
use covarr::anneal::NoStop;
use covarr::cyclic::search;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<u64>().unwrap();
    let (t, k, v, start, moves, seed) = (p(1) as usize, p(2) as usize, p(3) as u16, p(4) as usize, p(5), p(6));
    let pat: u64 = std::env::var("PAT").ok().and_then(|s| s.parse().ok()).unwrap_or(500_000);
    let t0 = Instant::now();
    let mut rng = Rng::new(seed);
    let cr = std::env::var("CONST").map(|s| s == "1").unwrap_or(true);
    let grp = if std::env::var("GROUP").map(|s| s == "affine").unwrap_or(false) { covarr::cyclic::Group::Affine } else { covarr::cyclic::Group::Cyclic };
    let spec = covarr::cyclic::Spec { group: grp, constant_rows: cr, cyclic_cols: std::env::var("ROT").map(|s| s == "1").unwrap_or(false) };
    let target: usize = std::env::var("TARGET").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    match search(t, k, v, spec, start, target, moves, pat, &mut rng, &mut NoStop) {
        Some(ca) => {
            let ok = verify_uniform(&ca, t).ok();
            println!("CA({};{},{},{}) ok={} {:.1}s", ca.rows(), t, k, v, ok, t0.elapsed().as_secs_f64());
            if let Ok(path) = std::env::var("OUT") {
                std::fs::write(path, ca.to_certificate(t, &[])).unwrap();
            }
        }
        None => println!("none {:.1}s", t0.elapsed().as_secs_f64()),
    }
}
