//! End-to-end generation: interaction space + constraints + seeds ->
//! starting array (greedy or algebraic) -> annealing row reduction.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::anneal::{Params, Reducer, State, Stop};
use crate::array::{Array, Sym};
use crate::constraint::{Constraints, Feasibility, Formula, UNSET};
use crate::coset;
use crate::cyclic::{self, Spec};
use crate::greedy::greedy;
use crate::rng::Rng;
use crate::seeds::Constructor;
use crate::space::{Space, for_each_combination};
use crate::verify::verify_uniform;

/// What to cover.
#[derive(Clone, Debug, Default)]
pub struct Problem {
    /// Alphabet size of each column (parameter).
    pub levels: Vec<u16>,
    /// Default strength applied to all columns.
    pub strength: usize,
    /// Extra interactions: `(columns, strength)` (PICT sub-models).
    pub submodels: Vec<(Vec<usize>, usize)>,
    /// Row constraints.
    pub constraints: Vec<Formula>,
    /// Rows that must appear (partial rows: `UNSET` cells are free).
    pub seeds: Vec<Vec<Sym>>,
}

/// How hard to try.
#[derive(Clone, Debug)]
pub struct Options {
    /// Random seed; identical inputs and seed give identical output.
    pub seed: u64,
    /// Total annealing move budget (deterministic stop).
    pub max_moves: u64,
    /// Moves without progress before an attempt restarts from the best array.
    pub patience: u64,
    /// Candidate rows per greedy step.
    pub greedy_candidates: usize,
    /// Use algebraic constructions when the instance allows it.
    pub constructions: bool,
    /// Annealing knobs.
    pub params: Params,
    /// Move budget for the symbol-group search ([`crate::cyclic`]) on
    /// uniform-strength, unconstrained problems (0 disables it).
    pub structured_moves: u64,
    /// Work budget of each coset-union job ([`crate::coset::run_job`]) on
    /// uniform-strength, unconstrained problems with a prime number of
    /// symbols (0 disables the coset-union stage).
    pub coset_work: u64,
    /// Work budget of each covering-perfect-hash-family search
    /// ([`crate::cphf::construct`]) on uniform-strength, unconstrained
    /// problems of strength 3 or more with a prime-power number of symbols
    /// (0 disables the stage).
    pub cphf_work: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            seed: 1,
            max_moves: 20_000_000,
            patience: 2_000_000,
            greedy_candidates: 4,
            constructions: true,
            params: Params::default(),
            structured_moves: 4_000_000,
            coset_work: 1_000_000_000,
            cphf_work: 30_000_000,
        }
    }
}

/// Generation failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The interaction space is too large for 32-bit tuple indices.
    TooLarge,
    /// No row satisfies the constraints.
    Unsatisfiable,
    /// A seed row violates the constraints.
    BadSeed(usize),
    /// Malformed problem.
    Invalid(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::TooLarge => f.write_str("interaction space too large"),
            Error::Unsatisfiable => f.write_str("no row satisfies the constraints"),
            Error::BadSeed(i) => write!(f, "seed row {} cannot be completed under the constraints", i + 1),
            Error::Invalid(s) => f.write_str(s),
        }
    }
}

/// Generation result.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The covering array (rows are test cases).
    pub array: Array,
    /// Rows of the starting array.
    pub start_rows: usize,
    /// Where the starting array came from.
    pub start_how: String,
    /// Annealing moves spent.
    pub moves: u64,
    /// A lower bound on the number of rows (largest required set).
    pub lower_bound: usize,
    /// Tuples that must be covered.
    pub required: usize,
    /// Tuples excluded by constraints.
    pub excluded: usize,
}

/// Prepared instance: interaction space, constraints, exclusion mask.
pub struct Prepared {
    pub space: Space,
    pub cons: Constraints,
    pub excluded: Vec<bool>,
    pub lower_bound: usize,
    pub uniform_t: Option<usize>,
}

impl Problem {
    /// Uniform instance CA(t, k, v) with no constraints.
    pub fn uniform(t: usize, k: usize, v: u16) -> Problem {
        Problem { levels: vec![v; k], strength: t, ..Default::default() }
    }

