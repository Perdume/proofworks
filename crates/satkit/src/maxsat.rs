//! Weighted partial MaxSAT: satisfy every hard clause and minimize the summed weight of the
//! violated soft clauses.
//!
//! Two algorithms over the same [`Solver`]:
//!
//! - [`Algorithm::Oll`]: core-guided OLL with weight stratification and hardening,
//!   as in RC2. Each unsatisfiable core raises the lower bound and is relaxed through an
//!   incremental [`Totalizer`]; each satisfiable call gives a solution whose cost is an upper
//!   bound. It ends when the two meet.
//! - [`Algorithm::Linear`] (default): linear SAT-UNSAT search, weight class by weight class (heaviest
//!   first): every solution tightens a totalizer bound on the number of violated soft clauses
//!   of the class until the solver answers UNSAT. Exact when the weights are lexicographic
//!   (each outweighs all lighter ones together); otherwise OLL finishes from the best solution.
//!
//! Both are anytime: stopped by the terminate callback or a budget, they return the best
//! solution found so far, the soft clauses it violates, and the proven lower bound. A
//! solution exists whenever the hard clauses are satisfiable, however bad the soft side is
//! (a roster short of staff still gets a roster, with the shortfalls listed).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::cnf::Wcnf;
use crate::encode::Totalizer;
use crate::lit::{Lit, Var};
use crate::solver::{Limits, Solver, Status};

/// Which search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    /// Core-guided OLL with stratification (lower bounds from cores). Best at proving
    /// optimality when cores are small; can sit on one hard core without improving the
    /// first solution.
    Oll,
    /// Linear SAT-UNSAT search by weight class, then OLL when the weights are not
    /// lexicographic (default: steady improvement of the best solution, which is what a
    /// time-limited caller sees).
    Linear,
}

/// Options for [`solve`].
#[derive(Clone, Debug)]
pub struct Options {
    /// Search algorithm.
    pub algorithm: Algorithm,
    /// OLL: consider heavy soft clauses first.
    pub stratify: bool,
    /// OLL: re-solve each core under its own assumptions to shrink it (at most this many
    /// rounds, 1,000 conflicts each).
    pub core_trim_rounds: u32,
    /// Linear: conflict budget of a speculative step (a bound several solutions ahead);
    /// 0 = only single steps. Measured on an understaffed roster, speculation reaches a
    /// fair solution sooner but slows the search afterwards, so it is off by default.
    pub step_conflicts: u64,
    /// A solution to start from (`hint[v]` for variable `v`, as [`MaxSatResult::model`]
    /// gives it; empty for none): the first decision on each variable tries this value. A
    /// hint that satisfies the hard clauses is the first solution found, so the search
    /// only looks for better ones. Large-neighbourhood search re-solving part of a known
    /// solution uses it.
    pub hint: Vec<bool>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            algorithm: Algorithm::Linear,
            stratify: true,
            core_trim_rounds: 3,
            step_conflicts: 0,
            hint: Vec::new(),
        }
    }
}

/// How the search ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The returned solution has the minimum cost.
    Optimum,
    /// A solution was found but the search stopped before proving it optimal.
    Feasible,
    /// The hard clauses alone are unsatisfiable.
    HardUnsat,
    /// Stopped before any solution was found.
    Unknown,
}

/// Result of [`solve`].
#[derive(Clone, Debug)]
pub struct MaxSatResult {
    /// How the search ended.
    pub outcome: Outcome,
    /// Cost of `model` (summed weight of `violated`), when there is a solution.
    pub cost: Option<u64>,
    /// Proven lower bound on the optimum (equal to `cost` at [`Outcome::Optimum`]).
    pub lower_bound: u64,
    /// Best solution: `model[v]` is the value of variable `v` (instance variables only).
    pub model: Vec<bool>,
    /// Soft clauses `model` violates (indices into the instance's soft clauses).
    pub violated: Vec<usize>,
    /// SAT solver calls.
    pub sat_calls: u64,
    /// Cores found (OLL) or bound tightenings (linear).
    pub cores: u64,
    /// Algorithm that produced the answer (linear can fall back to OLL).
    pub algorithm: Algorithm,
}

/// Callback with each better solution: (cost, model).
pub type Improved<'a> = &'a mut dyn FnMut(u64, &[bool]);

/// Callbacks for [`solve`].
#[derive(Default)]
pub struct Hooks<'a> {
    /// Polled during the search; `true` stops it.
    pub terminate: Option<&'a mut dyn FnMut() -> bool>,
    /// Called with each better solution (cost, model).
    pub improved: Option<Improved<'a>>,
}

