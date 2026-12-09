//! `record_hunt bounds.tsv OUTDIR WORK GROUP_MOVES THREADS [t v kmin kmax]`
//!
//! For every instance of research/covarr/bounds.tsv with a prime v, measures
//! how small covarr's structured searches get, starting from
//! S = best_N + best_N / 4 + 4 (exclusive) and descending while they succeed:
//! (1) the coset-union portfolio of `ca` (`coset::portfolio`, `run_job`,
//! WORK per job) and (2) the symbol-group search (every spec of
//! `cyclic::specs`, GROUP_MOVES each). Prints one TSV line per instance:
//! t v k best_N coset_min group_min gap detail seconds. Any array smaller
//! than best_N is verified and written to OUTDIR/CA_N_t_k_v.ca.
use covarr::anneal::NoStop;
use covarr::coset;
use covarr::cyclic;
use covarr::rng::Rng;
use covarr::verify::verify_uniform;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).unwrap();
    let outdir = a[2].clone();
    let work: u64 = a[3].parse().unwrap();
    let gmoves: u64 = a[4].parse().unwrap();
    let threads: usize = a[5].parse().unwrap();
    let filt: Option<(usize, u16, usize, usize)> =
        (a.len() > 9).then(|| (a[6].parse().unwrap(), a[7].parse().unwrap(), a[8].parse().unwrap(), a[9].parse().unwrap()));
    let mut inst = Vec::new();
    for l in text.lines().skip(1) {
        let f: Vec<&str> = l.split('\t').collect();
        let (t, v, k, n): (usize, u16, usize, usize) = (f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
        if v == 4 || filt.is_some_and(|(ft, fv, k0, k1)| ft != t || fv != v || k < k0 || k > k1) {
            continue;
        }
        inst.push((t, v, k, n));
    }
    let next = AtomicUsize::new(0);
    let lines: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= inst.len() {
                        break;
                    }
                    let (t, v, k, best) = inst[i];
                    let t0 = Instant::now();
                    let vu = v as usize;
                    let start = best + best / 4 + 4;
                    // (1) the coset-union portfolio, descending from `start`.
                    let mut cmin = usize::MAX;
                    let mut det = String::new();
                    let lower = vu.pow(t as u32);
                    for (j, job) in coset::portfolio(t, k, v, start).into_iter().enumerate() {
                        let mut rng = Rng::new(1 + j as u64);
                        if let Some(ca) = coset::run_job(t, k, v, job, start, lower, work, &mut rng, &mut NoStop) {
                            assert!(verify_uniform(&ca, t).ok());
                            det.push_str(&format!(" d{}z{}:{}", job.d, job.zeros, ca.rows()));
                            if ca.rows() < cmin {
                                cmin = ca.rows();
                                if cmin < best {
                                    let p = format!("{outdir}/CA_{}_{t}_{k}_{v}.ca", ca.rows());
                                    std::fs::write(
                                        &p,
                                        ca.to_certificate(t, &[format!("record_hunt coset d={} zeros={} (best known {best})", job.d, job.zeros)]),
                                    )
                                    .unwrap();
                                }
                            }
                        }
                    }
                    // (2) symbol-group search, descending from `start`.
                    let mut gmin = usize::MAX;
                    if gmoves > 0 {
                        for spec in cyclic::specs(v, t, k) {
                            let mult = spec.multiplier(vu, k);
                            let fixed = if spec.constant_rows { vu } else { 0 };
                            let m = start.saturating_sub(fixed).div_ceil(mult);
                            let mut rng = Rng::new(7 + k as u64);
                            if let Some(ca) = cyclic::search(t, k, v, spec, m.max(1), 0, gmoves, 200_000, &mut rng, &mut NoStop) {
                                if !verify_uniform(&ca, t).ok() {
                                    continue;
                                }
                                det.push_str(&format!(" {}:{}", spec.name(), ca.rows()));
                                if ca.rows() < gmin {
                                    gmin = ca.rows();
                                    if gmin < best {
                                        let p = format!("{outdir}/CA_{}_{t}_{k}_{v}.ca", ca.rows());
                                        std::fs::write(&p, ca.to_certificate(t, &[format!("record_hunt symbol group {} (best known {best})", spec.name())]))
                                            .unwrap();
                                    }
                                }
                            }
                        }
                    }
                    let f = |x: usize| if x == usize::MAX { "-".to_string() } else { x.to_string() };
                    let m = cmin.min(gmin);
                    let gap = if m == usize::MAX { "-".to_string() } else { (m as i64 - best as i64).to_string() };
                    let line = format!("{t}\t{v}\t{k}\t{best}\t{}\t{}\t{gap}\t{}\t{:.1}", f(cmin), f(gmin), det.trim(), t0.elapsed().as_secs_f64());
                    println!("{line}");
                    lines.lock().unwrap().push((i, line));
                }
            });
        }
    });
}
