//! Simulated annealing for `(1̄, t)`- and `(1, t)`-locating arrays.
//!
//! The cost of an array is `w * (#uncovered interactions) + sum over row sets
//! of (number of interactions with that row set - 1)`, so it is zero exactly
//! when the array is locating. Row sets are `W`-word bitsets kept in a hash
//! multiset; changing one cell moves one row between two interactions of each
//! column tuple through that cell, so a move costs `4 * C(k-1, t-1)` table
//! operations and its cost change is exact.
//!
//! Moves: a random cell gets a random other symbol, or (with probability
//! `focus`%) a violated interaction is repaired: an uncovered one is written
//! into a random row; one that shares its rows with another either gains a row
//! or loses one. Acceptance is Metropolis with a geometric temperature schedule
//! that restarts every `sweep` moves.
//!
//! [`generate`] finds some array, then deletes the row whose loss costs least and
//! anneals again, until a size fails.

use alloc::vec::Vec;

use crate::array::{Array, Spec};
use crate::bound;
use crate::interact::Tuples;
use crate::rng::{Rng, exp_neg};

/// Annealing parameters.
#[derive(Clone, Debug)]
pub struct Params {
    /// Random seed.
    pub seed: u64,
    /// Move budget for one size.
    pub moves: u64,
    /// Starting temperature of each sweep.
    pub t_start: f64,
    /// Final temperature of each sweep.
    pub t_end: f64,
    /// Moves per sweep (the temperature restarts after each).
    pub sweep: u64,
    /// Cost of one uncovered interaction (`d̄` only).
    pub uncovered_weight: i64,
    /// Percent of moves that repair a violated interaction.
    pub focus: u32,
}

impl Default for Params {
    fn default() -> Self {
        Params { seed: 1, moves: 4_000_000, t_start: 1.0, t_end: 0.05, sweep: 1_000_000, uncovered_weight: 2, focus: 30 }
    }
}

/// Result of one annealing run at a fixed size.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// Lowest-cost array seen.
    pub array: Array,
    /// Its cost (0 = locating).
    pub cost: i64,
    /// Moves spent.
    pub moves: u64,
}

/// `ln x` for `x > 0` without `std`.
fn ln(x: f64) -> f64 {
    // x = m * 2^e with m in [1, 2); ln m by atanh series
    let mut e = 0i32;
    let mut m = x;
    while m >= 2.0 {
        m *= 0.5;
        e += 1;
    }
    while m < 1.0 {
        m *= 2.0;
        e -= 1;
    }
    let z = (m - 1.0) / (m + 1.0);
    let z2 = z * z;
    let mut term = z;
    let mut sum = 0.0;
    let mut n = 1.0;
    for _ in 0..40 {
        sum += term / n;
        term *= z2;
        n += 2.0;
    }
    2.0 * sum + e as f64 * core::f64::consts::LN_2
}

/// Multiset of row sets: how many interactions have each row set.
trait Counter<const W: usize> {
    fn get(&self, k: &[u64; W]) -> u32;
    fn inc(&mut self, k: &[u64; W]) -> u32;
    fn dec(&mut self, k: &[u64; W]) -> u32;
}

/// Direct-address counts for at most [`DIRECT_ROWS`] rows.
struct Direct {
    cnt: Vec<u32>,
}

/// Largest row count that uses a direct-address table (`4 * 2^rows` bytes).
const DIRECT_ROWS: usize = 20;

impl Counter<1> for Direct {
    #[inline]
    fn get(&self, k: &[u64; 1]) -> u32 {
        self.cnt[k[0] as usize]
    }
    #[inline]
    fn inc(&mut self, k: &[u64; 1]) -> u32 {
        let c = &mut self.cnt[k[0] as usize];
        *c += 1;
        *c
    }
    #[inline]
    fn dec(&mut self, k: &[u64; 1]) -> u32 {
        let c = &mut self.cnt[k[0] as usize];
        *c -= 1;
        *c
    }
}

struct Table<const W: usize> {
    keys: Vec<[u64; W]>,
    cnt: Vec<u32>,
    mask: usize,
}

impl<const W: usize> Table<W> {
    fn new(m: usize) -> Self {
        let cap = (4 * m).next_power_of_two().max(16);
        Table { keys: alloc::vec![[0; W]; cap], cnt: alloc::vec![0; cap], mask: cap - 1 }
    }
}

impl<const W: usize> Counter<W> for Table<W> {

