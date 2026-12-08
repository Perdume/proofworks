//! Constraint-aware one-row-at-a-time density greedy (AETG/PICT family).
//!
//! Each new row starts from a random uncovered tuple; the other columns are
//! filled in random order, each with the value that completes the most
//! still-uncovered tuples whose other columns are already set. Of
//! `candidates` such rows the one covering the most new tuples is kept. The
//! result is only a starting point for [`crate::anneal`].

use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::{EXCLUDED, State};
use crate::array::{Array, Sym};
use crate::constraint::{Constraints, UNSET};
use crate::rng::Rng;
use crate::space::Space;

/// Greedy construction. `seeds` are partial rows (`UNSET` = free) that are
/// completed and placed first. Returns `None` if a seed row cannot be
/// completed under the constraints.
pub fn greedy(sp: &Space, cons: Option<&Constraints>, excluded: &[bool], seeds: &[Vec<Sym>], candidates: usize, rng: &mut Rng) -> Option<Array> {
    let k = sp.cols();
    let empty = Array::new(sp.levels().to_vec());
    let mut st = State::new(sp, cons, &empty, excluded);
    let cons = cons.filter(|c| !c.is_empty());
    let mut g = Builder { sp, cons, row: vec![UNSET; k], scratch: vec![UNSET; k], order: (0..k).collect(), score: Vec::new() };
    let mut rows = Array::new(sp.levels().to_vec());
    for seed in seeds {
        g.row.copy_from_slice(seed);
        g.fill(&st, rng)?;
        st.push_row(&g.row);
        rows.push_row(&g.row);
    }
    let mut buf = Vec::new();
    while st.uncovered() > 0 {
        let mut best: Option<(usize, Vec<Sym>)> = None;
        for _ in 0..candidates.max(1) {
            let u = st.uncovered_at(rng.below(st.uncovered()));
            let s = sp.decode(u, &mut buf);
            g.row.fill(UNSET);
            for (j, &c) in sp.set_cols(s).iter().enumerate() {
                g.row[c as usize] = buf[j];
            }
            if g.fill(&st, rng).is_none() {
                continue;
            }
            let gain = st.gain(&g.row);
            if best.as_ref().is_none_or(|b| gain > b.0) {
                best = Some((gain, g.row.clone()));
            }
        }
        let (gain, row) = best?;
        if gain == 0 {
            return None; // cannot make progress (should not happen for required tuples)
        }
        st.push_row(&row);
        rows.push_row(&row);
    }
    Some(rows)
}

struct Builder<'a> {
    sp: &'a Space,
    cons: Option<&'a Constraints>,
    row: Vec<Sym>,
    scratch: Vec<Sym>,
    order: Vec<usize>,
    score: Vec<u32>,
}

impl Builder<'_> {
    /// Fills the `UNSET` cells of `self.row` greedily.
    fn fill(&mut self, st: &State<'_>, rng: &mut Rng) -> Option<()> {
        let sp = self.sp;
        if let Some(cs) = self.cons {
            // The fixed part must be completable.
            self.scratch.copy_from_slice(&self.row);
            if !cs.complete(&mut self.scratch, None, rng, 100_000) {
                return None;
            }
        }
        rng.shuffle(&mut self.order);
        for oi in 0..self.order.len() {
            let c = self.order[oi];
            if self.row[c] != UNSET {
                continue;
            }
            let v = sp.levels()[c] as usize;
            self.score.clear();
            self.score.resize(v, 0);
            for inc in sp.incidence(c) {
                let s = inc.set as usize;
                let cols = sp.set_cols(s);
                let w = sp.set_weights(s);
                let mut base = sp.offset(s);
                let mut complete = true;
                for (j, &cc) in cols.iter().enumerate() {
                    let cc = cc as usize;
                    if cc == c {
                        continue;
                    }
                    let x = self.row[cc];
                    if x == UNSET {
                        complete = false;
                        break;
                    }
                    base += x as u32 * w[j];
                }
                if !complete {
                    continue;
                }
                for x in 0..v {
                    if st.count(base + x as u32 * inc.weight) == 0 {
                        self.score[x] += 1;
                    }
                }
            }
            // Pick the best feasible value, ties at random.
            let mut best = None::<(u32, usize)>;
            let mut ties = 0;
            let start = rng.below(v);
            for i in 0..v {
                let x = (start + i) % v;
                if let Some(cs) = self.cons.filter(|cs| cs.involves(c)) {
                    self.row[c] = x as Sym;
                    let ok = cs.consistent_at(&self.row, c) && {
                        self.scratch.copy_from_slice(&self.row);
                        let ci = cs.component(c).unwrap();
                        cs.complete_component(ci, &mut self.scratch, None, rng, 100_000)
                    };
                    self.row[c] = UNSET;
                    if !ok {
                        continue;
                    }
                }
                let sc = self.score[x];
                match best {
                    Some((b, _)) if sc < b => {}
                    Some((b, _)) if sc == b => {
                        ties += 1;
                        if rng.below(ties + 1) == 0 {
                            best = Some((sc, x));
                        }
                    }
                    _ => {
                        best = Some((sc, x));
                        ties = 0;
                    }
                }
            }
            let (_, x) = best?;
            self.row[c] = x as Sym;
        }
        debug_assert!(self.cons.is_none_or(|cs| cs.valid(&self.row)));
        let _ = EXCLUDED;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::verify_uniform;
    #[test]
    fn greedy_covers() {
        for (t, k, v) in [(2usize, 10usize, 3u16), (3, 8, 2), (2, 30, 4)] {
            let levels = vec![v; k];
            let sp = Space::uniform(&levels, t).unwrap();
            let mut rng = Rng::new(1);
            let a = greedy(&sp, None, &[], &[], 3, &mut rng).unwrap();
            assert!(verify_uniform(&a, t).ok());
        }
    }
}
