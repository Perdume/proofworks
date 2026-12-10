//! `extend2 LIST OUTDIR STEPS MOVES THREADS [SEED]`: column extension of published
//! best arrays, one array per thread. Each line of LIST is
//! `path t v b1 [b2 ...]` with b_j the best known size for k + j columns.
//!
//! One extension step adds a column to CA(N; t, k, v):
//! 1. tabu search over the new column (STEPS moves, incremental deltas)
//!    minimises the uncovered (group, symbol) pairs, a group being the rows
//!    that share a pattern on t - 1 old columns;
//! 2. extra rows, each built by coordinate ascent to cover as many of the
//!    remaining pairs as possible;
//! 3. covarr's reducer (row deletion with annealing repair, MOVES moves).
//!
//! The result is extended again while b_j are left. A result with fewer
//! rows than b_j is verified and written to OUTDIR as `CA_N_t_k_v_L.ca`, L
//! being its line of LIST (from 1); every step is also written as
//! `ext_N_t_k_v_L_sSEED.ca`, so chains never overwrite each other. Prints one
//! TSV line per step:
//! `path t v k+j N_start uncovered extra N_ext N_final b_j tag secs`.
use covarr::anneal::NoStop;
use covarr::array::{Array, Sym};
use covarr::engine::{Options, Problem, reduce};
use covarr::rng::Rng;
use covarr::space::for_each_combination;
use covarr::verify::verify_uniform;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn read_array(path: &str, v: u16, rng: &mut Rng) -> Vec<Vec<Sym>> {
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| l.split_whitespace().map(|x| if x == "NA" || x == "-" { rng.below(v as usize) as Sym } else { x.parse().unwrap() }).collect())
        .collect()
}

/// The (t-1)-subsets of the old columns, and for every column the subsets
/// that hold it with the place value of the column in the pattern.
struct Sets {
    sets: Vec<Vec<usize>>,
    by_col: Vec<Vec<(u32, u32)>>,
    vp: usize,
}

impl Sets {
    fn new(k: usize, s: usize, v: usize) -> Self {
        let mut sets = Vec::new();
        for_each_combination(k, s, |c| sets.push(c.to_vec()));
        let mut by_col = vec![Vec::new(); k];
        for (i, c) in sets.iter().enumerate() {
            for (j, &col) in c.iter().enumerate() {
                by_col[col].push((i as u32, v.pow((s - 1 - j) as u32) as u32));
            }
        }
        Sets { sets, by_col, vp: v.pow(s as u32) }
    }
    fn pattern(&self, i: usize, row: &[Sym], v: usize) -> usize {
        self.sets[i].iter().fold(0, |p, &c| p * v + row[c] as usize)
    }
}