    #[inline]
    fn get(&self, k: &[u64; W]) -> u32 {
        Table::get(self, k)
    }
    #[inline]
    fn inc(&mut self, k: &[u64; W]) -> u32 {
        Table::inc(self, k)
    }
    #[inline]
    fn dec(&mut self, k: &[u64; W]) -> u32 {
        Table::dec(self, k)
    }
}

impl<const W: usize> Table<W> {
    #[inline]
    fn home(&self, k: &[u64; W]) -> usize {
        let mut h = 0x243F_6A88_85A3_08D3u64;
        for &x in k {
            h = (h ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            h ^= h >> 29;
        }
        (h.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> 20) as usize & self.mask
    }

    #[inline]
    fn get(&self, k: &[u64; W]) -> u32 {
        let mut i = self.home(k);
        loop {
            let c = self.cnt[i];
            if c == 0 {
                return 0;
            }
            if self.keys[i] == *k {
                return c;
            }
            i = (i + 1) & self.mask;
        }
    }

    #[inline]
    fn inc(&mut self, k: &[u64; W]) -> u32 {
        let mut i = self.home(k);
        loop {
            let c = self.cnt[i];
            if c == 0 {
                self.keys[i] = *k;
                self.cnt[i] = 1;
                return 1;
            }
            if self.keys[i] == *k {
                self.cnt[i] = c + 1;
                return c + 1;
            }
            i = (i + 1) & self.mask;
        }
    }

    #[inline]
    fn dec(&mut self, k: &[u64; W]) -> u32 {
        let mut i = self.home(k);
        loop {
            debug_assert!(self.cnt[i] != 0, "decrement of a missing key");
            if self.keys[i] == *k {
                break;
            }
            i = (i + 1) & self.mask;
        }
        let c = self.cnt[i] - 1;
        self.cnt[i] = c;
        if c == 0 {
            // backward-shift deletion keeps probe chains intact
            let mut hole = i;
            let mut j = (i + 1) & self.mask;
            while self.cnt[j] != 0 {
                let h = self.home(&self.keys[j]);
                if (j.wrapping_sub(h) & self.mask) >= (j.wrapping_sub(hole) & self.mask) {
                    self.keys[hole] = self.keys[j];
                    self.cnt[hole] = self.cnt[j];
                    self.cnt[j] = 0;
                    hole = j;
                }
                j = (j + 1) & self.mask;
            }
        }
        c
    }
}

#[inline]
fn is_zero<const W: usize>(k: &[u64; W]) -> bool {
    k.iter().all(|&x| x == 0)
}

struct Search<const W: usize, C: Counter<W>> {
    k: usize,
    levels: Vec<u8>,
    data: Vec<u8>,
    tu: Tuples,
    byc: Vec<Vec<(u32, u32)>>,
    masks: Vec<[u64; W]>,
    tab: C,
    cost: i64,
    bar: bool,
    wu: i64,
}

impl<const W: usize, C: Counter<W>> Search<W, C> {
    fn new(levels: &[u8], t: usize, bar: bool, n: usize, data: Vec<u8>, wu: i64, tab: C) -> Self {
        let tu = Tuples::new(levels, t);
        let byc = tu.by_column();
        let m = tu.interactions();
        let mut s = Search {
            k: levels.len(),
            levels: levels.to_vec(),
            data,
            byc,
            masks: alloc::vec![[0; W]; m],
            tab,
            cost: 0,
            bar,
            wu,
            tu,
        };
        for r in 0..n {
            for j in 0..s.tu.count() {
                let id = s.tu.id(j, &s.data[r * s.k..(r + 1) * s.k]);
                s.masks[id][r / 64] |= 1 << (r % 64);
            }
        }
        let mut cost = 0;
        for id in 0..m {
            let key = s.masks[id];
            cost += s.add_key(&key);
        }
        s.cost = cost;
        s
    }

    #[inline]
    fn add_key(&mut self, key: &[u64; W]) -> i64 {
        let c = self.tab.inc(key);
        if self.bar && is_zero(key) {
            self.wu
        } else {
            (c >= 2) as i64
        }
    }

    #[inline]
    fn del_key(&mut self, key: &[u64; W]) -> i64 {
        let c = self.tab.dec(key);
        if self.bar && is_zero(key) {
            -self.wu
        } else {
            -((c >= 1) as i64)
        }
    }

