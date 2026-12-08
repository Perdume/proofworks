//! Symbol-cyclic covering arrays from difference covering arrays.
//!
//! Let `D` be an `M x k` array over `Z_v` such that for every `t` columns
//! `c_0 < c_1 < .. < c_{t-1}` the difference vectors
//! `(D[r][c_1] - D[r][c_0], .., D[r][c_{t-1}] - D[r][c_0])` over the rows `r`
//! cover all of `Z_v^{t-1}`. Then the `vM` rows `D + a` (`a in Z_v`, added to
//! every entry) form a CA(vM; t, k, v): the tuple `(x_0, .., x_{t-1})` appears
//! in block `a = x_0 - D[r][c_0]` at the row `r` whose differences are
//! `(x_1 - x_0, .., x_{t-1} - x_0)`.
//!
//! The search for `D` is the same annealing scheme as [`crate::anneal`] on a
//! space `v` times smaller, which reaches much smaller arrays for `v >= 3`
//! than searching the full array. Results are re-verified by the caller.

//! Symbol-group covering arrays (difference covering arrays and their
//! affine generalization).
//!
//! Let `G` be a group of permutations of the symbols and `D` an `M x k`
//! array. If for every `t` columns the rows of `D` meet every `G`-orbit of
//! `t`-tuples (except possibly the constant tuples), then the rows `g(D_r)`
//! for `g in G`, plus the `v` constant rows, form a covering array with
//! `|G| M (+ v)` rows. Two groups are supported:
//!
//! * [`Group::Cyclic`]: `Z_v` acting by `x -> x + a`. The orbit of a tuple
//!   is its difference vector `(x_1 - x_0, .., x_{t-1} - x_0)`, so `D` is a
//!   difference covering array and the result has `vM (+ v)` rows.
//! * [`Group::Affine`]: `AGL(1, q)` acting by `x -> a x + b` over `GF(q)`
//!   (`q` a prime power). Orbits are difference vectors up to a nonzero
//!   scalar, so `D` needs `v^(t-1)` / `(q - 1)` times fewer classes; the
//!   result has `q(q-1)M + q` rows (the Chateauneuf-Colbourn-Kreher style
//!   construction used for the best known strength-3 ternary arrays).
//!
//! The search for `D` is an annealing scheme like [`crate::anneal`] on the
//! much smaller orbit space. Results are re-verified by callers.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::Stop;
use crate::array::{Array, Sym};
use crate::gf::Field;
use crate::rng::Rng;
use crate::space::Space;

/// Symbol group used to develop the base array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// `Z_v`, any `v >= 2`.
    Cyclic,
    /// `AGL(1, q)`, `q` a prime power.
    Affine,
}

/// Structure of a symbol-group search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub group: Group,
    /// Add the `v` constant rows (then `D` need not cover constant tuples).
    pub constant_rows: bool,
}

impl Spec {
    /// Group order for `v` symbols.
    pub fn order(&self, v: usize) -> usize {
        match self.group {
            Group::Cyclic => v,
            Group::Affine => v * (v - 1),
        }
    }
    /// Rows of the developed array for an `m`-row base array (before
    /// removing duplicates).
    pub fn rows(&self, v: usize, m: usize) -> usize {
        self.order(v) * m + if self.constant_rows { v } else { 0 }
    }
    /// Short description.
    pub fn name(&self) -> String {
        format!("{}{}", if self.group == Group::Cyclic { "cyclic" } else { "affine" }, if self.constant_rows { "+constant rows" } else { "" })
    }
}

/// Symbol arithmetic and orbit tables.
struct Tables {
    q: usize,
    add: Vec<Sym>,
    sub: Vec<Sym>,
    mul: Vec<Sym>,
    /// Difference-vector index (base `q`, `t - 1` digits) -> orbit class.
    canon: Vec<u32>,
    /// Class -> difference-vector indices in it.
    reps: Vec<Vec<u32>>,
    /// Difference-vector index -> its `t - 1` digits.
    digits: Vec<Sym>,
}