/// Tabu search over the new column; returns the column and its number of
/// uncovered (group, symbol) pairs.
fn column_tabu(rows: &[Vec<Sym>], sets: &Sets, v: usize, steps: u64, rng: &mut Rng) -> (Vec<Sym>, usize) {
    let n = rows.len();
    let ng = sets.sets.len() * sets.vp;
    let of_row: Vec<Vec<u32>> = rows.iter().map(|r| (0..sets.sets.len()).map(|i| (i * sets.vp + sets.pattern(i, r, v)) as u32).collect()).collect();
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); ng];
    for (i, gs) in of_row.iter().enumerate() {
        for &g in gs {
            members[g as usize].push(i as u32);
        }
    }
    let mut x: Vec<Sym> = (0..n).map(|_| rng.below(v) as Sym).collect();
    let mut cnt = vec![0u32; ng * v];
    for (i, gs) in of_row.iter().enumerate() {
        for &g in gs {
            cnt[g as usize * v + x[i] as usize] += 1;
        }
    }
    let mut cost = cnt.iter().filter(|&&c| c == 0).count();
    // delta[i * v + s]: change of cost when x[i] becomes s.
    let mut delta = vec![0i64; n * v];
    let contrib = |cnt: &[u32], g: usize, xi: usize, s: usize| -> i64 { (cnt[g * v + xi] == 1) as i64 - (cnt[g * v + s] == 0) as i64 };
    for i in 0..n {
        for s in 0..v {
            if s != x[i] as usize {
                delta[i * v + s] = of_row[i].iter().map(|&g| contrib(&cnt, g as usize, x[i] as usize, s)).sum();
            }
        }
    }
    let (mut best_x, mut best) = (x.clone(), cost);
    let mut tabu = vec![0u64; n * v];
    let tenure = 2 + n / 50;
    for step in 1..=steps {
        if cost == 0 {
            break;
        }
        let (mut bd, mut ch, mut ties) = (i64::MAX, (0usize, 0usize), 0usize);
        for i in 0..n {
            for s in 0..v {
                if s == x[i] as usize {
                    continue;
                }
                let d = delta[i * v + s];
                if tabu[i * v + s] > step && cost as i64 + d >= best as i64 {
                    continue;
                }
                if d < bd {
                    (bd, ch, ties) = (d, (i, s), 1);
                } else if d == bd {
                    ties += 1;
                    if rng.below(ties) == 0 {
                        ch = (i, s);
                    }
                }
            }
        }
        if bd == i64::MAX {
            continue;
        }
        let (i, s) = ch;
        let a = x[i] as usize;
        for &g in &of_row[i] {
            let g = g as usize;
            for &j in &members[g] {
                let j = j as usize;
                let xj = x[j] as usize;
                for u in 0..v {
                    if u != xj {
                        delta[j * v + u] -= contrib(&cnt, g, xj, u);
                    }
                }
            }
            if cnt[g * v + a] == 1 {
                cost += 1;
            }
            cnt[g * v + a] -= 1;
            if cnt[g * v + s] == 0 {
                cost -= 1;
            }
            cnt[g * v + s] += 1;
            x[i] = s as Sym;
            for &j in &members[g] {
                let j = j as usize;
                let xj = x[j] as usize;
                for u in 0..v {
                    if u != xj {
                        delta[j * v + u] += contrib(&cnt, g, xj, u);
                    }
                }
            }
            x[i] = a as Sym;
        }
        // Row i's own deltas depend on its value: recompute them.
        x[i] = s as Sym;
        for u in 0..v {
            delta[i * v + u] = if u == s { 0 } else { of_row[i].iter().map(|&g| contrib(&cnt, g as usize, s, u)).sum() };
        }
        tabu[i * v + a] = step + tenure as u64 + rng.below(tenure + 1) as u64;
        if cost < best {
            best = cost;
            best_x.clone_from(&x);
        }
    }
    (best_x, best)
}

