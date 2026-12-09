//! Covering arrays that are unions of cosets of a linear code.
//!
//! Rows are `V_i + c` (mod `v`, column by column) for `m` coset leaders `V_i`
//! and every codeword `c` of the code spanned by the `d` rows of a generator
//! `G` over `Z_v`, so `N = m v^d`. Equivalently, the array is invariant under
//! adding any codeword, i.e. under a group of per-column symbol shifts (for
//! `v = 2`: complementing the column sets given by the codewords). `d = 1`
//! with `G = (1, .., 1)` is the fold-over case.
//!
//! The annealer moves a coset leader cell (all `v^d` rows of that coset
//! change in that column) or a generator cell (every row whose codeword uses
//! that generator changes), aiming each move at a random uncovered tuple.
//! This structure gives CA(32; 4, 13, 2) = 8 cosets of a [13, 2] binary code
//! (CAN(4,13,2) = 32, arXiv:1711.10040), which unrestricted annealing misses.

use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::{State, Stop, libm_exp};
use crate::array::{Array, Sym};
use crate::rng::Rng;
use crate::space::Space;

struct Layout {
    v: usize,
    k: usize,
    d: usize,
    /// digits[j * d + b] = coefficient of generator b in codeword j
    digits: Vec<usize>,
}

impl Layout {
    fn cell(&self, vlead: &[Sym], gens: &[Sym], i: usize, j: usize, c: usize) -> Sym {
        let mut x = vlead[i * self.k + c] as usize;
        for b in 0..self.d {
            x += self.digits[j * self.d + b] * gens[b * self.k + c] as usize;
        }
        (x % self.v) as Sym
    }
}

/// Searches for a CA(m v^d; t, k, v) made of `m` cosets of a `d`-dimensional
/// code over `Z_v` (`v` prime, so that every generator move can be aimed).
/// Restarts from random every `patience` moves without progress. Returns the
/// verified-by-construction array (every tuple covered) or `None`.
#[allow(clippy::too_many_arguments)]
pub fn search(t: usize, k: usize, v: u16, d: usize, m: usize, max_moves: u64, patience: u64, rng: &mut Rng, stop: &mut dyn Stop) -> Option<Array> {
    search_with(t, k, v, d, m, max_moves, patience, Knobs::default(), rng, stop)
}

/// Annealing knobs for [`search_with`].
#[derive(Clone, Copy, Debug)]
pub struct Knobs {
    /// Starting temperature of each restart.
    pub t0: f64,
    /// Multiplier applied every 1024 moves.
    pub cooling: f64,
    /// Temperature floor.
    pub t_min: f64,
    /// One in `gen_every` moves (outside coset 0) changes the generator.
    pub gen_every: usize,
}

impl Default for Knobs {
    fn default() -> Self {
        Knobs { t0: 0.6, cooling: 0.999, t_min: 0.08, gen_every: 4 }
    }
}

