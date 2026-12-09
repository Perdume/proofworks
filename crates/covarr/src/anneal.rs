//! Simulated-annealing repair of a fixed-size array, and the row-deletion
//! loop built on it.
//!
//! State: the `N x k` array, a coverage count per tuple, and the set of
//! uncovered required tuples kept as a dense list plus a position index so
//! that sampling, insertion and removal are all O(1). (The Phase 0 probe drew
//! uncovered tuples by rejection sampling and slowed down 14x near the end.)
//!
//! Move: draw an uncovered tuple `u` on column set `S`; find the rows that
//! disagree with `u` on the fewest columns of `S`; change one disagreeing
//! cell of one of them to `u`'s symbol. A row that disagrees in one column
//! covers `u` after the move. The cost change is evaluated read-only over the
//! sets containing the column, and the move is accepted by the Metropolis
//! rule. Constrained columns use a multi-cell move whose row is repaired by
//! the constraint solver, so every row stays valid at all times.

use alloc::vec;
use alloc::vec::Vec;

use crate::array::{Array, Sym};
use crate::constraint::{Constraints, UNSET};
use crate::rng::Rng;
use crate::space::Space;

/// Count value that marks a tuple no valid row can show (never required).
pub const EXCLUDED: u32 = 1 << 30;

/// Annealing knobs.
#[derive(Clone, Debug)]
pub struct Params {
    /// Starting temperature of each repair attempt.
    pub t0: f64,
    /// Multiplicative cooling applied every `cool_every` moves.
    pub cooling: f64,
    /// Moves between temperature updates.
    pub cool_every: u64,
    /// Temperature floor.
    pub t_min: f64,
    /// Probability of moving a random row instead of a best-matching row.
    pub random_row: f64,
    /// Best-matching rows whose move is evaluated per step; the best one is
    /// proposed (1 = pick one at random without comparing).
    pub sample: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { t0: 1.0, cooling: 0.995, cool_every: 2048, t_min: 0.05, random_row: 0.05, sample: 4 }
    }
}

/// Stops a search: a move budget and an optional external clock.
pub trait Stop {
    /// Called every few thousand moves; `true` aborts.
    fn expired(&mut self) -> bool;
}

/// Why an annealing call returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Every required tuple is covered.
    Solved,
    /// The move budget of this call is spent (the state can be resumed).
    Budget,
    /// The external stop fired.
    Stopped,
    /// No progress for `patience` moves.
    Stalled,
}

/// Never expires.
pub struct NoStop;
impl Stop for NoStop {
    fn expired(&mut self) -> bool {
        false
    }
}

/// The mutable search state.
pub struct State<'a> {
    sp: &'a Space,
    cons: Option<&'a Constraints>,
    k: usize,
    n: usize,
    cells: Vec<Sym>,
    /// fixed (seeded) cells
    fixed: Vec<bool>,
    /// number of leading rows that may not be deleted (seed rows)
    pinned_rows: usize,
    cnt: Vec<u32>,
    unc: Vec<u32>,
    pos: Vec<u32>,
    /// moves performed so far
    pub moves: u64,
    /// temperature when the last annealing call returned
    pub temp: f64,
    // scratch
    tup: Vec<Sym>,
    cand: Vec<u32>,
    rowbuf: Vec<Sym>,
    changes: Vec<(usize, Sym)>,
}

const NOPOS: u32 = u32::MAX;