    /// Sets cell `(r, c)` to `v`, returning the cost change.
    fn set(&mut self, r: usize, c: usize, v: u8) -> i64 {
        let k = self.k;
        let old = self.data[r * k + c];
        if old == v {
            return 0;
        }
        let (rw, bit) = (r / 64, 1u64 << (r % 64));
        let mut d = 0;
        for idx in 0..self.byc[c].len() {
            let (j, s) = self.byc[c][idx];
            let id_old = self.tu.id(j as usize, &self.data[r * k..(r + 1) * k]);
            let id_new = (id_old as isize + (v as isize - old as isize) * s as isize) as usize;
            let mut key = self.masks[id_old];
            d += self.del_key(&key);
            key[rw] &= !bit;
            d += self.add_key(&key);
            self.masks[id_old] = key;
            let mut key = self.masks[id_new];
            d += self.del_key(&key);
            key[rw] |= bit;
            d += self.add_key(&key);
            self.masks[id_new] = key;
        }
        self.data[r * k + c] = v;
        self.cost += d;
        d
    }

    fn is_bad(&self, id: usize) -> bool {
        let key = &self.masks[id];
        if self.bar && is_zero(key) { true } else { self.tab.get(key) >= 2 }
    }

    fn bad_list(&self, out: &mut Vec<u32>) {
        out.clear();
        for id in 0..self.masks.len() {
            if self.is_bad(id) {
                out.push(id as u32);
            }
        }
    }
}

fn run<const W: usize, C: Counter<W>>(levels: &[u8], spec: &Spec, n: usize, start: Option<&[u8]>, p: &Params, stop: &mut dyn FnMut() -> bool, tab: C) -> Outcome {
    let k = levels.len();
    let mut rng = Rng::new(p.seed ^ (n as u64).wrapping_mul(0xA24B_AED4_963E_E407));
    let data = match start {
        Some(d) => d.to_vec(),
        None => (0..n * k).map(|i| rng.below(levels[i % k] as usize) as u8).collect(),
    };
    let mut s: Search<W, C> = Search::new(levels, spec.t, spec.bar, n, data, p.uncovered_weight, tab);
    let mut best = s.data.clone();
    let mut best_cost = s.cost;
    let mut moves = 0u64;
    let sweep = p.sweep.max(1024);
    let ratio = ln(p.t_start / p.t_end.max(1e-9)).max(0.0);
    let mut accept = [0f64; 64];
    let temp_for = |i: u64, accept: &mut [f64; 64]| {
        let f = (i % sweep) as f64 / sweep as f64;
        let t = p.t_start * exp_neg(f * ratio);
        for (d, a) in accept.iter_mut().enumerate() {
            *a = exp_neg(d as f64 / t);
        }
    };
    temp_for(0, &mut accept);
    let mut bad: Vec<u32> = Vec::new();
    let mut bad_age = u64::MAX;
    let mut undo: Vec<(usize, usize, u8)> = Vec::new();
    let t = spec.t;
    while s.cost > 0 && moves < p.moves {
        if moves & 255 == 0 {
            temp_for(moves, &mut accept);
            if moves & 4095 == 0 && stop() {
                break;
            }
        }
        moves += 1;
        undo.clear();
        let mut delta = 0i64;
        let mut focused = false;
        if p.focus > 0 && (rng.below(100) as u32) < p.focus {
            if bad_age > 2048 || bad.is_empty() {
                s.bad_list(&mut bad);
                bad_age = 0;
            }
            bad_age += 1;
            while let Some(pos) = (!bad.is_empty()).then(|| rng.below(bad.len())) {
                let id = bad[pos] as usize;
                if !s.is_bad(id) {
                    bad.swap_remove(pos);
                    continue;
                }
                let mut inter = [(0usize, 0u8); 8];
                s.tu.decode_into(id, &mut inter);
                let inter = &inter[..t];
                let key = s.masks[id];
                let r = rng.below(n);
                let inside = key[r / 64] >> (r % 64) & 1 == 1;
                if inside {
                    // drop this row from the interaction
                    let (c, v) = inter[rng.below(t)];
                    let nv = ((v as usize + 1 + rng.below(levels[c] as usize - 1)) % levels[c] as usize) as u8;
                    undo.push((r, c, s.data[r * k + c]));
                    delta += s.set(r, c, nv);
                } else {
                    for &(c, v) in inter {
                        undo.push((r, c, s.data[r * k + c]));
                        delta += s.set(r, c, v);
                    }
                }
                focused = true;
                break;
            }
        }
        if !focused {
            let r = rng.below(n);
            let c = rng.below(k);
            let old = s.data[r * k + c];
            let nv = ((old as usize + 1 + rng.below(levels[c] as usize - 1)) % levels[c] as usize) as u8;
            undo.push((r, c, old));
            delta += s.set(r, c, nv);
        }
        let ok = delta <= 0 || {
            let d = delta as usize;
            let a = if d < 64 { accept[d] } else { 0.0 };
            rng.unit() < a
        };
        if !ok {
            for &(r, c, v) in undo.iter().rev() {
                s.set(r, c, v);
            }
        } else if s.cost < best_cost {
            best_cost = s.cost;
            best.copy_from_slice(&s.data);
        }
    }
    let _ = &s.levels;
    Outcome { array: Array { rows: n, levels: levels.to_vec(), data: best }, cost: best_cost, moves }
}

/// Anneals an `n`-row array for a `d = 1` spec (from `start` if given, else random).
pub fn anneal(levels: &[u8], spec: &Spec, n: usize, start: Option<&[u8]>, p: &Params, stop: &mut dyn FnMut() -> bool) -> Outcome {
    assert_eq!(spec.d, 1, "the annealer handles d = 1");
    assert!(n >= 1 && n <= 512, "1..=512 rows");
    assert!(spec.t >= 1 && spec.t <= 8 && spec.t <= levels.len(), "strength 1..=8, at most the number of columns");
    let m = Tuples::new(levels, spec.t).interactions();
    if n <= DIRECT_ROWS {
        return run::<1, Direct>(levels, spec, n, start, p, stop, Direct { cnt: alloc::vec![0; 1 << n] });
    }
    match n.div_ceil(64) {
        1 => run::<1, Table<1>>(levels, spec, n, start, p, stop, Table::new(m)),
        2 => run::<2, Table<2>>(levels, spec, n, start, p, stop, Table::new(m)),
        3 | 4 => run::<4, Table<4>>(levels, spec, n, start, p, stop, Table::new(m)),
        _ => run::<8, Table<8>>(levels, spec, n, start, p, stop, Table::new(m)),
    }
}

/// Cost (see the module docs) of an array, from scratch.
pub fn cost(a: &Array, spec: &Spec, uncovered_weight: i64) -> i64 {
    let tu = Tuples::new(&a.levels, spec.t);
    let (w, masks) = crate::verify::row_masks(a, &tu);
    let m = tu.interactions();
    let mut idx: Vec<u32> = (0..m as u32).collect();
    let mask = |i: u32| &masks[i as usize * w..(i as usize + 1) * w];
    idx.sort_unstable_by(|&x, &y| mask(x).cmp(mask(y)));
    let mut c = 0;
    for (i, &id) in idx.iter().enumerate() {
        let z = mask(id).iter().all(|&x| x == 0);
        if spec.bar && z {
            c += uncovered_weight;
        } else if i > 0 && mask(idx[i - 1]) == mask(id) {
            c += 1;
        }
    }
    c
}

/// The array without row `r`.
pub fn delete_row(a: &Array, r: usize) -> Array {
    let k = a.k();
    let mut data = Vec::with_capacity((a.rows - 1) * k);
    for x in 0..a.rows {
        if x != r {
            data.extend_from_slice(a.row(x));
        }
    }
    Array { rows: a.rows - 1, levels: a.levels.clone(), data }
}

/// Options of [`generate`].
#[derive(Clone, Debug)]
pub struct GenOptions {
    /// Annealing parameters (`moves` is the budget of each size attempt).
    pub params: Params,
    /// Stop as soon as an array with at most this many rows is found.
    pub target_rows: Option<usize>,
    /// First size to try (default: a quarter above the lower bound).
    pub start_rows: Option<usize>,
    /// Attempts (different seeds) per size before giving up.
    pub tries: u32,
}

impl Default for GenOptions {
    fn default() -> Self {
        GenOptions { params: Params::default(), target_rows: None, start_rows: None, tries: 2 }
    }
}

/// Result of [`generate`].
#[derive(Clone, Debug)]
pub struct Generated {
    /// Smallest locating array found.
    pub array: Array,
    /// Counting/tuple lower bound for the problem.
    pub lower_bound: usize,
    /// Every size tried: rows, success, moves.
    pub log: Vec<(usize, bool, u64)>,
}

/// Finds a small `(1̄, t)` / `(1, t)` locating array: anneal at a size that works,
/// then remove rows one at a time. `None` if no size up to 4096 rows succeeded.
pub fn generate(levels: &[u8], spec: &Spec, opt: &GenOptions, stop: &mut dyn FnMut() -> bool) -> Option<Generated> {
    assert_eq!(spec.d, 1, "the generator handles d = 1");
    let lb = bound::lower_bound(levels, spec.t, spec.bar);
    let mut log = Vec::new();
    let mut n = opt.start_rows.unwrap_or(lb + lb / 4 + 1).max(lb).min(512);
    let attempt = |n: usize, start: Option<&[u8]>, i: u32, log: &mut Vec<(usize, bool, u64)>, stop: &mut dyn FnMut() -> bool| {
        let mut p = opt.params.clone();
        p.seed = p.seed.wrapping_mul(0x9E37_79B9).wrapping_add(i as u64 * 7919 + n as u64);
        let o = anneal(levels, spec, n, start, &p, stop);
        log.push((n, o.cost == 0, o.moves));
        o
    };
    // phase 1: some locating array
    let cur: Option<Array>;
    'outer: loop {
        for i in 0..opt.tries.max(1) {
            let o = attempt(n, None, i, &mut log, stop);
            if o.cost == 0 {
                cur = Some(o.array);
                break 'outer;
            }
            if stop() {
                return None;
            }
        }
        if n >= 512 {
            return None;
        }
        n = (n + (n / 8).max(1)).min(512);
    }
    let mut cur = cur.unwrap();
    // phase 2: delete rows
    while cur.rows > lb && opt.target_rows.is_none_or(|t| cur.rows > t) && !stop() {
        let mut best_r = 0;
        let mut best_c = i64::MAX;
        for r in 0..cur.rows {
            let c = cost(&delete_row(&cur, r), spec, opt.params.uncovered_weight);
            if c < best_c {
                best_c = c;
                best_r = r;
            }
        }
        let start = delete_row(&cur, best_r);
        let mut done = false;
        for i in 0..opt.tries.max(1) {
            let o = attempt(start.rows, Some(&start.data), i, &mut log, stop);
            if o.cost == 0 {
                cur = o.array;
                done = true;
                break;
            }
            if stop() {
                break;
            }
        }
        if !done {
            break;
        }
    }
    Some(Generated { array: cur, lower_bound: lb, log })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ln_matches() {
        for x in [0.01, 0.5, 1.0, 1.5, 2.0, 7.3, 1e6] {
            let want = (x as f64).ln();
            assert!((ln(x) - want).abs() < 1e-12, "{x}");
        }
    }

