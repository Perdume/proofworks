//! Column extension: add a column to a covering array of strength t.
//!
//! The new column must show every one of its symbols in every *group*: the
//! rows that share a pattern on some t - 1 old columns. [`add_column`]
//! chooses the column by tabu search over its cells (incremental deltas, so
//! a move costs the groups of one row), then covers the (group, symbol)
//! pairs that are left with extra rows, each built by coordinate ascent to
//! cover as many pairs as it can. With a row-deleting reducer afterwards
//! ([`crate::engine::reduce`]) this is how the strength-2 entries of
//! `records.toml` were found: a published array often takes further columns
//! at the same size.

use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::Stop;
use crate::array::{Array, Sym};
use crate::rng::Rng;
use crate::space::for_each_combination;

/// The (t-1)-subsets of the old columns with their mixed-radix place
/// values, and for every column the subsets that hold it.
struct Sets {
    cols: Vec<Vec<usize>>,
    place: Vec<Vec<usize>>,
    base: Vec<usize>,
    groups: usize,
    by_col: Vec<Vec<(u32, u32)>>,
}

impl Sets {
    fn new(levels: &[u16], s: usize) -> Self {
        let k = levels.len();
        let (mut cols, mut place, mut base) = (Vec::new(), Vec::new(), Vec::new());
        let mut groups = 0;
        for_each_combination(k, s, |c| {
            let mut pv = vec![0usize; c.len()];
            let mut m = 1;
            for j in (0..c.len()).rev() {
                pv[j] = m;
                m *= levels[c[j]] as usize;
            }
            cols.push(c.to_vec());
            place.push(pv);
            base.push(groups);
            groups += m;
        });
        let mut by_col = vec![Vec::new(); k];
        for (i, c) in cols.iter().enumerate() {
            for (j, &col) in c.iter().enumerate() {
                by_col[col].push((i as u32, place[i][j] as u32));
            }
        }
        Sets { cols, place, base, groups, by_col }
    }
    fn group(&self, i: usize, row: &[Sym]) -> usize {
        self.base[i] + self.cols[i].iter().zip(&self.place[i]).map(|(&c, &p)| row[c] as usize * p).sum::<usize>()
    }
}

/// What one extension step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// (group, symbol) pairs the chosen column leaves uncovered.
    pub uncovered: usize,
    /// Rows added to cover them.
    pub extra_rows: usize,
}