    /// Builds the interaction space and the exclusion mask.
    pub fn prepare(&self) -> Result<Prepared, Error> {
        let k = self.levels.len();
        if k == 0 {
            return Err(Error::Invalid("no parameters".into()));
        }
        if self.levels.contains(&0) {
            return Err(Error::Invalid("a parameter has no values".into()));
        }
        let t = self.strength.clamp(1, k);
        let space = if self.submodels.is_empty() {
            Space::uniform(&self.levels, t).map_err(|_| Error::TooLarge)?
        } else {
            let mut sets: Vec<Vec<usize>> = Vec::new();
            for_each_combination(k, t, |s| sets.push(s.to_vec()));
            for (cols, st) in &self.submodels {
                if cols.iter().any(|&c| c >= k) {
                    return Err(Error::Invalid("sub-model column out of range".into()));
                }
                let st = (*st).clamp(1, cols.len());
                for_each_combination(cols.len(), st, |s| sets.push(s.iter().map(|&i| cols[i]).collect()));
                if sets.len() > 50_000_000 {
                    return Err(Error::TooLarge);
                }
            }
            Space::from_sets(&self.levels, &sets).map_err(|_| Error::TooLarge)?
        };
        let cons = Constraints::new(&self.levels, self.constraints.clone());
        let mut excluded = Vec::new();
        if !cons.is_empty() {
            let mut fz = Feasibility::new(&cons);
            if !fz.extendable(&[]) {
                return Err(Error::Unsatisfiable);
            }
            excluded = vec![false; space.total()];
            let mut buf = Vec::new();
            let mut assign = Vec::new();
            for s in 0..space.num_sets() {
                let cols = space.set_cols(s);
                if !cols.iter().any(|&c| cons.involves(c as usize)) {
                    continue;
                }
                let off = space.offset(s);
                for g in off..off + space.set_size(s) {
                    space.decode(g, &mut buf);
                    assign.clear();
                    assign.extend(cols.iter().zip(&buf).map(|(&c, &x)| (c as usize, x)));
                    if !fz.extendable(&assign) {
                        excluded[g as usize] = true;
                    }
                }
            }
        }
        let mut lower_bound = 0;
        for s in 0..space.num_sets() {
            let off = space.offset(s) as usize;
            let size = space.set_size(s) as usize;
            let req = if excluded.is_empty() { size } else { excluded[off..off + size].iter().filter(|&&e| !e).count() };
            lower_bound = lower_bound.max(req);
        }
        let uniform_t = (self.submodels.is_empty()).then_some(t);
        Ok(Prepared { space, cons, excluded, lower_bound, uniform_t })
    }
}

impl Prepared {
    /// Number of excluded tuples.
    pub fn excluded_count(&self) -> usize {
        self.excluded.iter().filter(|&&e| e).count()
    }

    /// The smallest starting array: greedy, an algebraic construction, or a
    /// symbol-group search result (both fused to the column alphabets; only
    /// when there are no constraints or seeds and the strength is uniform).
    pub fn start(&self, p: &Problem, o: &Options, rng: &mut Rng, stop: &mut dyn Stop) -> Result<(Array, String), Error> {
        let (mut best, how) = self.start_basic(p, o, rng)?;
        let mut how = how;
        if let Some((a, h)) = self.cphf_start(p, o, best.rows(), stop) {
            best = a;
            how = h;
        }
        if let Some((t, k, v)) = self.coset_target(p, o) {
            let known = best.rows();
            let jobs = coset::portfolio(t, k, v, known);
            let mut crng = coset_rng(o.seed);
            for (j, job) in jobs.into_iter().enumerate() {
                let mut r = crng.fork(j as u64);
                if let Some((a, h)) = self.coset_job(p, t, k, v, job, known, o.coset_work, &mut r, stop) {
                    if a.rows() < best.rows() {
                        best = a;
                        how = h;
                    }
                }
            }
        }
        if let Some((t, k, v)) = self.structured_target(p, o) {
            let specs = cyclic::specs(v, t, k);
            let budget = o.structured_moves / specs.len() as u64;
            for spec in specs {
                if let Some((a, h)) = self.structured(p, t, k, v, spec, best.rows(), budget, o.patience / 4, rng, stop) {
                    if a.rows() < best.rows() {
                        best = a;
                        how = h;
                    }
                }
            }
        }
        Ok((best, how))
    }

    /// A covering-perfect-hash-family array smaller than `known_rows` (see
    /// [`crate::cphf::construct`]), verified and fused to the column
    /// alphabets: uniform strength 3 or more, no constraints or seed rows,
    /// a prime-power number of symbols. Its random stream is its own, so the
    /// stage leaves the others unchanged.
    pub fn cphf_start(&self, p: &Problem, o: &Options, known_rows: usize, stop: &mut dyn Stop) -> Option<(Array, String)> {
        let t = self.uniform_t?;
        if !o.constructions || o.cphf_work == 0 || !self.cons.is_empty() || !p.seeds.is_empty() || t < 3 {
            return None;
        }
        let v = *p.levels.iter().max()? as usize;
        let mut rng = Rng::new(o.seed ^ 0xC9F7_AB1E_5EED);
        let (a, _, how) = crate::cphf::construct(t, p.levels.len(), v, known_rows, o.cphf_work, &mut rng, stop)?;
        if !verify_uniform(&a, t).ok() || a.rows() >= known_rows {
            return None;
        }
        Some((a.fuse(&p.levels), how))
    }