impl Tables {
    fn new(group: Group, v: usize, t: usize) -> Option<Tables> {
        let q = v;
        let (add, sub, mul) = match group {
            Group::Cyclic => {
                let add = (0..q * q).map(|i| ((i / q + i % q) % q) as Sym).collect();
                let sub = (0..q * q).map(|i| ((i / q + q - i % q) % q) as Sym).collect();
                (add, sub, Vec::new())
            }
            Group::Affine => {
                let f = Field::new(q)?;
                let add = (0..q * q).map(|i| f.add(i / q, i % q) as Sym).collect();
                let sub = (0..q * q).map(|i| f.sub(i / q, i % q) as Sym).collect();
                let mul = (0..q * q).map(|i| f.mul(i / q, i % q) as Sym).collect();
                (add, sub, mul)
            }
        };
        let w = t - 1;
        let n = q.checked_pow(w as u32)?;
        let mut digits = vec![0 as Sym; n * w];
        for x in 0..n {
            let mut y = x;
            for j in (0..w).rev() {
                digits[x * w + j] = (y % q) as Sym;
                y /= q;
            }
        }
        let mut canon = vec![u32::MAX; n];
        let mut reps: Vec<Vec<u32>> = Vec::new();
        for x in 0..n {
            let d = &digits[x * w..(x + 1) * w];
            let key = match group {
                Group::Cyclic => x,
                Group::Affine => match d.iter().position(|&e| e != 0) {
                    None => 0,
                    Some(j) => {
                        let dj = d[j] as usize;
                        let inv = (1..q).find(|&a| mul[a * q + dj] == 1)?;
                        d.iter().fold(0usize, |acc, &e| acc * q + mul[inv * q + e as usize] as usize)
                    }
                },
            };
            if canon[key] == u32::MAX {
                canon[key] = reps.len() as u32;
                reps.push(Vec::new());
            }
            let c = canon[key];
            canon[x] = c;
            reps[c as usize].push(x as u32);
        }
        Some(Tables { q, add, sub, mul, canon, reps, digits })
    }
}

/// Fixed-size annealing state for a base array.
pub struct DiffState {
    sp: Space,
    tab: Tables,
    spec: Spec,
    v: usize,
    t: usize,
    k: usize,
    n: usize,
    cells: Vec<Sym>,
    classes: usize,
    cnt: Vec<u32>,
    unc: Vec<u32>,
    pos: Vec<u32>,
    pub moves: u64,
    scratch: Vec<Sym>,
}

const NOPOS: u32 = u32::MAX;

impl DiffState {
    /// Random `n x k` base array over `v` symbols for strength `t >= 2`.
    pub fn random(t: usize, k: usize, v: u16, n: usize, spec: Spec, rng: &mut Rng) -> Option<DiffState> {
        if t < 2 || k < t || v < 2 {
            return None;
        }
        let sp = Space::uniform(&vec![v; k], t).ok()?;
        let v = v as usize;
        let tab = Tables::new(spec.group, v, t)?;
        let classes = tab.reps.len();
        let total = sp.num_sets().checked_mul(classes)?;
        if total > 200_000_000 {
            return None;
        }
        let mut st = DiffState {
            sp,
            tab,
            spec,
            v,
            t,
            k,
            n: 0,
            cells: Vec::new(),
            classes,
            cnt: vec![0; total],
            unc: (0..total as u32).collect(),
            pos: (0..total as u32).collect(),
            moves: 0,
            scratch: vec![0; k],
        };
        if spec.constant_rows {
            // Class of the zero difference vector (always class 0).
            for s in 0..st.sp.num_sets() {
                let g = (s * classes) as u32;
                st.inc(g);
                st.cnt[g as usize] = 1 << 30;
            }
        }
        let mut row = vec![0 as Sym; k];
        for _ in 0..n {
            for x in row.iter_mut() {
                *x = rng.below(v) as Sym;
            }
            st.push_row(&row);
        }
        Some(st)
    }