struct State<'w> {
    w: &'w Wcnf,
    solver: Solver,
    nvars: usize,
    /// Instance variables that occur in a clause; the solver's variables past these are
    /// relaxation and totalizer variables.
    used: usize,
    /// Base cost: soft clauses that are empty.
    base: u64,
    /// Assumption literal (true = soft satisfied) -> weight, for the original soft clauses.
    selectors: BTreeMap<Lit, u64>,
    best_cost: Option<u64>,
    best_model: Vec<bool>,
    sat_calls: u64,
}

impl<'w> State<'w> {
    fn new(w: &'w Wcnf, hint: &[bool]) -> Option<Self> {
        let mut solver = Solver::new();
        let nvars = w.num_vars() as usize;
        let used = w.hard.vars_used().max(w.soft.vars_used()) as usize;
        solver.reserve_vars(used);
        if !w.hard.load_into(&mut solver) {
            return None;
        }
        let mut base = 0u64;
        let mut selectors: BTreeMap<Lit, u64> = BTreeMap::new();
        for (i, c) in w.soft.clauses().enumerate() {
            let wt = w.weights[i];
            if wt == 0 {
                continue;
            }
            let sel = match c.len() {
                0 => {
                    base = base.saturating_add(wt);
                    continue;
                }
                1 => c[0],
                _ => {
                    let r = solver.new_var().pos();
                    let mut cl = c.to_vec();
                    cl.push(!r);
                    solver.add_clause(&cl);
                    if !hint.is_empty() {
                        // On when the hint satisfies the clause, so the hint extends to a
                        // solution of the solver's formula.
                        let on = c.iter().any(|&l| hint.get(l.var().index()).is_some_and(|&b| b == l.is_positive()));
                        solver.set_phase(r.var(), on);
                    }
                    r
                }
            };
            let e = selectors.entry(sel).or_insert(0);
            *e = e.saturating_add(wt);
        }
        if hint.is_empty() {
            for &l in selectors.keys() {
                solver.set_phase(l.var(), l.is_positive());
            }
        } else {
            for (v, &b) in hint.iter().enumerate().take(used) {
                solver.set_phase(Var::new(v as u32), b);
            }
        }
        Some(State { w, solver, nvars, used, base, selectors, best_cost: None, best_model: Vec::new(), sat_calls: 0 })
    }

    fn solve(&mut self, assumptions: &[Lit], limits: Limits, hooks: &mut Hooks<'_>) -> Status {
        self.sat_calls += 1;
        let t = hooks.terminate.as_mut().map(|f| &mut **f as &mut dyn FnMut() -> bool);
        self.solver.solve_limited(assumptions, limits, t)
    }

    /// Record the solver's model if it is better. Returns its cost.
    fn take_model(&mut self, hooks: &mut Hooks<'_>) -> u64 {
        let m = self.solver.model();
        let model: Vec<bool> = (0..self.nvars).map(|v| v < self.used && m[v]).collect();
        let cost = self.w.cost(&model).expect("solver model violates a hard clause");
        if self.best_cost.is_none_or(|b| cost < b) {
            self.best_cost = Some(cost);
            if let Some(f) = hooks.improved.as_mut() {
                f(cost, &model);
            }
            self.best_model = model;
        }
        cost
    }

    fn stopped(&self, hooks: &mut Hooks<'_>) -> bool {
        hooks.terminate.as_mut().is_some_and(|f| f())
    }

    fn finish(self, outcome: Outcome, lower_bound: u64, cores: u64, algorithm: Algorithm) -> MaxSatResult {
        let violated = if self.best_cost.is_some() { self.w.violated(&self.best_model) } else { Vec::new() };
        let lb = match self.best_cost {
            Some(c) => lower_bound.min(c),
            None => lower_bound,
        };
        MaxSatResult {
            outcome,
            cost: self.best_cost,
            lower_bound: if outcome == Outcome::Optimum { self.best_cost.unwrap_or(lb) } else { lb },
            model: self.best_model,
            violated,
            sat_calls: self.sat_calls,
            cores,
            algorithm,
        }
    }
}

fn hard_unsat(algorithm: Algorithm) -> MaxSatResult {
    MaxSatResult {
        outcome: Outcome::HardUnsat,
        cost: None,
        lower_bound: 0,
        model: Vec::new(),
        violated: Vec::new(),
        sat_calls: 1,
        cores: 0,
        algorithm,
    }
}