impl<'a> State<'a> {
    /// Builds the state. `excluded(g)` marks tuples that need no cover.
    pub fn new(sp: &'a Space, cons: Option<&'a Constraints>, a: &Array, excluded: &[bool]) -> State<'a> {
        assert_eq!(a.levels(), sp.levels());
        let total = sp.total();
        let mut st = State {
            sp,
            cons: cons.filter(|c| !c.is_empty()),
            k: a.cols(),
            n: 0,
            cells: Vec::new(),
            fixed: Vec::new(),
            pinned_rows: 0,
            cnt: vec![0; total],
            unc: Vec::new(),
            pos: vec![NOPOS; total],
            moves: 0,
            temp: 0.0,
            tup: Vec::new(),
            cand: Vec::new(),
            rowbuf: vec![0; a.cols()],
            changes: Vec::new(),
        };
        for (g, &e) in excluded.iter().enumerate() {
            if e {
                st.cnt[g] = EXCLUDED;
            }
        }
        for g in 0..total {
            if st.cnt[g] == 0 {
                st.unc_insert(g as u32);
            }
        }
        for r in 0..a.rows() {
            st.push_row(a.row(r));
        }
        st
    }

    /// Marks the first `rows` rows as seed rows and fixes the given cells.
    pub fn pin(&mut self, rows: usize, fixed_cells: &[(usize, usize)]) {
        self.pinned_rows = rows;
        self.fixed = vec![false; self.n * self.k];
        for &(r, c) in fixed_cells {
            self.fixed[r * self.k + c] = true;
        }
    }

    #[inline]
    fn unc_insert(&mut self, g: u32) {
        self.pos[g as usize] = self.unc.len() as u32;
        self.unc.push(g);
    }
    #[inline]
    fn unc_remove(&mut self, g: u32) {
        let p = self.pos[g as usize] as usize;
        let last = self.unc.pop().unwrap();
        if p < self.unc.len() {
            self.unc[p] = last;
            self.pos[last as usize] = p as u32;
        }
        self.pos[g as usize] = NOPOS;
    }

    /// Number of uncovered required tuples.
    #[inline]
    pub fn uncovered(&self) -> usize {
        self.unc.len()
    }
    /// Number of rows.
    #[inline]
    pub fn rows(&self) -> usize {
        self.n
    }

    /// Cell `(r, c)`.
    #[inline]
    pub fn to_cell(&self, r: usize, c: usize) -> Sym {
        self.cells[r * self.k + c]
    }

    /// The `i`-th uncovered tuple (`i < uncovered()`).
    #[inline]
    pub fn uncovered_at(&self, i: usize) -> u32 {
        self.unc[i]
    }

    /// Coverage count of tuple `g` (`>= EXCLUDED` for impossible tuples).
    #[inline]
    pub fn count(&self, g: u32) -> u32 {
        self.cnt[g as usize]
    }

    /// Number of currently uncovered tuples that `row` would cover.
    pub fn gain(&self, row: &[Sym]) -> usize {
        (0..self.sp.num_sets()).filter(|&s| self.cnt[self.sp.index_of(s, row) as usize] == 0).count()
    }

    /// Appends a row and counts its tuples.
    pub fn push_row(&mut self, row: &[Sym]) {
        self.cells.extend_from_slice(row);
        if !self.fixed.is_empty() {
            self.fixed.extend(core::iter::repeat_n(false, self.k));
        }
        let r = self.n;
        self.n += 1;
        for s in 0..self.sp.num_sets() {
            let g = self.sp.index_of(s, &self.cells[r * self.k..(r + 1) * self.k]);
            self.inc(g);
        }
    }

    #[inline]
    fn inc(&mut self, g: u32) {
        let c = &mut self.cnt[g as usize];
        *c += 1;
        if *c == 1 {
            self.unc_remove(g);
        }
    }
    #[inline]
    fn dec(&mut self, g: u32) {
        let c = &mut self.cnt[g as usize];
        *c -= 1;
        if *c == 0 {
            self.unc_insert(g);
        }
    }

    /// Deletes row `r` (the last row takes its place).
    pub fn delete_row(&mut self, r: usize) {
        let k = self.k;
        for s in 0..self.sp.num_sets() {
            let g = self.sp.index_of(s, &self.cells[r * k..(r + 1) * k]);
            self.dec(g);
        }
        let last = self.n - 1;
        if r != last {
            for c in 0..k {
                self.cells[r * k + c] = self.cells[last * k + c];
            }
            if !self.fixed.is_empty() {
                for c in 0..k {
                    self.fixed[r * k + c] = self.fixed[last * k + c];
                }
            }
        }
        self.cells.truncate(last * k);
        if !self.fixed.is_empty() {
            self.fixed.truncate(last * k);
        }
        self.n -= 1;
    }

    /// The row whose removal uncovers the fewest tuples (ties broken at random).
    pub fn weakest_row(&self, rng: &mut Rng) -> usize {
        let k = self.k;
        let mut best = usize::MAX;
        let mut who = Vec::new();
        for r in self.pinned_rows..self.n {
            let row = &self.cells[r * k..(r + 1) * k];
            let mut u = 0;
            for s in 0..self.sp.num_sets() {
                if self.cnt[self.sp.index_of(s, row) as usize] == 1 {
                    u += 1;
                    if u > best {
                        break;
                    }
                }
            }
            if u < best {
                best = u;
                who.clear();
            }
            if u == best {
                who.push(r);
            }
        }
        if who.is_empty() {
            return self.n - 1;
        }
        who[rng.below(who.len())]
    }

    /// Current array.
    pub fn to_array(&self) -> Array {
        let mut a = Array::new(self.sp.levels().to_vec());
        for r in 0..self.n {
            a.push_row(&self.cells[r * self.k..(r + 1) * self.k]);
        }
        a
    }

    /// Change in the number of uncovered tuples if cell `(r, c)` becomes `x`.
    #[inline]
    fn delta_cell(&self, r: usize, c: usize, x: Sym) -> i64 {
        let k = self.k;
        let row = &self.cells[r * k..(r + 1) * k];
        let old = row[c] as i64;
        let dx = x as i64 - old;
        let mut d = 0i64;
        for inc in self.sp.incidence(c) {
            let g = self.sp.index_of(inc.set as usize, row) as usize;
            let g2 = (g as i64 + dx * inc.weight as i64) as usize;
            d += (self.cnt[g] == 1) as i64;
            d -= (self.cnt[g2] == 0) as i64;
        }
        d
    }

    /// Applies cell change and returns the change in uncovered count.
    #[inline]
    pub fn set_cell(&mut self, r: usize, c: usize, x: Sym) -> i64 {
        let before = self.unc.len() as i64;
        let k = self.k;
        let old = self.cells[r * k + c];
        if old == x {
            return 0;
        }
        let dx = x as i64 - old as i64;
        let sp = self.sp;
        for inc in sp.incidence(c) {
            let g = sp.index_of(inc.set as usize, &self.cells[r * k..(r + 1) * k]);
            let g2 = (g as i64 + dx * inc.weight as i64) as u32;
            self.dec(g);
            self.inc(g2);
        }
        self.cells[r * k + c] = x;
        self.unc.len() as i64 - before
    }

    /// Runs annealing until every required tuple is covered, the move budget
    /// runs out, the stop signal fires, or the search makes no progress for
    /// `patience` moves.
    pub fn anneal(&mut self, p: &Params, rng: &mut Rng, max_moves: u64, patience: u64, stop: &mut dyn Stop) -> Outcome {
        self.anneal_from(p, p.t0, rng, max_moves, patience, stop)
    }

    /// [`State::anneal`] with an explicit starting temperature.
    pub fn anneal_from(&mut self, p: &Params, t_start: f64, rng: &mut Rng, max_moves: u64, patience: u64, stop: &mut dyn Stop) -> Outcome {
        let mut temp = t_start;
        self.temp = temp;
        let mut best = self.unc.len();
        let mut last_improve = self.moves;
        let start = self.moves;
        let k = self.k;
        let has_fixed = !self.fixed.is_empty();
        while !self.unc.is_empty() {
            if self.moves - start >= max_moves {
                self.temp = temp;
                return Outcome::Budget;
            }
            if self.moves % p.cool_every == 0 {
                temp = (temp * p.cooling).max(p.t_min);
                if stop.expired() {
                    self.temp = temp;
                    return Outcome::Stopped;
                }
                if self.moves - last_improve > patience {
                    self.temp = temp;
                    return Outcome::Stalled;
                }
            }
            self.moves += 1;
            // 1. uncovered tuple
            let g = self.unc[rng.below(self.unc.len())];
            let mut tup = core::mem::take(&mut self.tup);
            let s = self.sp.decode(g, &mut tup);
            let cols = self.sp.set_cols(s);
            // 2. row
            let r = if rng.unit() < p.random_row || self.n == 0 {
                self.cand.clear();
                rng.below(self.n.max(1))
            } else {
                let mut bestm = u32::MAX;
                self.cand.clear();
                for r in 0..self.n {
                    let base = r * k;
                    let mut m = 0u32;
                    for (j, &c) in cols.iter().enumerate() {
                        let c = c as usize;
                        if self.cells[base + c] != tup[j] {
                            m += if has_fixed && self.fixed[base + c] { 1000 } else { 1 };
                        }
                    }
                    if m < bestm {
                        bestm = m;
                        self.cand.clear();
                    }
                    if m == bestm {
                        self.cand.push(r as u32);
                    }
                }
                self.cand[rng.below(self.cand.len())] as usize
            };
            // 3. column: a random disagreeing, unfixed position (of up to
            //    `sample` candidate rows, the one with the best delta)
            let mut choice: Option<(usize, usize, i64)> = None; // (row, pos, delta)
            let tries = if p.sample > 1 && self.cand.len() > 1 { p.sample.min(self.cand.len()) } else { 1 };
            let mut ties = 0usize;
            for tri in 0..tries {
                let rr = if tri == 0 { r } else { self.cand[rng.below(self.cand.len())] as usize };
                let base = rr * k;
                let mut npos = 0usize;
                let mut pick = usize::MAX;
                for (j, &c) in cols.iter().enumerate() {
                    let c = c as usize;
                    if self.cells[base + c] != tup[j] && !(has_fixed && self.fixed[base + c]) {
                        npos += 1;
                        if rng.below(npos) == 0 {
                            pick = j;
                        }
                    }
                }
                if pick == usize::MAX {
                    continue;
                }
                let c = cols[pick] as usize;
                let d = if tries > 1 && !self.cons.is_some_and(|cs| cs.involves(c)) { self.delta_cell(rr, c, tup[pick]) } else { 0 };
                match choice {
                    Some((_, _, bd)) if d > bd => {}
                    Some((_, _, bd)) if d == bd => {
                        ties += 1;
                        if rng.below(ties + 1) == 0 {
                            choice = Some((rr, pick, d));
                        }
                    }
                    _ => {
                        choice = Some((rr, pick, d));
                        ties = 0;
                    }
                }
            }
            let Some((r, pick, d0)) = choice else {
                self.tup = tup;
                continue;
            };
            let c = cols[pick] as usize;
            let x = tup[pick];
            let constrained = self.cons.is_some_and(|cs| cs.involves(c));
            if !constrained {
                let d = if tries > 1 { d0 } else { self.delta_cell(r, c, x) };
                if d <= 0 || rng.unit() < libm_exp(-(d as f64) / temp) {
                    self.set_cell(r, c, x);
                }
            } else {
                self.constrained_move(r, s, &tup, temp, rng);
            }
            self.tup = tup;
            if self.unc.len() < best {
                best = self.unc.len();
                last_improve = self.moves;
            }
        }
        self.temp = temp;
        Outcome::Solved
    }

    /// Multi-cell move under constraints: force tuple `tup` on set `s` into
    /// row `r`, repair the rest of the row with the solver (keeping as many
    /// cells as possible), then accept or undo.
    fn constrained_move(&mut self, r: usize, s: usize, tup: &[Sym], temp: f64, rng: &mut Rng) {
        let cons = self.cons.unwrap();
        let k = self.k;
        let cols = self.sp.set_cols(s);
        // The whole tuple is forced into the row, so a fixed (seeded) cell
        // that disagrees with it rules this row out.
        if !self.fixed.is_empty() && cols.iter().zip(tup).any(|(&c, &x)| self.fixed[r * k + c as usize] && self.cells[r * k + c as usize] != x) {
            return;
        }
        let mut row = core::mem::take(&mut self.rowbuf);
        row.copy_from_slice(&self.cells[r * k..(r + 1) * k]);
        let cur: Vec<Sym> = row.clone();
        for (j, &c) in cols.iter().enumerate() {
            row[c as usize] = tup[j];
        }
        if !cons.valid(&row) {
            // Free the constrained cells of the touched components (except the
            // tuple's own and fixed cells) and let the solver refill them.
            for (j, &c) in cols.iter().enumerate() {
                let _ = j;
                if let Some(ci) = cons.component(c as usize) {
                    for &cc in cons.component_cols(ci) {
                        let fixed = !self.fixed.is_empty() && self.fixed[r * k + cc];
                        if !cols.contains(&(cc as u32)) && !fixed {
                            row[cc] = UNSET;
                        }
                    }
                }
            }
            if !cons.complete(&mut row, Some(&cur), rng, 10_000) {
                self.rowbuf = row;
                return;
            }
        }
        self.changes.clear();
        let mut d = 0i64;
        for c in 0..k {
            if row[c] != cur[c] {
                self.changes.push((c, cur[c]));
                d += self.set_cell(r, c, row[c]);
            }
        }
        if !(d <= 0 || rng.unit() < libm_exp(-(d as f64) / temp)) {
            for i in (0..self.changes.len()).rev() {
                let (c, x) = self.changes[i];
                self.set_cell(r, c, x);
            }
        }
        self.rowbuf = row;
    }
}

