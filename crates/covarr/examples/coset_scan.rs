//! `coset_scan t v k N moves seeds [zeros..]`: for every d with v^d | N and
//! m = N / v^d >= 2, run the quotient leader tabu with balanced generators
//! (each zero-column count given, default 0..P) and report success or the
//! fewest uncovered classes.
use covarr::anneal::NoStop;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<u64>().unwrap();
    let (t, v, k, n, moves, seeds) = (p(1) as usize, p(2) as u16, p(3) as usize, p(4) as usize, p(5), p(6));
    let ten: u64 = std::env::var("TEN").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
    let only_d: Option<usize> = std::env::var("D").ok().and_then(|s| s.parse().ok());
    let vu = v as usize;
    let mut d = 1;
    while vu.pow(d as u32) * 2 <= n {
        if n % vu.pow(d as u32) == 0 && only_d.is_none_or(|x| x == d) {
            let m = n / vu.pow(d as u32);
            let pts = (vu.pow(d as u32) - 1) / (vu - 1);
            let zs: Vec<usize> = if a.len() > 7 { a[7..].iter().map(|x| x.parse().unwrap()).collect() } else { (0..pts.min(k)).collect() };
            for &z in &zs {
                let g = covarr::coset::balanced_generator(k, v, d, z);
                let t0 = Instant::now();
                let mut best = usize::MAX;
                let mut won = None;
                for s in 1..=seeds {
                    let (res, b) = {
                        let r = covarr::coset::leaders_tabu_run(t, k, v, &g, m, moves, u64::MAX, ten, &mut Rng::new(s), &mut NoStop);
                        (r.array, r.best_uncovered)
                    };
                    best = best.min(b);
                    if let Some(ca) = res {
                        assert!(verify_uniform(&ca, t).ok());
                        won = Some((s, ca));
                        break;
                    }
                }
                match won {
                    Some((s, ca)) => {
                        println!("FOUND CA({n};{t},{k},{v}) d={d} m={m} zeros={z} seed={s} {:.2}s", t0.elapsed().as_secs_f64());
                        let path = format!("{}/CA_{n}_{t}_{k}_{v}.ca", std::env::var("OUTDIR").unwrap_or("/tmp".into()));
                        std::fs::write(&path, ca.to_certificate(t, &[format!("covarr coset leader tabu d={d} m={m} zeros={z} seed={s}")])).unwrap();
                    }
                    None => println!(
                        "none  CA({n};{t},{k},{v}) d={d} m={m} zeros={z} best_uncovered={} {:.2}s",
                        if best == usize::MAX { -1 } else { best as i64 },
                        t0.elapsed().as_secs_f64()
                    ),
                }
            }
        }
        d += 1;
    }
}