/// Extra rows covering the uncovered (group, symbol) pairs left by `col`.
fn extra_rows(rows: &[Vec<Sym>], col: &[Sym], sets: &Sets, v: usize, rng: &mut Rng) -> Vec<Vec<Sym>> {
    let k = rows[0].len();
    let ns = sets.sets.len();
    let mut unc = vec![true; ns * sets.vp * v];
    for (r, &x) in rows.iter().zip(col) {
        for i in 0..ns {
            unc[(i * sets.vp + sets.pattern(i, r, v)) * v + x as usize] = false;
        }
    }
    let mut left = unc.iter().filter(|&&u| u).count();
    let mut out = Vec::new();
    while left > 0 {
        let mut best_row: Vec<Sym> = Vec::new();
        let mut best_gain = 0usize;
        for _try in 0..6 {
            // Seed with a random uncovered pair.
            let mut pick = rng.below(left);
            let mut seed = 0;
            for (j, &u) in unc.iter().enumerate() {
                if u {
                    if pick == 0 {
                        seed = j;
                        break;
                    }
                    pick -= 1;
                }
            }
            let s = seed % v;
            let (si, mut p) = ((seed / v) / sets.vp, (seed / v) % sets.vp);
            let mut row: Vec<Sym> = rows[rng.below(rows.len())].clone();
            for &c in sets.sets[si].iter().rev() {
                row[c] = (p % v) as Sym;
                p /= v;
            }
            let mut pat: Vec<usize> = (0..ns).map(|i| sets.pattern(i, &row, v)).collect();
            let mut gain: usize = (0..ns).filter(|&i| unc[(i * sets.vp + pat[i]) * v + s]).count();
            loop {
                let mut improved = false;
                let mut order: Vec<usize> = (0..k).collect();
                for i in (1..k).rev() {
                    order.swap(i, rng.below(i + 1));
                }
                for c in order {
                    let cur = row[c] as usize;
                    let score = |u: usize| -> usize {
                        sets.by_col[c]
                            .iter()
                            .filter(|&&(i, w)| {
                                let q = (pat[i as usize] as isize + (u as isize - cur as isize) * w as isize) as usize;
                                unc[(i as usize * sets.vp + q) * v + s]
                            })
                            .count()
                    };
                    let base = score(cur);
                    let (mut bu, mut bs) = (cur, base);
                    for u in 0..v {
                        if u != cur {
                            let sc = score(u);
                            if sc > bs {
                                (bu, bs) = (u, sc);
                            }
                        }
                    }
                    if bu != cur {
                        for &(i, w) in &sets.by_col[c] {
                            pat[i as usize] = (pat[i as usize] as isize + (bu as isize - cur as isize) * w as isize) as usize;
                        }
                        row[c] = bu as Sym;
                        gain = gain + bs - base;
                        improved = true;
                    }
                }
                if !improved {
                    break;
                }
            }
            if gain > best_gain {
                best_gain = gain;
                best_row = row.into_iter().chain([s as Sym]).collect();
            }
        }
        let s = best_row[k] as usize;
        for i in 0..ns {
            let j = (i * sets.vp + sets.pattern(i, &best_row, v)) * v + s;
            if unc[j] {
                unc[j] = false;
                left -= 1;
            }
        }
        out.push(best_row);
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let list: Vec<String> = std::fs::read_to_string(&a[1]).unwrap().lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let outdir = a[2].clone();
    let steps: u64 = a[3].parse().unwrap();
    let moves: u64 = a[4].parse().unwrap();
    let threads: usize = a[5].parse().unwrap();
    let seed: u64 = a.get(6).map_or(0, |x| x.parse().unwrap());
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let li = next.fetch_add(1, Ordering::Relaxed);
                    if li >= list.len() {
                        break;
                    }
                    let f: Vec<&str> = list[li].split_whitespace().collect();
                    let (path, t, v) = (f[0], f[1].parse::<usize>().unwrap(), f[2].parse::<u16>().unwrap());
                    let targets: Vec<usize> = f[3..].iter().map(|x| x.parse().unwrap()).collect();
                    let vu = v as usize;
                    let mut rng = Rng::new(0xE47E_2D00 + li as u64 + (seed << 32));
                    let mut rows = read_array(path, v, &mut rng);
                    let k0 = rows[0].len();
                    assert!(verify_uniform(&Array::from_rows(vec![v; k0], &rows), t).ok(), "{path} is not a CA of strength {t}");
                    for (j, &target) in targets.iter().enumerate() {
                        let t0 = Instant::now();
                        let k = rows[0].len();
                        let sets = Sets::new(k, t - 1, vu);
                        let (col, unc) = column_tabu(&rows, &sets, vu, steps, &mut rng);
                        let extra = extra_rows(&rows, &col, &sets, vu, &mut rng);
                        let n0 = rows.len();
                        let mut ext: Vec<Vec<Sym>> = rows.iter().zip(&col).map(|(r, &x)| r.iter().copied().chain([x]).collect()).collect();
                        ext.extend(extra.iter().cloned());
                        let start = Array::from_rows(vec![v; k + 1], &ext);
                        assert!(verify_uniform(&start, t).ok(), "extension of {path} incomplete");
                        let p = Problem::uniform(t, k + 1, v);
                        let prep = p.prepare().unwrap();
                        let o = Options { seed: 1, max_moves: moves, patience: moves / 4, ..Default::default() };
                        let (res, _) = reduce(&prep, &p, start, &o, &mut rng, &mut NoStop);
                        let ok = verify_uniform(&res, t).ok();
                        assert!(ok);
                        let tag = if res.rows() < target { "RECORD" } else { "-" };
                        let _ = std::fs::write(
                            format!("{outdir}/ext_{}_{t}_{}_{v}_{}_s{seed}.ca", res.rows(), k + 1, li + 1),
                            res.to_certificate(t, &[format!("extend2 from {path}, seed {seed}")]),
                        );
                        if tag == "RECORD" {
                            std::fs::write(
                                format!("{outdir}/CA_{}_{t}_{}_{v}_{}.ca", res.rows(), k + 1, li + 1),
                                res.to_certificate(t, &[format!("extend2 from {path} ({} column(s) added; best known for k={}: {target})", j + 1, k + 1)]),
                            )
                            .unwrap();
                        }
                        println!(
                            "{path}\t{t}\t{v}\t{}\t{n0}\t{unc}\t{}\t{}\t{}\t{target}\t{tag}\t{:.1}",
                            k + 1,
                            extra.len(),
                            ext.len(),
                            res.rows(),
                            t0.elapsed().as_secs_f64()
                        );
                        // Chain only while the result stays near the best known size.
                        if res.rows() > target + (target / 50).max(2) {
                            break;
                        }
                        rows = (0..res.rows()).map(|r| res.row(r).to_vec()).collect();
                    }
                }
            });
        }
    });
}