    #[inline]
    fn class_of(&self, s: usize, row: &[Sym]) -> u32 {
        let cols = self.sp.set_cols(s);
        let q = self.tab.q;
        let base = row[cols[0] as usize] as usize;
        let mut x = 0usize;
        for &c in &cols[1..] {
            x = x * q + self.tab.sub[row[c as usize] as usize * q + base] as usize;
        }
        (s * self.classes) as u32 + self.tab.canon[x]
    }
    #[inline]
    fn inc(&mut self, g: u32) {
        self.cnt[g as usize] += 1;
        if self.cnt[g as usize] == 1 {
            let p = self.pos[g as usize] as usize;
            let last = self.unc.pop().unwrap();
            if p < self.unc.len() {
                self.unc[p] = last;
                self.pos[last as usize] = p as u32;
            }
            self.pos[g as usize] = NOPOS;
        }
    }
    #[inline]
    fn dec(&mut self, g: u32) {
        self.cnt[g as usize] -= 1;
        if self.cnt[g as usize] == 0 {
            self.pos[g as usize] = self.unc.len() as u32;
            self.unc.push(g);
        }
    }

    fn push_row(&mut self, row: &[Sym]) {
        self.cells.extend_from_slice(row);
        self.n += 1;
        for s in 0..self.sp.num_sets() {
            let g = self.class_of(s, row);
            self.inc(g);
        }
    }

    /// Deletes row `r` (the last row takes its place).
    pub fn delete_row(&mut self, r: usize) {
        let k = self.k;
        let row: Vec<Sym> = self.cells[r * k..(r + 1) * k].to_vec();
        for s in 0..self.sp.num_sets() {
            let g = self.class_of(s, &row);
            self.dec(g);
        }
        let last = self.n - 1;
        if r != last {
            for c in 0..k {
                self.cells[r * k + c] = self.cells[last * k + c];
            }
        }
        self.cells.truncate(last * k);
        self.n -= 1;
    }

