//! `postopt_hunt LIST OUTDIR MOVES THREADS`, each line of LIST
//! `path t v best_N`: covarr's reducer (row deletion + annealing repair)
//! started from a published best array, one array per thread. A result
//! below best_N is verified and written to OUTDIR. Prints
//! `path t v k N best_N result seconds`.
use covarr::anneal::NoStop;
use covarr::array::{Array, Sym};
use covarr::engine::{Options, Problem, reduce};
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let list: Vec<String> = std::fs::read_to_string(&a[1]).unwrap().lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let outdir = a[2].clone();
    let moves: u64 = a[3].parse().unwrap();
    let threads: usize = a[4].parse().unwrap();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= list.len() {
                        break;
                    }
                    let f: Vec<&str> = list[i].split_whitespace().collect();
                    let (path, t, v, best): (&str, usize, u16, usize) = (f[0], f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
                    let t0 = Instant::now();
                    let mut rng = Rng::new(1 + i as u64);
                    let rows: Vec<Vec<Sym>> = std::fs::read_to_string(path)
                        .unwrap()
                        .lines()
                        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                        .map(|l| l.split_whitespace().map(|x| if x == "NA" { rng.below(v as usize) as Sym } else { x.parse().unwrap() }).collect())
                        .collect();
                    let k = rows[0].len();
                    let start = Array::from_rows(vec![v; k], &rows);
                    assert!(verify_uniform(&start, t).ok(), "{path}");
                    let p = Problem::uniform(t, k, v);
                    let prep = p.prepare().unwrap();
                    let o = Options { seed: 1 + i as u64, max_moves: moves, patience: moves / 8, ..Default::default() };
                    let (res, _) = reduce(&prep, &p, start, &o, &mut rng, &mut NoStop);
                    let ok = verify_uniform(&res, t).ok();
                    let tag = if ok && res.rows() < best { "RECORD" } else { "-" };
                    if tag == "RECORD" {
                        std::fs::write(
                            format!("{outdir}/CA_{}_{t}_{k}_{v}.ca", res.rows()),
                            res.to_certificate(t, &[format!("postopt_hunt from {path} (best known {best})")]),
                        )
                        .unwrap();
                    }
                    println!("{path}\t{t}\t{v}\t{k}\t{}\t{best}\t{}\t{tag}\t{:.1}", rows.len(), res.rows(), t0.elapsed().as_secs_f64());
                }
            });
        }
    });
}