    /// `(t, k, v_max)` when the coset-union stage applies: uniform strength
    /// 3 or more (at strength 2 the reducer alone does as well, and the stage
    /// would cost seconds on every pairwise model), no constraints or seed
    /// rows, and a prime number of symbols.
    pub fn coset_target(&self, p: &Problem, o: &Options) -> Option<(usize, usize, u16)> {
        let t = self.uniform_t?;
        if !o.constructions || o.coset_work == 0 || !self.cons.is_empty() || !p.seeds.is_empty() || t < 3 {
            return None;
        }
        let v = *p.levels.iter().max()?;
        let prime = crate::gf::prime_power(v as usize).is_some_and(|(_, e)| e == 1);
        (prime && p.levels.len() > t).then_some((t, p.levels.len(), v))
    }

    /// One coset-union job (see [`coset::run_job`]) below `known_rows`. The
    /// result is verified and fused to the column alphabets.
    #[allow(clippy::too_many_arguments)]
    pub fn coset_job(
        &self,
        p: &Problem,
        t: usize,
        k: usize,
        v: u16,
        job: coset::Job,
        known_rows: usize,
        work: u64,
        rng: &mut Rng,
        stop: &mut dyn Stop,
    ) -> Option<(Array, String)> {
        let a = coset::run_job(t, k, v, job, known_rows, self.lower_bound, work, rng, stop)?;
        if !verify_uniform(&a, t).ok() {
            return None;
        }
        let m = a.rows() / (v as usize).pow(job.d as u32);
        let a = a.fuse(&p.levels);
        let rows = a.rows();
        Some((a, format!("coset union ({m} cosets of a balanced {}-dim. code, {} zero columns, {rows} rows)", job.d, job.zeros)))
    }

    /// `(t, k, v_max)` when the symbol-group search applies.
    pub fn structured_target(&self, p: &Problem, o: &Options) -> Option<(usize, usize, u16)> {
        let t = self.uniform_t?;
        if !o.constructions || o.structured_moves == 0 || !self.cons.is_empty() || !p.seeds.is_empty() || t < 3 {
            return None;
        }
        let v = *p.levels.iter().max()?;
        (v >= 2 && p.levels.len() > t).then_some((t, p.levels.len(), v))
    }

    /// One symbol-group search sized from a known array of `known_rows` rows.
    /// The result is verified and fused to the column alphabets.
    #[allow(clippy::too_many_arguments)]
    pub fn structured(
        &self,
        p: &Problem,
        t: usize,
        k: usize,
        v: u16,
        spec: Spec,
        known_rows: usize,
        budget: u64,
        patience: u64,
        rng: &mut Rng,
        stop: &mut dyn Stop,
    ) -> Option<(Array, String)> {
        let mult = spec.multiplier(v as usize, k);
        let fixed = if spec.constant_rows { v as usize } else { 0 };
        let m0 = (known_rows.saturating_sub(fixed)).div_ceil(mult) + 1;
        let start = if spec.cyclic_cols { m0 } else { m0.max(t) };
        let a = cyclic::search(t, k, v, spec, start, 0, budget, patience.max(50_000), rng, stop)?;
        if !verify_uniform(&a, t).ok() {
            return None;
        }
        let a = a.fuse(&p.levels);
        let rows = a.rows();
        Some((a, format!("symbol-group search ({}, {} rows)", spec.name(), rows)))
    }

    /// Greedy or algebraic start (no search).
    pub fn start_basic(&self, p: &Problem, o: &Options, rng: &mut Rng) -> Result<(Array, String), Error> {
        let cons = (!self.cons.is_empty()).then_some(&self.cons);
        // Seeds: validate.
        let k = p.levels.len();
        let mut seeds = Vec::new();
        for (i, s) in p.seeds.iter().enumerate() {
            if s.len() != k || s.iter().zip(&p.levels).any(|(&x, &v)| x != UNSET && x >= v) {
                return Err(Error::BadSeed(i));
            }
            seeds.push(s.clone());
        }
        let g = greedy(&self.space, cons, &self.excluded, &seeds, o.greedy_candidates, rng);
        let mut best = match g {
            Some(a) => (a, format!("greedy ({} candidates per row)", o.greedy_candidates)),
            None => {
                // Name the first seed row that cannot be completed on its own
                // (a fresh generator, so successful runs are unaffected).
                if let Some(cs) = cons {
                    let mut probe = Rng::new(o.seed);
                    for (i, s) in seeds.iter().enumerate() {
                        let mut row = s.clone();
                        if !cs.complete(&mut row, None, &mut probe, 100_000) {
                            return Err(Error::BadSeed(i));
                        }
                    }
                }
                return Err(Error::Unsatisfiable);
            }
        };
        if o.constructions && cons.is_none() && seeds.is_empty() {
            if let Some(t) = self.uniform_t {
                let vmax = *p.levels.iter().max().unwrap();
                let mut c = Constructor::new();
                if let Some(b) = c.best(t, k, vmax) {
                    if b.array.rows() < best.0.rows() {
                        let a = b.array.fuse(&p.levels);
                        best = (a, b.how);
                    }
                }
            }
        }
        Ok(best)
    }
}