/// `exp` for no_std builds (std uses the intrinsic).
#[inline]
pub(crate) fn libm_exp(x: f64) -> f64 {
    #[cfg(feature = "std")]
    {
        x.exp()
    }
    #[cfg(not(feature = "std"))]
    {
        // exp(x) = 2^(x / ln 2); split into integer and fractional parts.
        if x < -700.0 {
            return 0.0;
        }
        let y = x * core::f64::consts::LOG2_E;
        let n = {
            let t = y as i64 as f64;
            if t > y { t - 1.0 } else { t }
        };
        let f = (y - n) * core::f64::consts::LN_2;
        // Taylor series for e^f, f in [0, ln 2)
        let mut term = 1.0;
        let mut sum = 1.0;
        for i in 1..20 {
            term *= f / i as f64;
            sum += term;
        }
        sum * f64::from_bits(((n as i64 + 1023) as u64) << 52)
    }
}

/// Repeatedly deletes the weakest row and re-anneals, keeping the smallest
/// complete array seen. The reducer can be resumed: [`Reducer::run`] may be
/// called again with a fresh budget and continues where it stopped.
pub struct Reducer<'a> {
    /// The state being searched.
    pub state: State<'a>,
    /// Best complete array.
    pub best: Array,
    /// Annealing knobs.
    pub params: Params,
    patience: u64,
    base_patience: u64,
    excluded: Vec<bool>,
    seeded_cells: Vec<(usize, usize)>,
    /// Temperature for the next repair attempt.
    temp: f64,
    /// Failed attempts since the last success (slows the schedule down).
    level: u32,
}

