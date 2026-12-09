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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::verify::verify_uniform;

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