/// Random stream of the coset-union stage, kept apart from the main stream
/// so that adding or removing coset jobs leaves the other stages unchanged.
pub fn coset_rng(seed: u64) -> Rng {
    Rng::new(seed ^ 0xC05E_7C05_E7C0_5E70)
}

/// Generates a covering array for `p`. Deterministic for a fixed
/// `o.seed` and `o.max_moves` as long as `stop` never fires.
pub fn generate(p: &Problem, o: &Options, stop: &mut dyn Stop) -> Result<Outcome, Error> {
    let prep = p.prepare()?;
    let mut rng = Rng::new(o.seed);
    let (start, how) = prep.start(p, o, &mut rng, stop)?;
    let (array, moves) = reduce(&prep, p, start.clone(), o, &mut rng, stop);
    Ok(Outcome {
        array,
        start_rows: start.rows(),
        start_how: how,
        moves,
        lower_bound: prep.lower_bound,
        required: prep.space.total() - prep.excluded_count(),
        excluded: prep.excluded_count(),
    })
}

/// Runs the row-reduction loop on a complete starting array.
pub fn reduce(prep: &Prepared, p: &Problem, start: Array, o: &Options, rng: &mut Rng, stop: &mut dyn Stop) -> (Array, u64) {
    let cons = (!prep.cons.is_empty()).then_some(&prep.cons);
    let mut st = State::new(&prep.space, cons, &start, &prep.excluded);
    debug_assert_eq!(st.uncovered(), 0);
    if !p.seeds.is_empty() {
        let mut fixed = Vec::new();
        for (r, s) in p.seeds.iter().enumerate() {
            for (c, &x) in s.iter().enumerate() {
                if x != UNSET {
                    fixed.push((r, c));
                }
            }
        }
        st.pin(p.seeds.len(), &fixed);
    }
    let mut red = Reducer::new(st, o.params.clone(), o.patience);
    red.run(rng, o.max_moves, prep.lower_bound, stop, &mut |_| {});
    let moves = red.state.moves;
    (red.best, moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anneal::NoStop;
    use crate::verify::{verify_space, verify_uniform};

    #[test]
    fn uniform_generation_reaches_known_optima() {
        let o = Options { max_moves: 3_000_000, structured_moves: 0, ..Default::default() };
        let out = generate(&Problem::uniform(2, 13, 3), &o, &mut NoStop).unwrap();
        assert!(verify_uniform(&out.array, 2).ok());
        assert_eq!(out.array.rows(), 15, "{}", out.start_how);
        let o = Options { max_moves: 50_000, structured_moves: 0, ..Default::default() };
        let out = generate(&Problem::uniform(3, 20, 2), &o, &mut NoStop).unwrap();
        assert!(verify_uniform(&out.array, 3).ok());
        assert_eq!(out.array.rows(), 18);
    }

    #[test]
    fn constrained_generation_is_valid_and_complete() {
        // 4 params; forbid c0=0 with c1=0, and c2=2 -> c3=1.
        let levels = vec![3u16, 3, 3, 2];
        let f1 = Formula::Not(alloc::boxed::Box::new(Formula::And(vec![
            Formula::Unary { col: 0, allowed: vec![true, false, false] },
            Formula::Unary { col: 1, allowed: vec![true, false, false] },
        ])));
        let f2 = Formula::implies(Formula::Unary { col: 2, allowed: vec![false, false, true] }, Formula::Unary { col: 3, allowed: vec![false, true] });
        let p = Problem { levels, strength: 2, constraints: vec![f1, f2], ..Default::default() };
        let o = Options { max_moves: 2_000_000, ..Default::default() };
        let out = generate(&p, &o, &mut NoStop).unwrap();
        let prep = p.prepare().unwrap();
        for r in 0..out.array.rows() {
            assert!(prep.cons.valid(out.array.row(r)));
        }
        let rep = verify_space(&out.array, &prep.space, |g| !prep.excluded[g as usize]);
        assert!(rep.ok());
        assert_eq!(prep.excluded_count(), 2);
    }
}
