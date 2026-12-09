//! `extend_hunt LIST OUTDIR MOVES` where each line of LIST is
//! `path t v best_next` (best_next = best known N for k + 1 columns).
//!
//! Post-optimisation of published best arrays (research/covarr/records):
//! read CA(N; t, k, v) (one run per line, 0-based symbols, `NA` = any),
//! add one column chosen by tabu search to leave as few uncovered t-tuples as
//! possible, cover the rest greedily with extra rows, then let covarr's
//! reducer delete rows. A result with fewer than best_next rows is a
//! CA(N'; t, k + 1, v) below the best known size; it is verified and written
//! to OUTDIR. Prints one TSV line per array.
use covarr::anneal::NoStop;
use covarr::array::{Array, Sym};
use covarr::engine::{Options, Problem, reduce};
use covarr::rng::Rng;
use covarr::space::for_each_combination;
use covarr::verify::verify_uniform;
use std::time::Instant;

fn read_array(path: &str, v: u16, rng: &mut Rng) -> Vec<Vec<Sym>> {
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split_whitespace().map(|x| if x == "NA" { rng.below(v as usize) as Sym } else { x.parse().unwrap() }).collect())
        .collect()
}

/// Groups of rows (one per (t-1)-set of old columns and pattern) that must see
/// every symbol in the new column.
fn groups(rows: &[Vec<Sym>], t: usize, v: usize) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
    let k = rows[0].len();
    let n = rows.len();
    let mut members: Vec<Vec<u32>> = Vec::new();
    let mut of_row: Vec<Vec<u32>> = vec![Vec::new(); n];
    for_each_combination(k, t - 1, |cols| {
        let base = members.len();
        let np = v.pow((t - 1) as u32);
        members.extend((0..np).map(|_| Vec::new()));
        for (i, r) in rows.iter().enumerate() {
            let mut p = 0;
            for &c in cols {
                p = p * v + r[c] as usize;
            }
            members[base + p].push(i as u32);
            of_row[i].push((base + p) as u32);
        }
    });
    (members, of_row)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let list = std::fs::read_to_string(&a[1]).unwrap();
    let outdir = &a[2];
    let moves: u64 = a[3].parse().unwrap();
    for line in list.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (path, t, v, best_next): (&str, usize, u16, usize) = (f[0], f[1].parse().unwrap(), f[2].parse().unwrap(), f[3].parse().unwrap());
        let t0 = Instant::now();
        let mut rng = Rng::new(1);
        let rows = read_array(path, v, &mut rng);
        let (n, k, vu) = (rows.len(), rows[0].len(), v as usize);
        let old = Array::from_rows(vec![v; k], &rows);
        assert!(verify_uniform(&old, t).ok(), "{path} is not a CA of strength {t}");
        // (1) the new column: minimise uncovered (group, symbol) pairs.
        let (members, of_row) = groups(&rows, t, vu);
        let ng = members.len();
        let mut best_x: Vec<Sym> = Vec::new();
        let mut best_cost = usize::MAX;
        for restart in 0..8 {
            let mut x: Vec<Sym> = (0..n).map(|_| rng.below(vu) as Sym).collect();
            let mut cnt = vec![0u16; ng * vu];
            for (i, gs) in of_row.iter().enumerate() {
                for &g in gs {
                    cnt[g as usize * vu + x[i] as usize] += 1;
                }
            }
            let mut cost: usize = (0..ng * vu).filter(|&j| cnt[j] == 0).count();
            let mut tabu = vec![0u64; n * vu];
            let mut localbest = cost;
            for step in 1..=20_000u64 {
                if cost == 0 {
                    break;
                }
                let mut bd = i64::MAX;
                let mut ch = (0, 0);
                let mut ties = 0;
                for i in 0..n {
                    for s in 0..vu {
                        if s == x[i] as usize {
                            continue;
                        }
                        let mut d = 0i64;
                        for &g in &of_row[i] {
                            let g = g as usize * vu;
                            d += (cnt[g + x[i] as usize] == 1) as i64 - (cnt[g + s] == 0) as i64;
                        }
                        if tabu[i * vu + s] > step && (cost as i64 + d) >= localbest as i64 {
                            continue;
                        }
                        if d < bd {
                            bd = d;
                            ch = (i, s);
                            ties = 1;
                        } else if d == bd {
                            ties += 1;
                            if rng.below(ties) == 0 {
                                ch = (i, s);
                            }
                        }
                    }
                }
                let (i, s) = ch;
                for &g in &of_row[i] {
                    let g = g as usize * vu;
                    cnt[g + x[i] as usize] -= 1;
                    if cnt[g + x[i] as usize] == 0 {
                        cost += 1;
                    }
                    if cnt[g + s] == 0 {
                        cost -= 1;
                    }
                    cnt[g + s] += 1;
                }
                tabu[i * vu + x[i] as usize] = step + 1 + rng.below(4) as u64;
                x[i] = s as Sym;
                localbest = localbest.min(cost);
                if cost < best_cost {
                    best_cost = cost;
                    best_x = x.clone();
                }
            }
            let _ = restart;
            if best_cost == 0 {
                break;
            }
        }
        // (2) cover what is left with extra rows (greedy), then (3) reduce.
        let mut ext: Vec<Vec<Sym>> = rows.iter().zip(&best_x).map(|(r, &x)| r.iter().copied().chain([x]).collect()).collect();
        let p = Problem::uniform(t, k + 1, v);
        let prep = p.prepare().unwrap();
        let mut extra = 0;
        loop {
            let arr = Array::from_rows(vec![v; k + 1], &ext);
            let rep = verify_uniform(&arr, t);
            if rep.ok() {
                break;
            }
            // Missing tuple -> new row with it, other cells copied from a random row.
            let (cols, syms) = rep.example.unwrap();
            let mut row = ext[rng.below(n)].clone();
            for (c, s) in cols.iter().zip(syms) {
                row[*c] = s;
            }
            ext.push(row);
            extra += 1;
        }
        let start = Array::from_rows(vec![v; k + 1], &ext);
        let o = Options { seed: 1, max_moves: moves, patience: moves / 4, ..Default::default() };
        let (res, _) = reduce(&prep, &p, start, &o, &mut rng, &mut NoStop);
        let ok = verify_uniform(&res, t).ok();
        let tag = if ok && res.rows() < best_next { "RECORD" } else { "-" };
        if tag == "RECORD" {
            std::fs::write(
                format!("{outdir}/CA_{}_{t}_{}_{v}.ca", res.rows(), k + 1),
                res.to_certificate(t, &[format!("extend_hunt from {path} (best known for k+1: {best_next})")]),
            )
            .unwrap();
        }
        println!("{t}\t{v}\t{k}\t{n}\t{}\t{best_next}\t{best_cost}\t{extra}\t{}\t{tag}\t{:.1}", k + 1, res.rows(), t0.elapsed().as_secs_f64());
    }
}