/// Adds a column with `w` symbols to the covering array `a` of strength `t`
/// (t >= 2): tabu search over the new column for at most `steps` moves,
/// then extra rows for what is left. The result is a covering array of
/// strength t with one more column. Deterministic for a fixed `rng`.
pub fn add_column(a: &Array, t: usize, w: u16, steps: u64, rng: &mut Rng, stop: &mut dyn Stop) -> (Array, Step) {
    assert!(t >= 2 && a.cols() >= t - 1 && w >= 1);
    let n = a.rows();
    let wu = w as usize;
    let sets = Sets::new(a.levels(), t - 1);
    let ns = sets.cols.len();
    let rows: Vec<&[Sym]> = (0..n).map(|r| a.row(r)).collect();
    let of_row: Vec<Vec<u32>> = rows.iter().map(|r| (0..ns).map(|i| sets.group(i, r) as u32).collect()).collect();
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); sets.groups];
    for (i, gs) in of_row.iter().enumerate() {
        for &g in gs {
            members[g as usize].push(i as u32);
        }
    }
    let mut x: Vec<Sym> = (0..n).map(|_| rng.below(wu) as Sym).collect();
    let mut cnt = vec![0u32; sets.groups * wu];
    for (i, gs) in of_row.iter().enumerate() {
        for &g in gs {
            cnt[g as usize * wu + x[i] as usize] += 1;
        }
    }
    let mut cost = cnt.iter().filter(|&&c| c == 0).count();
    let contrib = |cnt: &[u32], g: usize, xi: usize, s: usize| -> i64 { (cnt[g * wu + xi] == 1) as i64 - (cnt[g * wu + s] == 0) as i64 };
    let mut delta = vec![0i64; n * wu];
    for i in 0..n {
        for s in 0..wu {
            if s != x[i] as usize {
                delta[i * wu + s] = of_row[i].iter().map(|&g| contrib(&cnt, g as usize, x[i] as usize, s)).sum();
            }
        }
    }
    let (mut best_x, mut best) = (x.clone(), cost);
    let mut tabu = vec![0u64; n * wu];
    let tenure = 2 + n / 50;
    let mut step = 0u64;
    while cost > 0 && step < steps {
        step += 1;
        if step % 256 == 0 && stop.expired() {
            break;
        }
        let (mut bd, mut ch, mut ties) = (i64::MAX, (0usize, 0usize), 0usize);
        for i in 0..n {
            for s in 0..wu {
                if s == x[i] as usize {
                    continue;
                }
                let d = delta[i * wu + s];
                if tabu[i * wu + s] > step && cost as i64 + d >= best as i64 {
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
        let old = x[i] as usize;
        for &g in &of_row[i] {
            let g = g as usize;
            for &j in &members[g] {
                let j = j as usize;
                let xj = x[j] as usize;
                for u in 0..wu {
                    if u != xj {
                        delta[j * wu + u] -= contrib(&cnt, g, xj, u);
                    }
                }
            }
            if cnt[g * wu + old] == 1 {
                cost += 1;
            }
            cnt[g * wu + old] -= 1;
            if cnt[g * wu + s] == 0 {
                cost -= 1;
            }
            cnt[g * wu + s] += 1;
            x[i] = s as Sym;
            for &j in &members[g] {
                let j = j as usize;
                let xj = x[j] as usize;
                for u in 0..wu {
                    if u != xj {
                        delta[j * wu + u] += contrib(&cnt, g, xj, u);
                    }
                }
            }
            x[i] = old as Sym;
        }
        x[i] = s as Sym;
        for u in 0..wu {
            delta[i * wu + u] = if u == s { 0 } else { of_row[i].iter().map(|&g| contrib(&cnt, g as usize, s, u)).sum() };
        }
        tabu[i * wu + old] = step + tenure as u64 + rng.below(tenure + 1) as u64;
        if cost < best {
            best = cost;
            best_x.clone_from(&x);
        }
    }
    // The array with the new column, then extra rows for what is left.
    let mut levels = a.levels().to_vec();
    levels.push(w);
    let mut out = Array::new(levels.clone());
    let mut row = Vec::with_capacity(levels.len());
    for (r, &xv) in rows.iter().zip(&best_x) {
        row.clear();
        row.extend_from_slice(r);
        row.push(xv);
        out.push_row(&row);
    }
    let mut unc = vec![true; sets.groups * wu];
    for (gs, &xv) in of_row.iter().zip(&best_x) {
        for &g in gs {
            unc[g as usize * wu + xv as usize] = false;
        }
    }
    let mut left = unc.iter().filter(|&&u| u).count();
    let uncovered = left;
    let k = a.cols();
    let mut extra = 0;
    while left > 0 {
        let mut best_row: Vec<Sym> = Vec::new();
        let mut best_gain = 0usize;
        for _ in 0..6 {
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
            let s = seed % wu;
            let g = seed / wu;
            let si = sets.base.partition_point(|&b| b <= g) - 1;
            let mut cand: Vec<Sym> = rows[rng.below(n)].to_vec();
            let mut off = g - sets.base[si];
            for (j, &c) in sets.cols[si].iter().enumerate() {
                let p = sets.place[si][j];
                cand[c] = (off / p) as Sym;
                off %= p;
            }
            let mut pat: Vec<usize> = (0..ns).map(|i| sets.group(i, &cand)).collect();
            let mut gain = (0..ns).filter(|&i| unc[pat[i] * wu + s]).count();
            loop {
                let mut improved = false;
                let mut order: Vec<usize> = (0..k).collect();
                rng.shuffle(&mut order);
                for c in order {
                    let cur = cand[c] as usize;
                    let score = |u: usize| -> usize {
                        sets.by_col[c]
                            .iter()
                            .filter(|&&(i, p)| {
                                let q = (pat[i as usize] as isize + (u as isize - cur as isize) * p as isize) as usize;
                                unc[q * wu + s]
                            })
                            .count()
                    };
                    let here = score(cur);
                    let (mut bu, mut bs) = (cur, here);
                    for u in 0..a.levels()[c] as usize {
                        if u != cur {
                            let sc = score(u);
                            if sc > bs {
                                (bu, bs) = (u, sc);
                            }
                        }
                    }
                    if bu != cur {
                        for &(i, p) in &sets.by_col[c] {
                            pat[i as usize] = (pat[i as usize] as isize + (bu as isize - cur as isize) * p as isize) as usize;
                        }
                        cand[c] = bu as Sym;
                        gain = gain + bs - here;
                        improved = true;
                    }
                }
                if !improved {
                    break;
                }
            }
            if gain > best_gain {
                best_gain = gain;
                cand.push(s as Sym);
                best_row = cand;
            }
        }
        let s = best_row[k] as usize;
        for i in 0..ns {
            let j = sets.group(i, &best_row) * wu + s;
            if unc[j] {
                unc[j] = false;
                left -= 1;
            }
        }
        out.push_row(&best_row);
        extra += 1;
    }
    (out, Step { uncovered, extra_rows: extra })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::seeds::Constructor;
    use crate::verify::verify_uniform;

    #[test]
    fn extension_stays_a_covering_array() {
        let mut rng = Rng::new(3);
        for &(t, k, v) in &[(2, 6, 3), (3, 8, 2), (3, 6, 3), (2, 10, 4)] {
            let a = Constructor::new().best(t, k, v).unwrap().array;
            let (b, st) = add_column(&a, t, v, 2_000, &mut rng, &mut NoStop);
            assert_eq!(b.cols(), k + 1);
            assert_eq!(b.rows(), a.rows() + st.extra_rows);
            assert!(verify_uniform(&b, t).ok(), "CA({};{t},{},{v})", b.rows(), k + 1);
            for r in 0..a.rows() {
                assert_eq!(&b.row(r)[..k], a.row(r));
            }
        }
    }

    #[test]
    fn mixed_levels_and_a_wider_new_column() {
        let a = Constructor::new().best(2, 5, 3).unwrap().array.fuse(&[3, 3, 2, 2, 3]);
        let mut rng = Rng::new(1);
        let (b, _) = add_column(&a, 2, 4, 2_000, &mut rng, &mut NoStop);
        assert_eq!(b.levels(), &[3, 3, 2, 2, 3, 4]);
        assert!(verify_uniform(&b, 2).ok());
    }

    #[test]
    fn slack_is_used_at_the_same_size() {
        // The 8 rows of 2^3 cover every pair many times over: a fourth (and
        // fifth) column fits without any new row.
        let rows: Vec<Vec<Sym>> = (0..8 as Sym).map(|x| vec![x >> 2 & 1, x >> 1 & 1, x & 1]).collect();
        let a = Array::from_rows(vec![2; 3], &rows);
        let mut rng = Rng::new(5);
        let (b, st) = add_column(&a, 2, 2, 1_000, &mut rng, &mut NoStop);
        let (c, st2) = add_column(&b, 2, 2, 1_000, &mut rng, &mut NoStop);
        assert!(verify_uniform(&c, 2).ok());
        assert_eq!((st.extra_rows, st2.extra_rows, c.rows()), (0, 0, 8));
    }
}