impl<'a> Reducer<'a> {
    /// `state` must be complete (no uncovered tuple).
    pub fn new(state: State<'a>, params: Params, patience: u64) -> Self {
        let best = state.to_array();
        let excluded = state.cnt.iter().map(|&c| c >= EXCLUDED).collect();
        let mut seeded_cells = Vec::new();
        if !state.fixed.is_empty() {
            for r in 0..state.pinned_rows {
                for c in 0..state.k {
                    if state.fixed[r * state.k + c] {
                        seeded_cells.push((r, c));
                    }
                }
            }
        }
        let temp = params.t0;
        Reducer { state, best, params, patience, base_patience: patience, excluded, seeded_cells, temp, level: 0 }
    }

    /// Replaces the search state with `a` (complete), e.g. a better array
    /// found by another worker.
    pub fn adopt(&mut self, a: &Array) {
        let moves = self.state.moves;
        let pinned = self.state.pinned_rows;
        let mut fresh = State::new(self.state.sp, self.state.cons, a, &self.excluded);
        fresh.moves = moves;
        if pinned > 0 {
            fresh.pin(pinned, &self.seeded_cells);
        }
        self.state = fresh;
        if a.rows() < self.best.rows() {
            self.best = a.clone();
        }
        self.patience = self.base_patience;
        self.temp = self.params.t0;
        self.level = 0;
    }