/// Solve a weighted partial MaxSAT instance.
pub fn solve(w: &Wcnf, opts: &Options, hooks: &mut Hooks<'_>) -> MaxSatResult {
    let Some(mut st) = State::new(w, &opts.hint) else { return hard_unsat(opts.algorithm) };
    match st.solve(&[], Limits::default(), hooks) {
        Status::Unsat => return hard_unsat(opts.algorithm),
        Status::Unknown => {
            let base = st.base;
            return st.finish(Outcome::Unknown, base, 0, opts.algorithm);
        }
        Status::Sat => {}
    }
    let cost = st.take_model(hooks);
    if cost == st.base {
        let base = st.base;
        return st.finish(Outcome::Optimum, base, 0, opts.algorithm);
    }
    match opts.algorithm {
        Algorithm::Oll => oll(st, opts, hooks),
        Algorithm::Linear => linear(st, opts, hooks),
    }
}

/// A totalizer over the violated selectors of one core.
struct Sum {
    tot: Totalizer,
}

fn oll(mut st: State<'_>, opts: &Options, hooks: &mut Hooks<'_>) -> MaxSatResult {
    let mut weights: BTreeMap<Lit, u64> = core::mem::take(&mut st.selectors);
    let mut sums: Vec<Sum> = Vec::new();
    // Bound literal -> (sum, bound it enforces: at most `bound` inputs true).
    let mut sum_of: BTreeMap<Lit, (usize, usize)> = BTreeMap::new();
    let mut lb = st.base;
    let mut cores = 0u64;
    let max_w = weights.values().copied().max().unwrap_or(0);
    let mut threshold = if opts.stratify { max_w } else { 1 };
    let mut assumptions: Vec<Lit> = Vec::new();
    loop {
        if st.stopped(hooks) {
            return st.finish(Outcome::Feasible, lb, cores, Algorithm::Oll);
        }
        assumptions.clear();
        assumptions.extend(weights.iter().filter(|&(_, &w)| w >= threshold).map(|(&l, _)| l));
        match st.solve(&assumptions, Limits::default(), hooks) {
            Status::Unknown => return st.finish(Outcome::Feasible, lb, cores, Algorithm::Oll),
            Status::Sat => {
                st.take_model(hooks);
                let best = st.best_cost.unwrap();
                if best <= lb {
                    return st.finish(Outcome::Optimum, lb, cores, Algorithm::Oll);
                }
                // Hardening: an assumption heavier than best - lb holds in every better solution.
                let gap = best - lb;
                let heavy: Vec<Lit> = weights.iter().filter(|&(_, &w)| w > gap).map(|(&l, _)| l).collect();
                for l in heavy {
                    st.solver.add_clause(&[l]);
                }
                let next = weights.values().copied().filter(|&w| w < threshold).max();
                match next {
                    Some(t) => threshold = t,
                    None => {
                        // Every assumption was in and the call was satisfiable: the
                        // reformulated cost is lb, so this solution costs at most lb.
                        debug_assert!(best <= lb, "OLL: satisfiable under all assumptions but cost {best} > {lb}");
                        let outcome = if best <= lb { Outcome::Optimum } else { Outcome::Feasible };
                        return st.finish(outcome, lb, cores, Algorithm::Oll);
                    }
                }
            }
            Status::Unsat => {
                let mut core: Vec<Lit> = st.solver.failed_assumptions().to_vec();
                if core.is_empty() {
                    // Cannot happen: the hard clauses had a solution and totalizers only add
                    // definitions. Treat as proven.
                    return st.finish(Outcome::Optimum, lb, cores, Algorithm::Oll);
                }
                for _ in 0..opts.core_trim_rounds {
                    if core.len() <= 2 {
                        break;
                    }
                    let lim = Limits { conflicts: Some(1000), propagations: None };
                    if st.solve(&core, lim, hooks) != Status::Unsat {
                        break;
                    }
                    let smaller = st.solver.failed_assumptions();
                    if smaller.is_empty() || smaller.len() >= core.len() {
                        break;
                    }
                    core = smaller.to_vec();
                }
                cores += 1;
                let wmin = core.iter().map(|l| weights[l]).min().unwrap();
                lb = lb.saturating_add(wmin);
                for &l in &core {
                    let w = weights.get_mut(&l).unwrap();
                    *w -= wmin;
                    if *w == 0 {
                        weights.remove(&l);
                    }
                }
                // Bound literals in the core: the next bound of their sum.
                for &l in &core {
                    if let Some(&(si, b)) = sum_of.get(&l) {
                        let nb = b + 1;
                        if let Some(nl) = sums[si].tot.at_most(&mut st.solver, nb) {
                            let e = weights.entry(nl).or_insert(0);
                            *e = e.saturating_add(wmin);
                            sum_of.insert(nl, (si, nb));
                        }
                    }
                }
                if core.len() == 1 {
                    st.solver.add_clause(&[!core[0]]);
                } else {
                    let inputs: Vec<Lit> = core.iter().map(|&l| !l).collect();
                    let mut tot = Totalizer::new(&mut st.solver, &inputs, 2, false);
                    if let Some(nl) = tot.at_most(&mut st.solver, 1) {
                        let si = sums.len();
                        sums.push(Sum { tot });
                        let e = weights.entry(nl).or_insert(0);
                        *e = e.saturating_add(wmin);
                        sum_of.insert(nl, (si, 1));
                    }
                }
                if let Some(best) = st.best_cost {
                    if best <= lb {
                        return st.finish(Outcome::Optimum, lb, cores, Algorithm::Oll);
                    }
                }
                // Stay at this stratum until it is satisfiable; new bound literals may be
                // lighter and join at a lower stratum.
                if weights.values().all(|&w| w < threshold) {
                    threshold = weights.values().copied().max().unwrap_or(1);
                }
            }
        }
    }
}

