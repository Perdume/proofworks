//! Fold-over hunt for CA(2M; t, k, 2): find M base rows (k-bit masks) such that
//! for every t-set of columns every complementary pattern pair appears; the
//! base rows and their complements then form the covering array. Moves flip
//! one bit of a base row (including the first column of a set, which the
//! generic difference search never changes); constant temperature.
//! `fold_hunt t k m temp seconds seed` (prints the array when found).
#![allow(clippy::needless_range_loop)]
use covarr::rng::Rng;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (t, k, m): (usize, usize, usize) = (a[1].parse().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap());
    let temp: f64 = a[4].parse().unwrap();
    let secs: f64 = a[5].parse().unwrap();
    let mut rng = Rng::new(a[6].parse().unwrap());
    let mut sets: Vec<Vec<usize>> = Vec::new();
    covarr::space::for_each_combination(k, t, |c| sets.push(c.iter().map(|&x| x as usize).collect()));
    let nc = 1usize << (t - 1);
    let mut by_col: Vec<Vec<usize>> = vec![Vec::new(); k];
    for (s, c) in sets.iter().enumerate() {
        for &x in c {
            by_col[x].push(s);
        }
    }
    let class = |row: u32, c: &[usize]| -> usize {
        let b0 = row >> c[0] & 1;
        let mut x = 0usize;
        for j in 1..c.len() {
            x = x << 1 | ((row >> c[j] & 1) ^ b0) as usize;
        }
        x
    };
    let mut rows: Vec<u32> = (0..m).map(|_| rng.next_u64() as u32 & ((1 << k) - 1)).collect();
    let mut cnt = vec![0u32; sets.len() * nc];
    for &r in &rows {
        for (s, c) in sets.iter().enumerate() {
            cnt[s * nc + class(r, c)] += 1;
        }
    }
    let mut unc: Vec<usize> = (0..sets.len() * nc).filter(|&g| cnt[g] == 0).collect();
    let mut best = unc.len();
    let t0 = Instant::now();
    let mut moves = 0u64;
    while !unc.is_empty() {
        moves += 1;
        if moves % 65536 == 0 {
            if t0.elapsed().as_secs_f64() > secs {
                break;
            }
            unc = (0..sets.len() * nc).filter(|&g| cnt[g] == 0).collect();
        }
        if unc.is_empty() {
            break;
        }
        let g = unc[rng.below(unc.len())];
        if cnt[g] != 0 {
            let i = unc.iter().position(|&x| x == g).unwrap();
            unc.swap_remove(i);
            continue;
        }
        let (s, want) = (g / nc, g % nc);
        let c = &sets[s];
        // candidate (row, column) flips that realise the class with one flip
        let mut cand: Vec<(usize, usize)> = Vec::new();
        for r in 0..m {
            let x = class(rows[r], c) ^ want;
            let ones = x.count_ones() as usize;
            if ones == 1 {
                let j = t - 1 - x.trailing_zeros() as usize;
                cand.push((r, c[j]));
            } else if ones == t - 1 {
                cand.push((r, c[0]));
            }
        }
        if cand.is_empty() {
            let r = rng.below(m);
            let j = rng.below(t);
            cand.push((r, c[j]));
        }
        let (r, col) = cand[rng.below(cand.len())];
        let old = rows[r];
        let new = old ^ (1 << col);
        let mut d = 0i64;
        for &s2 in &by_col[col] {
            let (o, n) = (s2 * nc + class(old, &sets[s2]), s2 * nc + class(new, &sets[s2]));
            if o != n {
                d += (cnt[o] == 1) as i64 - (cnt[n] == 0) as i64;
            }
        }
        if d <= 0 || rng.unit() < (-(d as f64) / temp).exp() {
            for &s2 in &by_col[col] {
                let (o, n) = (s2 * nc + class(old, &sets[s2]), s2 * nc + class(new, &sets[s2]));
                if o != n {
                    cnt[o] -= 1;
                    if cnt[o] == 0 {
                        unc.push(o);
                    }
                    cnt[n] += 1;
                }
            }
            rows[r] = new;
        }
        if moves % 4096 == 0 {
            let u = unc.iter().filter(|&&x| cnt[x] == 0).count();
            if u < best {
                best = u;
                eprintln!("{:.1}s moves={} uncovered={}", t0.elapsed().as_secs_f64(), moves, u);
            }
        }
    }
    let left = cnt.iter().filter(|&&x| x == 0).count();
    println!("uncovered={} best={} moves={} {:.1}s", left, best, moves, t0.elapsed().as_secs_f64());
    if left == 0 {
        println!("ca {} {} {} 2", 2 * m, t, k);
        for &r in &rows {
            let s: String = (0..k).map(|c| if r >> c & 1 == 1 { '1' } else { '0' }).collect();
            println!("{s}");
        }
        for &r in &rows {
            let s: String = (0..k).map(|c| if r >> c & 1 == 1 { '0' } else { '1' }).collect();
            println!("{s}");
        }
    }
}