    /// Runs for at most `max_moves` moves (or until `stop` fires or
    /// `min_rows` is reached). After a solved level the weakest row is
    /// deleted; an attempt that stalls restarts from the best array with
    /// doubled patience (up to 64x).
    pub fn run(&mut self, rng: &mut Rng, max_moves: u64, min_rows: usize, stop: &mut dyn Stop, on_improve: &mut dyn FnMut(&Array)) {
        let start = self.state.moves;
        loop {
            let used = self.state.moves - start;
            if used >= max_moves {
                return;
            }
            if self.state.uncovered() == 0 {
                if self.state.rows() < self.best.rows() {
                    self.best = self.state.to_array();
                    on_improve(&self.best);
                    self.patience = self.base_patience;
                    self.level = 0;
                }
                if self.best.rows() <= min_rows || self.state.rows() <= self.state.pinned_rows {
                    return;
                }
                let r = self.state.weakest_row(rng);
                self.state.delete_row(r);
                self.temp = self.params.t0;
            }
            // Each failed attempt halves the cooling rate (slower schedule).
            let mut p = self.params.clone();
            p.cooling = 1.0 - (1.0 - p.cooling) / (1u64 << self.level.min(8)) as f64;
            let out = self.state.anneal_from(&p, self.temp, rng, max_moves - used, self.patience, stop);
            self.temp = self.state.temp;
            match out {
                Outcome::Solved | Outcome::Budget => {}
                Outcome::Stopped => return,
                Outcome::Stalled => {
                    let best = self.best.clone();
                    let pat = (self.patience * 2).min(self.base_patience * 64);
                    let level = self.level + 1;
                    self.adopt(&best);
                    self.patience = pat;
                    self.level = level;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::verify_uniform;

    fn random_array(levels: &[u16], n: usize, rng: &mut Rng) -> Array {
        let mut a = Array::new(levels.to_vec());
        for _ in 0..n {
            let row: Vec<Sym> = levels.iter().map(|&v| rng.below(v as usize) as Sym).collect();
            a.push_row(&row);
        }
        a
    }

    #[test]
    fn anneal_finds_ca_15_2_13_3() {
        let levels = vec![3u16; 13];
        let sp = Space::uniform(&levels, 2).unwrap();
        let mut rng = Rng::new(3);
        let a = random_array(&levels, 15, &mut rng);
        let mut st = State::new(&sp, None, &a, &[]);
        let ok = st.anneal(&Params::default(), &mut rng, 50_000_000, 50_000_000, &mut NoStop);
        assert_eq!(ok, Outcome::Solved, "uncovered left: {}", st.uncovered());
        let out = st.to_array();
        assert_eq!(out.rows(), 15);
        assert!(verify_uniform(&out, 2).ok());
    }

    #[test]
    fn reducer_shrinks() {
        let levels = vec![2u16; 10];
        let sp = Space::uniform(&levels, 3).unwrap();
        let mut rng = Rng::new(9);
        // start from a full factorial-ish random big array that is complete
        let a = random_array(&levels, 60, &mut rng);
        let st = State::new(&sp, None, &a, &[]);
        assert_eq!(st.uncovered(), 0);
        let mut red = Reducer::new(st, Params::default(), 200_000);
        red.run(&mut rng, 20_000_000, 12, &mut NoStop, &mut |_| {});
        assert!(red.best.rows() <= 13, "got {}", red.best.rows());
        assert!(verify_uniform(&red.best, 3).ok());
    }
}
