//! `leader_tabu_probe t k v d m zeros max_moves tenure seed..`: quotient tabu over
//! coset leaders with the balanced generator (or GENS=row,row,..).
use covarr::anneal::NoStop;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::time::Instant;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = |i: usize| a[i].parse::<u64>().unwrap();
    let (t, k, v, d, m, zeros, moves, tenure) = (p(1) as usize, p(2) as usize, p(3) as u16, p(4) as usize, p(5) as usize, p(6) as usize, p(7), p(8));
    let gens: Vec<u16> = match std::env::var("GENS") {
        Ok(g) => g.split(',').flat_map(|r| r.bytes().map(|b| (b - b'0') as u16)).collect(),
        Err(_) => covarr::coset::balanced_generator(k, v, d, zeros),
    };
    let mut ok = 0;
    for sa in &a[9..] {
        let seed: u64 = sa.parse().unwrap();
        let t0 = Instant::now();
        match covarr::coset::leaders_tabu(t, k, v, &gens, m, moves, tenure, &mut Rng::new(seed), &mut NoStop) {
            Some(ca) => {
                ok += 1;
                println!("seed {seed}: CA({};{t},{k},{v}) ok={} {:.2}s", ca.rows(), verify_uniform(&ca, t).ok(), t0.elapsed().as_secs_f64());
                if let Ok(path) = std::env::var("OUT") {
                    std::fs::write(path, ca.to_certificate(t, &[format!("leader_tabu t={t} k={k} v={v} d={d} m={m} seed={seed}")])).unwrap();
                }
            }
            None => println!("seed {seed}: none {:.2}s", t0.elapsed().as_secs_f64()),
        }
    }
    println!("{ok}/{} succeeded", a.len() - 9);
}