    /// Row whose removal uncovers the fewest classes.
    pub fn weakest_row(&self, rng: &mut Rng) -> usize {
        let k = self.k;
        let mut best = usize::MAX;
        let mut who = Vec::new();
        for r in 0..self.n {
            let row = &self.cells[r * k..(r + 1) * k];
            let mut u = 0;
            for s in 0..self.sp.num_sets() {
                if self.cnt[self.class_of(s, row) as usize] == 1 {
                    u += 1;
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
        who[rng.below(who.len())]
    }

    /// Uncovered classes.
    pub fn uncovered(&self) -> usize {
        self.unc.len()
    }
    /// Rows.
    pub fn rows(&self) -> usize {
        self.n
    }

    fn delta(&mut self, r: usize, c: usize, x: Sym) -> i64 {
        let k = self.k;
        self.scratch.copy_from_slice(&self.cells[r * k..(r + 1) * k]);
        let mut d = 0i64;
        for inc in self.sp.incidence(c) {
            let g = self.class_of(inc.set as usize, &self.scratch);
            d += (self.cnt[g as usize] == 1) as i64;
        }
        let old = self.scratch[c];
        self.scratch[c] = x;
        for inc in self.sp.incidence(c) {
            let g = self.class_of(inc.set as usize, &self.scratch);
            d -= (self.cnt[g as usize] == 0) as i64;
        }
        self.scratch[c] = old;
        d
    }

    fn set(&mut self, r: usize, c: usize, x: Sym) {
        let k = self.k;
        let mut row: Vec<Sym> = self.cells[r * k..(r + 1) * k].to_vec();
        let incs: Vec<u32> = self.sp.incidence(c).iter().map(|i| i.set).collect();
        for &s in &incs {
            let g = self.class_of(s as usize, &row);
            self.dec(g);
        }
        row[c] = x;
        for &s in &incs {
            let g = self.class_of(s as usize, &row);
            self.inc(g);
        }
        self.cells[r * k + c] = x;
    }

    /// Anneals until complete, `max_moves` spent, `stop` fires, or no
    /// progress for `patience` moves. Returns true when complete.
    pub fn anneal(&mut self, rng: &mut Rng, max_moves: u64, patience: u64, cooling: f64, stop: &mut dyn Stop) -> bool {
        let mut temp = 1.0f64;
        let start = self.moves;
        let mut best = self.unc.len();
        let mut last = self.moves;
        let (k, t, q) = (self.k, self.t, self.tab.q);
        let w = t - 1;
        let mut cand: Vec<(usize, u32)> = Vec::new();
        let mut cols: Vec<usize> = vec![0; t];
        while !self.unc.is_empty() {
            if self.moves - start >= max_moves {
                return false;
            }
            if self.moves % 2048 == 0 {
                temp = (temp * cooling).max(0.05);
                if stop.expired() || self.moves - last > patience {
                    return false;
                }
            }
            self.moves += 1;
            let g = self.unc[rng.below(self.unc.len())] as usize;
            let s = g / self.classes;
            let cls = g % self.classes;
            for (dst, &c) in cols.iter_mut().zip(self.sp.set_cols(s)) {
                *dst = c as usize;
            }
            // (row, representative) pairs needing the fewest changes, keeping column c_0.
            let mut bestm = usize::MAX;
            cand.clear();
            for r in 0..self.n {
                let row = &self.cells[r * k..(r + 1) * k];
                let b = row[cols[0]] as usize;
                for &x in &self.tab.reps[cls] {
                    let d = &self.tab.digits[x as usize * w..(x as usize + 1) * w];
                    let m = (1..t).filter(|&j| row[cols[j]] != self.tab.add[b * q + d[j - 1] as usize]).count();
                    if m < bestm {
                        bestm = m;
                        cand.clear();
                    }
                    if m == bestm {
                        cand.push((r, x));
                    }
                }
            }
            if bestm == 0 {
                continue; // cannot happen for an uncovered class
            }
            let mut choice: Option<(usize, usize, Sym, i64)> = None;
            for _ in 0..cand.len().min(4) {
                let (r, x) = cand[rng.below(cand.len())];
                let b = self.cells[r * k + cols[0]] as usize;
                let d = &self.tab.digits[x as usize * w..(x as usize + 1) * w];
                let mut mis = [0usize; 16];
                let mut nm = 0;
                for j in 1..t {
                    if self.cells[r * k + cols[j]] != self.tab.add[b * q + d[j - 1] as usize] {
                        mis[nm] = j;
                        nm += 1;
                    }
                }
                let j = mis[rng.below(nm)];
                let nx = self.tab.add[b * q + d[j - 1] as usize];
                let dl = self.delta(r, cols[j], nx);
                if choice.is_none_or(|c| dl < c.3 || (dl == c.3 && rng.below(2) == 0)) {
                    choice = Some((r, cols[j], nx, dl));
                }
            }
            let Some((r, c, nx, d)) = choice else { continue };
            if d <= 0 || rng.unit() < crate::anneal::libm_exp(-(d as f64) / temp) {
                self.set(r, c, nx);
            }
            if self.unc.len() < best {
                best = self.unc.len();
                last = self.moves;
            }
        }
        true
    }

    /// The base array.
    pub fn to_array(&self) -> Array {
        let mut a = Array::uniform(self.k, self.v as u16);
        for r in 0..self.n {
            a.push_row(&self.cells[r * self.k..(r + 1) * self.k]);
        }
        a
    }

    /// The developed covering array.
    pub fn develop(&self) -> Option<Array> {
        develop(&self.to_array(), self.spec)
    }
}

/// Develops a base array `D` under the symbol group of `spec` (duplicate
/// rows removed). Returns `None` if the group does not exist for `v`.
pub fn develop(d: &Array, spec: Spec) -> Option<Array> {
    let v = d.uniform_level()? as usize;
    let tab = Tables::new(spec.group, v, 2)?;
    let k = d.cols();
    let mut out = Array::uniform(k, v as u16);
    let mut seen: BTreeSet<Vec<Sym>> = BTreeSet::new();
    let mut emit = |row: Vec<Sym>, out: &mut Array| {
        if !seen.contains(&row) {
            out.push_row(&row);
            seen.insert(row);
        }
    };
    let maps: Vec<(usize, usize)> = match spec.group {
        Group::Cyclic => (0..v).map(|b| (1, b)).collect(),
        Group::Affine => (1..v).flat_map(|a| (0..v).map(move |b| (a, b))).collect(),
    };
    for &(a, b) in &maps {
        for r in 0..d.rows() {
            let row: Vec<Sym> = (0..k)
                .map(|c| {
                    let x = d.get(r, c) as usize;
                    let ax = if spec.group == Group::Cyclic { x } else { tab.mul[a * v + x] as usize };
                    tab.add[ax * v + b]
                })
                .collect();
            emit(row, &mut out);
        }
    }
    if spec.constant_rows {
        for a in 0..v {
            emit(vec![a as Sym; k], &mut out);
        }
    }
    Some(out)
}

/// Searches for a small base array with `k` columns and returns the
/// developed CA(N; t, k, v). Starts from `start_rows` random base rows and
/// deletes rows while annealing succeeds, within `max_moves`, stopping at
/// `min_base_rows` base rows.
#[allow(clippy::too_many_arguments)]
pub fn search(
    t: usize,
    k: usize,
    v: u16,
    spec: Spec,
    start_rows: usize,
    min_base_rows: usize,
    max_moves: u64,
    patience: u64,
    rng: &mut Rng,
    stop: &mut dyn Stop,
) -> Option<Array> {
    if k < t {
        return None;
    }
    let mut st = DiffState::random(t, k, v, start_rows, spec, rng)?;
    let lb = (st.classes - spec.constant_rows as usize).max(min_base_rows);
    let mut best: Option<Array> = None;
    let mut spent = 0u64;
    let mut pat = patience;
    let mut cooling = 0.995;
    loop {
        let before = st.moves;
        let ok = st.anneal(rng, max_moves.saturating_sub(spent), pat, cooling, stop);
        spent += st.moves - before;
        if ok {
            best = Some(st.to_array());
            pat = patience;
            cooling = 0.995;
            if st.rows() <= lb.max(1) {
                break;
            }
            let r = st.weakest_row(rng);
            st.delete_row(r);
        } else {
            if spent >= max_moves || stop.expired() {
                break;
            }
            // Retry this size from the best array minus a random row, slower.
            if let Some(b) = &best {
                let mut fresh = DiffState::random(t, k, v, 0, spec, rng)?;
                for r in 0..b.rows() {
                    fresh.push_row(b.row(r));
                }
                fresh.moves = st.moves;
                let r = rng.below(fresh.rows());
                fresh.delete_row(r);
                st = fresh;
                cooling = 1.0 - (1.0 - cooling) / 2.0;
                pat = (pat * 2).min(patience * 32);
            } else {
                // Too few rows to start with: grow.
                let row: Vec<Sym> = (0..k).map(|_| rng.below(v as usize) as Sym).collect();
                st.push_row(&row);
            }
        }
    }
    best.and_then(|d| develop(&d, spec))
}

/// The structures worth trying for `v` symbols, most promising first.
pub fn specs(v: u16) -> Vec<Spec> {
    let mut out = Vec::new();
    if v >= 3 && Field::new(v as usize).is_some() {
        out.push(Spec { group: Group::Affine, constant_rows: true });
    }
    out.push(Spec { group: Group::Cyclic, constant_rows: true });
    out.push(Spec { group: Group::Cyclic, constant_rows: false });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::verify::verify_uniform;

    #[test]
    fn affine_orbits() {
        // AGL(1,3) on triples: 4 non-constant orbits + the constant one.
        assert_eq!(Tables::new(Group::Affine, 3, 3).unwrap().reps.len(), 5);
        assert_eq!(Tables::new(Group::Affine, 4, 3).unwrap().reps.len(), 6);
        assert_eq!(Tables::new(Group::Cyclic, 3, 3).unwrap().reps.len(), 9);
    }

    #[test]
    fn developed_arrays_cover() {
        let mut rng = Rng::new(5);
        for spec in specs(3) {
            let target = (45 - spec.rows(3, 0)) / spec.order(3);
            let ca = search(3, 8, 3, spec, 12, target, 3_000_000, 300_000, &mut rng, &mut NoStop).unwrap();
            assert!(verify_uniform(&ca, 3).ok(), "{:?}", spec);
            assert!(ca.rows() <= 45, "{:?} {}", spec, ca.rows());
        }
        let spec = Spec { group: Group::Affine, constant_rows: true };
        let ca = search(3, 6, 4, spec, 8, 8, 3_000_000, 300_000, &mut rng, &mut NoStop).unwrap();
        assert!(verify_uniform(&ca, 3).ok());
        assert!(ca.rows() <= 100, "{}", ca.rows());
    }
}