/// Lexicographic linear search: weight classes from heaviest to lightest, each minimized by
/// SAT-UNSAT search on a totalizer over its violated selectors while the heavier classes keep
/// their minimum. When every weight outweighs all lighter weights together (BMO), the result is
/// optimal; otherwise OLL continues from the best solution.
fn linear(mut st: State<'_>, opts: &Options, hooks: &mut Hooks<'_>) -> MaxSatResult {
    let mut classes: BTreeMap<core::cmp::Reverse<u64>, Vec<Lit>> = BTreeMap::new();
    for (&l, &w) in st.selectors.iter() {
        classes.entry(core::cmp::Reverse(w)).or_default().push(l);
    }
    // BMO: each weight is larger than the summed weight of every lighter selector.
    let mut lighter = 0u64;
    let mut bmo = true;
    for (core::cmp::Reverse(w), sels) in classes.iter().rev() {
        if *w <= lighter {
            bmo = false;
        }
        lighter = lighter.saturating_add(w.saturating_mul(sels.len() as u64));
    }
    let mut fixed: Vec<Lit> = Vec::new();
    let mut steps = 0u64;
    let mut model: Vec<bool> = st.best_model.clone();
    for sels in classes.values() {
        let inputs: Vec<Lit> = sels.iter().map(|&l| !l).collect();
        let count = |m: &[bool], st: &State<'_>| -> usize {
            let _ = st;
            inputs.iter().filter(|l| m.get(l.var().index()).copied().unwrap_or(false) == l.is_positive()).count()
        };
        let mut c = count(&model, &st);
        let mut tot = Totalizer::new(&mut st.solver, &inputs, c.max(1), false);
        // Largest count proven impossible + 1 (with the heavier classes at their minimum).
        let mut floor = 0usize;
        // Try big steps under a conflict budget first; a step that fails or runs out of
        // budget halves; only single steps run without a budget.
        let mut speculate = opts.step_conflicts > 0;
        let mut delta = if speculate { (c / 2).max(1) } else { 1 };
        loop {
            if c <= floor {
                break;
            }
            if st.stopped(hooks) {
                let base = st.base;
                return st.finish(Outcome::Feasible, base, steps, Algorithm::Linear);
            }
            delta = delta.min(c - floor).max(1);
            let target = c - delta;
            let bound = tot.at_most(&mut st.solver, target).expect("bound below the input count");
            let mut assumptions = fixed.clone();
            assumptions.push(bound);
            steps += 1;
            let limits = if delta == 1 {
                Limits::default()
            } else {
                Limits { conflicts: Some(opts.step_conflicts), propagations: None }
            };
            match st.solve(&assumptions, limits, hooks) {
                Status::Unknown => {
                    if delta == 1 || st.stopped(hooks) {
                        let base = st.base;
                        return st.finish(Outcome::Feasible, base, steps, Algorithm::Linear);
                    }
                    // Big steps have become expensive: single steps from here on.
                    speculate = false;
                    delta = 1;
                }
                Status::Sat => {
                    st.take_model(hooks);
                    model = st.solver.model().to_vec();
                    c = count(&model, &st);
                    if speculate {
                        delta = delta.saturating_mul(2);
                    }
                }
                Status::Unsat => {
                    floor = target + 1;
                    delta = if speculate { (delta / 2).max(1) } else { 1 };
                }
            }
        }
        if let Some(l) = tot.at_most(&mut st.solver, c) {
            fixed.push(l);
        }
    }
    if bmo {
        let best = st.best_cost.unwrap();
        return st.finish(Outcome::Optimum, best, steps, Algorithm::Linear);
    }
    let mut r = oll(st, opts, hooks);
    r.cores += steps;
    r
}

/// Lower bound helper for callers that build their own loop: cost of `model` or `None`.
pub fn cost(w: &Wcnf, model: &[bool]) -> Option<u64> {
    w.cost(model)
}