/// [`search`] with explicit annealing knobs.
#[allow(clippy::too_many_arguments)]
pub fn search_with(
    t: usize,
    k: usize,
    v: u16,
    d: usize,
    m: usize,
    max_moves: u64,
    patience: u64,
    kn: Knobs,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> Option<Array> {
    run(t, k, v, d, m, None, max_moves, patience, kn, rng, stop)
}

/// Like [`search_with`] but with the generator fixed to `gens` (`d` rows of
/// `k` symbols, row-major): only the coset leaders move.
#[allow(clippy::too_many_arguments)]
pub fn search_leaders(
    t: usize,
    k: usize,
    v: u16,
    gens: &[Sym],
    m: usize,
    max_moves: u64,
    patience: u64,
    kn: Knobs,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> Option<Array> {
    if k == 0 || gens.len() % k != 0 {
        return None;
    }
    run(t, k, v, gens.len() / k, m, Some(gens), max_moves, patience, kn, rng, stop)
}

#[allow(clippy::too_many_arguments)]
fn run(
    t: usize,
    k: usize,
    v: u16,
    d: usize,
    m: usize,
    fixed: Option<&[Sym]>,
    max_moves: u64,
    patience: u64,
    kn: Knobs,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> Option<Array> {
    if t > k || v < 2 || m == 0 || !crate::gf::prime_power(v as usize).is_some_and(|(_, e)| e == 1) {
        return None;
    }
    if fixed.is_some_and(|g| g.len() != d * k || g.iter().any(|&x| x >= v)) || (fixed.is_some() && m < 2) {
        return None;
    }
    let vu = v as usize;
    let q = vu.checked_pow(d as u32)?;
    let n = m.checked_mul(q)?;
    let sp = Space::uniform(&vec![v; k], t).ok()?;
    let mut digits = vec![0usize; q * d];
    for j in 0..q {
        let mut y = j;
        for b in 0..d {
            digits[j * d + b] = y % vu;
            y /= vu;
        }
    }
    let lay = Layout { v: vu, k, d, digits };
    let inv: Vec<usize> = (0..vu).map(|a| (1..vu).find(|&x| a * x % vu == 1).unwrap_or(0)).collect();
    let mut moves = 0u64;
    let mut buf: Vec<Sym> = Vec::new();
    while moves < max_moves && !stop.expired() {
        // Random start: leader 0 is the zero word (translating the array changes nothing).
        let mut vlead: Vec<Sym> = (0..m * k).map(|x| if x < k { 0 } else { rng.below(vu) as Sym }).collect();
        let mut gens: Vec<Sym> = match fixed {
            Some(g) => g.to_vec(),
            None => (0..d * k).map(|_| rng.below(vu) as Sym).collect(),
        };
        let mut a = Array::uniform(k, v);
        for i in 0..m {
            for j in 0..q {
                let row: Vec<Sym> = (0..k).map(|c| lay.cell(&vlead, &gens, i, j, c)).collect();
                a.push_row(&row);
            }
        }
        let mut st = State::new(&sp, None, &a, &[]);
        let mut best = st.uncovered();
        let mut last = moves;
        let mut temp = kn.t0;
        let mut undo: Vec<(usize, usize, Sym)> = Vec::new();
        while st.uncovered() > 0 {
            if moves >= max_moves || moves - last > patience {
                break;
            }
            if moves % 1024 == 0 {
                temp = (temp * kn.cooling).max(kn.t_min);
                if stop.expired() {
                    return None;
                }
            }
            moves += 1;
            // Aim at an uncovered tuple through a random row.
            let g = st.uncovered_at(rng.below(st.uncovered()));
            let s = sp.decode(g, &mut buf);
            let cols = sp.set_cols(s);
            // With a fixed generator only leaders 1.. move: aim through their rows.
            let r = if fixed.is_some() { q + rng.below(n - q) } else { rng.below(n) };
            let (i, j) = (r / q, r % q);
            let mis: Vec<usize> = (0..t).filter(|&p| st.to_cell(r, cols[p] as usize) != buf[p]).collect();
            if mis.is_empty() {
                continue;
            }
            let p = mis[rng.below(mis.len())];
            let c = cols[p] as usize;
            let delta = (buf[p] as usize + vu - st.to_cell(r, c) as usize) % vu;
            let used: Vec<usize> = (0..d).filter(|&b| lay.digits[j * d + b] != 0).collect();
            let gen_move = fixed.is_none() && !used.is_empty() && (i == 0 || rng.below(kn.gen_every.max(1)) == 0);
            undo.clear();
            let mut dl = 0i64;
            if gen_move {
                let b = used[rng.below(used.len())];
                let step = delta * inv[lay.digits[j * d + b]] % vu;
                gens[b * k + c] = ((gens[b * k + c] as usize + step) % vu) as Sym;
                for rr in 0..n {
                    let coef = lay.digits[(rr % q) * d + b];
                    if coef != 0 {
                        let old = st.to_cell(rr, c);
                        undo.push((rr, c, old));
                        dl += st.set_cell(rr, c, ((old as usize + coef * step) % vu) as Sym);
                    }
                }
                if !(dl <= 0 || rng.unit() < libm_exp(-(dl as f64) / temp)) {
                    gens[b * k + c] = ((gens[b * k + c] as usize + vu - step) % vu) as Sym;
                    for &(rr, cc, old) in undo.iter().rev() {
                        st.set_cell(rr, cc, old);
                    }
                }
            } else {
                if i == 0 {
                    continue; // leader 0 stays zero
                }
                vlead[i * k + c] = ((vlead[i * k + c] as usize + delta) % vu) as Sym;
                for jj in 0..q {
                    let rr = i * q + jj;
                    let old = st.to_cell(rr, c);
                    undo.push((rr, c, old));
                    dl += st.set_cell(rr, c, ((old as usize + delta) % vu) as Sym);
                }
                if !(dl <= 0 || rng.unit() < libm_exp(-(dl as f64) / temp)) {
                    vlead[i * k + c] = ((vlead[i * k + c] as usize + vu - delta) % vu) as Sym;
                    for &(rr, cc, old) in undo.iter().rev() {
                        st.set_cell(rr, cc, old);
                    }
                }
            }
            if st.uncovered() < best {
                best = st.uncovered();
                last = moves;
            }
        }
        if st.uncovered() == 0 {
            return Some(st.to_array());
        }
    }
    None
}

/// Generator (`d` rows of `k` symbols, row-major) of a balanced `d`-dimensional
/// code over `Z_v` (`v` prime): the first `zeros` columns are zero and the
/// others cycle through the points of the projective space PG(d-1, v), i.e.
/// the repeated simplex code, which has the largest minimum distance for its
/// length. Scaling a column by a unit or permuting columns maps a coset union
/// to an equivalent one, so for `v = 2, d = 2` every binary [k, 2] code is
/// one of these up to how many columns get each of the three points.
pub fn balanced_generator(k: usize, v: u16, d: usize, zeros: usize) -> Vec<Sym> {
    let vu = v as usize;
    let q = vu.pow(d as u32);
    // Projective points: nonzero vectors whose last nonzero digit is 1.
    let mut points: Vec<usize> = Vec::new();
    for x in 1..q {
        let mut y = x;
        let mut last = 0;
        for _ in 0..d {
            if y % vu != 0 {
                last = y % vu;
            }
            y /= vu;
        }
        if last == 1 {
            points.push(x);
        }
    }
    let mut g = vec![0 as Sym; d * k];
    for c in zeros.min(k)..k {
        let mut y = points[(c - zeros) % points.len()];
        for b in 0..d {
            g[b * k + c] = (y % vu) as Sym;
            y /= vu;
        }
    }
    g
}

/// The coverage problem of a coset union with a fixed generator, in the
/// quotient: for every `t`-set `S` the cosets of `C|S` in `Z_v^t` are the
/// classes a leader can cover, and the array is a covering array exactly when
/// the `m` leaders hit every class of every `S`.
struct Quotient {
    vt: usize,
    /// cls[s * vt + p] = class of pattern p (base-v digits, column j of S has weight v^j).
    cls: Vec<u16>,
    /// Number of classes of each set.
    ncls: Vec<u16>,
    /// cols[s * t + j] = j-th column of set s.
    cols: Vec<u32>,
    /// inc[c] = (set, weight of c in that set).
    inc: Vec<Vec<(u32, u32)>>,
}

impl Quotient {
    fn new(t: usize, k: usize, v: usize, d: usize, gens: &[Sym]) -> Option<Quotient> {
        let vt = v.checked_pow(t as u32)?;
        let q = v.checked_pow(d as u32)?;
        let mut sets: Vec<u32> = Vec::new();
        crate::space::for_each_combination(k, t, |s| sets.extend(s.iter().map(|&c| c as u32)));
        let ns = sets.len() / t.max(1);
        if ns.checked_mul(vt)? > 1 << 22 {
            return None;
        }
        let add = |a: usize, b: usize| -> usize {
            let (mut a, mut b, mut out, mut w) = (a, b, 0, 1);
            for _ in 0..t {
                out += ((a % v + b % v) % v) * w;
                a /= v;
                b /= v;
                w *= v;
            }
            out
        };
        let mut cls = vec![u16::MAX; ns * vt];
        let mut ncls = vec![0u16; ns];
        let mut inc: Vec<Vec<(u32, u32)>> = (0..k).map(|_| Vec::new()).collect();
        let mut sub: Vec<usize> = Vec::new();
        let mut seen = vec![false; vt];
        for s in 0..ns {
            let cs = &sets[s * t..s * t + t];
            let mut w = 1u32;
            for &c in cs {
                inc[c as usize].push((s as u32, w));
                w *= v as u32;
            }
            // The projected code C|S as a set of patterns.
            sub.clear();
            seen.iter_mut().for_each(|x| *x = false);
            for j in 0..q {
                let (mut y, mut pat, mut wt) = (j, 0usize, 1usize);
                let mut coef = [0usize; 16];
                for cf in coef.iter_mut().take(d) {
                    *cf = y % v;
                    y /= v;
                }
                for &c in cs {
                    let mut x = 0;
                    for (b, &cf) in coef.iter().enumerate().take(d) {
                        x += cf * gens[b * k + c as usize] as usize;
                    }
                    pat += (x % v) * wt;
                    wt *= v;
                }
                if !seen[pat] {
                    seen[pat] = true;
                    sub.push(pat);
                }
            }
            let row = &mut cls[s * vt..s * vt + vt];
            let mut n = 0u16;
            for p in 0..vt {
                if row[p] == u16::MAX {
                    for &h in &sub {
                        row[add(p, h)] = n;
                    }
                    n += 1;
                }
            }
            ncls[s] = n;
        }
        Some(Quotient { vt, cls, ncls, cols: sets, inc })
    }
}

/// Result of one [`leaders_tabu_run`].
#[derive(Clone, Debug)]
pub struct TabuRun {
    /// The covering array, when every class was covered.
    pub array: Option<Array>,
    /// Fewest uncovered classes seen (`usize::MAX` when the instance was
    /// rejected up front: some `t`-set has more classes than there are leaders).
    pub best_uncovered: usize,
    /// Tabu steps taken.
    pub steps: u64,
    /// Work spent: t-set updates over all evaluated and applied moves. It
    /// depends only on the inputs and the seed, so a work budget is a
    /// deterministic stop that scales with the instance size.
    pub work: u64,
}

/// Tabu search over the coset leaders of a fixed generator (`gens`, `d` rows
/// of `k` symbols over `Z_v`, `v` prime), in the quotient space: each step
/// picks a random uncovered class of a random `t`-set and makes the best
/// non-tabu single-symbol leader change that covers it (Nurmela's covering
/// array tabu search, on `m - 1` free leaders instead of `N` rows). Returns
/// the CA(m v^d; t, k, v) or `None` when `max_steps` steps are spent.
#[allow(clippy::too_many_arguments)]
pub fn leaders_tabu(t: usize, k: usize, v: u16, gens: &[Sym], m: usize, max_steps: u64, tenure: u64, rng: &mut Rng, stop: &mut dyn Stop) -> Option<Array> {
    leaders_tabu_run(t, k, v, gens, m, max_steps, u64::MAX, tenure, rng, stop).array
}

/// [`leaders_tabu`] with a work budget as well as a step budget, reporting
/// what it spent and how close it came.
#[allow(clippy::too_many_arguments)]
pub fn leaders_tabu_run(
    t: usize,
    k: usize,
    v: u16,
    gens: &[Sym],
    m: usize,
    max_steps: u64,
    max_work: u64,
    tenure: u64,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> TabuRun {
    let vu = v as usize;
    let mut out = TabuRun { array: None, best_uncovered: usize::MAX, steps: 0, work: 0 };
    if t == 0 || t > k || v < 2 || m < 2 || gens.len() % k != 0 || gens.len() / k > 16 || gens.iter().any(|&x| x >= v) {
        return out;
    }
    if !crate::gf::prime_power(vu).is_some_and(|(_, e)| e == 1) {
        return out;
    }
    let d = gens.len() / k;
    let Some(qz) = Quotient::new(t, k, vu, d, gens) else { return out };
    if qz.ncls.iter().any(|&n| n as usize > m) {
        return out; // some t-set has more classes than there are leaders
    }
    let ns = qz.ncls.len();
    let vt = qz.vt;
    let mut lead = vec![0 as Sym; m * k];
    let mut pat = vec![0u32; m * ns];
    let mut cnt = vec![0u16; ns * vt];
    let mut pos = vec![u32::MAX; ns * vt];
    let mut unc: Vec<u32> = Vec::new();
    let mut tabu = vec![0u64; m * k];
    let mut step = 0u64;
    let mut work = 0u64;
    let patience = ((m - 1) as u64 * k as u64 * 2000).max(20_000);
    'restart: while step < max_steps && work < max_work && !stop.expired() {
        // Random start (leader 0 = 0: translating the array changes nothing).
        for x in lead[k..].iter_mut() {
            *x = rng.below(vu) as Sym;
        }
        cnt.iter_mut().for_each(|x| *x = 0);
        for i in 0..m {
            for s in 0..ns {
                let mut p = 0u32;
                let mut w = 1u32;
                for j in 0..t {
                    p += lead[i * k + qz.cols[s * t + j] as usize] as u32 * w;
                    w *= v as u32;
                }
                pat[i * ns + s] = p;
                cnt[s * vt + qz.cls[s * vt + p as usize] as usize] += 1;
            }
        }
        work += (m * ns) as u64;
        unc.clear();
        pos.iter_mut().for_each(|x| *x = u32::MAX);
        for s in 0..ns {
            for c in 0..qz.ncls[s] as usize {
                if cnt[s * vt + c] == 0 {
                    pos[s * vt + c] = unc.len() as u32;
                    unc.push((s * vt + c) as u32);
                }
            }
        }
        tabu.iter_mut().for_each(|x| *x = 0);
        let mut best = unc.len();
        let mut last = step;
        while !unc.is_empty() {
            if step >= max_steps || work >= max_work || step - last > patience {
                out.best_uncovered = out.best_uncovered.min(best);
                continue 'restart;
            }
            if step % 1024 == 0 && stop.expired() {
                out.best_uncovered = out.best_uncovered.min(best);
                break 'restart;
            }
            step += 1;
            let key = unc[rng.below(unc.len())] as usize;
            let (s, target) = (key / vt, key % vt);
            let p0 = s * vt;
            let mut best_d = i64::MAX;
            let mut ties = 0usize;
            let mut chosen = None;
            for i in 1..m {
                let pi = pat[i * ns + s] as usize;
                let mut w = 1usize;
                for j in 0..t {
                    let c = qz.cols[s * t + j] as usize;
                    let x = lead[i * k + c] as usize;
                    for nd in 0..vu {
                        if nd == x || qz.cls[p0 + pi + nd * w - x * w] as usize != target {
                            continue;
                        }
                        // Score: change in the number of uncovered classes.
                        let mut dl = 0i64;
                        work += qz.inc[c].len() as u64;
                        for &(ss, ww) in &qz.inc[c] {
                            let (ss, ww) = (ss as usize, ww as usize);
                            let q0 = pat[i * ns + ss] as usize;
                            let a = qz.cls[ss * vt + q0];
                            let b = qz.cls[ss * vt + q0 + nd * ww - x * ww];
                            if a != b {
                                dl += (cnt[ss * vt + a as usize] == 1) as i64 - (cnt[ss * vt + b as usize] == 0) as i64;
                            }
                        }
                        // Tabu unless it beats the best of this restart (aspiration).
                        if tabu[i * k + c] > step && (unc.len() as i64 + dl) >= best as i64 {
                            continue;
                        }
                        if dl < best_d {
                            best_d = dl;
                            ties = 1;
                            chosen = Some((i, c, nd as Sym));
                        } else if dl == best_d {
                            ties += 1;
                            if rng.below(ties) == 0 {
                                chosen = Some((i, c, nd as Sym));
                            }
                        }
                    }
                    w *= vu;
                }
            }
            let Some((i, c, nd)) = chosen else { continue };
            let x = lead[i * k + c] as usize;
            work += qz.inc[c].len() as u64;
            for &(ss, ww) in &qz.inc[c] {
                let (ss, ww) = (ss as usize, ww as usize);
                let q0 = pat[i * ns + ss] as usize;
                let q1 = q0 + nd as usize * ww - x * ww;
                pat[i * ns + ss] = q1 as u32;
                let a = ss * vt + qz.cls[ss * vt + q0] as usize;
                let b = ss * vt + qz.cls[ss * vt + q1] as usize;
                if a != b {
                    cnt[a] -= 1;
                    if cnt[a] == 0 {
                        pos[a] = unc.len() as u32;
                        unc.push(a as u32);
                    }
                    if cnt[b] == 0 {
                        let at = pos[b] as usize;
                        let moved = *unc.last().unwrap();
                        unc[at] = moved;
                        pos[moved as usize] = at as u32;
                        unc.pop();
                        pos[b] = u32::MAX;
                    }
                    cnt[b] += 1;
                }
            }
            lead[i * k + c] = nd;
            tabu[i * k + c] = step + tenure;
            if unc.len() < best {
                best = unc.len();
                last = step;
            }
        }
        out.best_uncovered = 0;
        out.array = Some(coset_array(k, vu, d, gens, &lead, m));
        break;
    }
    out.steps = step;
    out.work = work;
    out
}

/// Zero-column counts worth trying for a balanced `d`-dimensional generator
/// on `k` columns, in order: `k mod P` when it is not 0 (the other columns
/// then repeat each of the `P` projective points equally often; CA(32; 4, 13,
/// 2) needs this one: 4 + 4 + 4 columns and one zero column), then none
/// (largest minimum distance).
pub fn zero_options(k: usize, v: u16, d: usize) -> Vec<usize> {
    let vu = v as usize;
    let p = (vu.pow(d as u32) - 1) / (vu - 1);
    let mut z = Vec::new();
    if k % p != 0 && k > p {
        z.push(k % p);
    }
    z.push(0);
    z
}

/// One coset-union structure in the `ca` portfolio: a balanced generator of
/// dimension `d` with `zeros` zero columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub d: usize,
    pub zeros: usize,
}

/// The coset-union structures to try for CA(t, k, v) when an array of
/// `known_rows` rows is already in hand: every dimension `d` with at least
/// two cosets below `known_rows`, each with the zero-column counts of
/// [`zero_options`]. Empty unless `v` is prime.
pub fn portfolio(t: usize, k: usize, v: u16, known_rows: usize) -> Vec<Job> {
    let vu = v as usize;
    let mut jobs = Vec::new();
    if t < 2 || t > k || !crate::gf::prime_power(vu).is_some_and(|(_, e)| e == 1) {
        return jobs;
    }
    let mut d = 1;
    while d <= 16 && vu.pow(d as u32) * 2 < known_rows {
        for zeros in zero_options(k, v, d) {
            jobs.push(Job { d, zeros });
        }
        d += 1;
    }
    jobs
}

/// Runs one portfolio job: the largest coset union below `known_rows`
/// first, then one coset fewer after every success, until a size fails, the
/// next size would fall below `lower_bound`, or `max_work` is spent. Returns
/// the smallest array found.
#[allow(clippy::too_many_arguments)]
pub fn run_job(
    t: usize,
    k: usize,
    v: u16,
    job: Job,
    known_rows: usize,
    lower_bound: usize,
    max_work: u64,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> Option<Array> {
    let q = (v as usize).checked_pow(job.d as u32)?;
    let gens = balanced_generator(k, v, job.d, job.zeros);
    // A covering array over v symbols has at least v^t rows.
    let floor = lower_bound.max((v as usize).checked_pow(t as u32)?);
    let mut m = known_rows.saturating_sub(1) / q;
    let mut left = max_work;
    let mut best = None;
    while m >= 2 && m * q >= floor && left > 0 && !stop.expired() {
        let r = leaders_tabu_run(t, k, v, &gens, m, u64::MAX, left, 8, rng, stop);
        left = left.saturating_sub(r.work);
        match r.array {
            Some(a) => {
                best = Some(a);
                m -= 1;
            }
            None => break,
        }
    }
    best
}

/// Rows `V_i + c` for every leader and every codeword of the code spanned by `gens`.
pub fn coset_array(k: usize, v: usize, d: usize, gens: &[Sym], lead: &[Sym], m: usize) -> Array {
    let q = v.pow(d as u32);
    let mut a = Array::uniform(k, v as u16);
    let mut row = vec![0 as Sym; k];
    for i in 0..m {
        for j in 0..q {
            let mut coef = [0usize; 16];
            let mut y = j;
            for cf in coef.iter_mut().take(d) {
                *cf = y % v;
                y /= v;
            }
            for (c, cell) in row.iter_mut().enumerate() {
                let mut x = lead[i * k + c] as usize;
                for (b, &cf) in coef.iter().enumerate().take(d) {
                    x += cf * gens[b * k + c] as usize;
                }
                *cell = (x % v) as Sym;
            }
            a.push_row(&row);
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::verify::verify_uniform;

    #[test]
    fn balanced_generators() {
        // [13,2] binary: one zero column, then the 3 projective points 4 times each.
        let g = balanced_generator(13, 2, 2, 1);
        let mut types = [0usize; 4];
        for c in 0..13 {
            types[(g[c] + 2 * g[13 + c]) as usize] += 1;
        }
        assert_eq!(types, [1, 4, 4, 4]);
        // Ternary [8,2]: 4 projective points, each column a nonzero point.
        let g = balanced_generator(8, 3, 2, 0);
        assert!((0..8).all(|c| g[c] != 0 || g[8 + c] != 0));
        assert_eq!(zero_options(13, 2, 2), vec![1, 0]);
        assert_eq!(zero_options(12, 2, 2), vec![0]);
        assert_eq!(zero_options(13, 2, 1), vec![0]);
    }

    #[test]
    fn leader_tabu_and_portfolio() {
        let gens = balanced_generator(13, 2, 2, 1);
        let r = leaders_tabu_run(4, 13, 2, &gens, 8, u64::MAX, 50_000_000, 8, &mut Rng::new(9), &mut NoStop);
        let a = r.array.unwrap();
        assert!(verify_uniform(&a, 4).ok());
        assert!(r.work > 0 && r.steps > 0);
        // 7 leaders cannot cover a t-set with 8 classes: rejected up front.
        let r = leaders_tabu_run(4, 13, 2, &gens, 7, u64::MAX, 50_000_000, 8, &mut Rng::new(9), &mut NoStop);
        assert!(r.array.is_none() && r.best_uncovered == usize::MAX && r.work == 0);
        let jobs = portfolio(4, 13, 2, 36);
        assert!(jobs.contains(&Job { d: 2, zeros: 1 }));
        assert!(portfolio(4, 13, 4, 300).is_empty()); // 4 is not prime
        let a = run_job(4, 13, 2, Job { d: 2, zeros: 1 }, 40, 16, 200_000_000, &mut Rng::new(1), &mut NoStop).unwrap();
        assert_eq!(a.rows(), 32);
    }

    #[test]
    fn coset_unions_cover() {
        let mut rng = Rng::new(1);
        // CA(16; 3, 12, 2) as 4 cosets of a [12, 2] binary code (a structural
        // check only: CAN(3,12,2) = 15, which is not a union of 4-row cosets).
        let a = search(3, 12, 2, 2, 4, 20_000_000, 100_000, &mut rng, &mut NoStop).unwrap();
        assert_eq!(a.rows(), 16);
        assert!(verify_uniform(&a, 3).ok());
    }
}