    #[test]
    fn incremental_cost_matches_recount() {
        let levels = [2u8, 3, 2, 2, 4];
        for bar in [true, false] {
            let spec = Spec { d: 1, t: 2, bar };
            let mut rng = Rng::new(9);
            let n = 70; // two words
            let data: Vec<u8> = (0..n * 5).map(|i| rng.below(levels[i % 5] as usize) as u8).collect();
            let mut s: Search<2, Table<2>> = Search::new(&levels, 2, bar, n, data, 3, Table::new(Tuples::new(&levels, 2).interactions()));
            for _ in 0..3000 {
                let r = rng.below(n);
                let c = rng.below(5);
                let v = rng.below(levels[c] as usize) as u8;
                s.set(r, c, v);
                let a = Array { rows: n, levels: levels.to_vec(), data: s.data.clone() };
                assert_eq!(s.cost, cost(&a, &spec, 3));
            }
        }
    }

    #[test]
    fn finds_small_binary_las() {
        // minimum sizes of (1bar,2)-LAs with v = 2 (Konishi et al. 2019): k=5 -> 8, k=8 -> 11
        for (k, n) in [(5usize, 8usize), (8, 11)] {
            let lv = alloc::vec![2u8; k];
            let mut found = false;
            for seed in 1..6 {
                let p = Params { seed, moves: 3_000_000, ..Params::default() };
                let o = anneal(&lv, &Spec::PAIRWISE, n, None, &p, &mut || false);
                if o.cost == 0 {
                    assert!(crate::verify::check(&o.array, &Spec::PAIRWISE).is_ok());
                    found = true;
                    break;
                }
            }
            assert!(found, "k={k} n={n}");
        }
    }
}
