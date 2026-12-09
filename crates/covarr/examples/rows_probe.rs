//! `rows_probe t k v d zeros m r work seed..`: coset union of a balanced code
//! (or GENS=row,row,..) plus r free rows, by `coset::leaders_rows_tabu_run`.
use covarr::anneal::NoStop;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<u64>().unwrap();
    let (t, k, v, d, z, m, r, work) = (p(1) as usize, p(2) as usize, p(3) as u16, p(4) as usize, p(5) as usize, p(6) as usize, p(7) as usize, p(8));
    let ten: u64 = std::env::var("TEN").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    let gens: Vec<u16> = match std::env::var("GENS") {
        Ok(g) => g.split(',').flat_map(|r| r.bytes().map(|b| (b - b'0') as u16)).collect(),
        Err(_) => covarr::coset::balanced_generator(k, v, d, z),
    };
    let n = m * (v as usize).pow((gens.len() / k) as u32) + r;
    for sa in &a[9..] {
        let seed: u64 = sa.parse().unwrap();
        let t0 = Instant::now();
        let res = covarr::coset::leaders_rows_tabu_run(t, k, v, &gens, m, r, u64::MAX, work, ten, &mut Rng::new(seed), &mut NoStop);
        match res.array {
            Some(ca) => {
                let ok = verify_uniform(&ca, t).ok();
                println!("seed {seed}: FOUND CA({};{t},{k},{v}) ok={ok} steps={} {:.2}s", ca.rows(), res.steps, t0.elapsed().as_secs_f64());
                if ok {
                    let dir = std::env::var("OUTDIR").unwrap_or("/tmp".into());
                    std::fs::write(
                        format!("{dir}/CA_{}_{t}_{k}_{v}.ca", ca.rows()),
                        ca.to_certificate(t, &[format!("coset+rows d={d} zeros={z} m={m} r={r} seed={seed}")]),
                    )
                    .unwrap();
                }
            }
            None => println!(
                "seed {seed}: none CA({n};{t},{k},{v}) best_uncovered={} steps={} {:.2}s",
                res.best_uncovered as i64,
                res.steps,
                t0.elapsed().as_secs_f64()
            ),
        }
    }
}
