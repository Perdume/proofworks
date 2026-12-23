//! Clause sets: [`Cnf`] (hard clauses), [`Wcnf`] (hard and weighted soft clauses), and the
//! [`ClauseSink`] trait the encoders write into.

use alloc::vec::Vec;

use crate::lit::{Lit, Var};
use crate::solver::Solver;

/// Something that hands out fresh variables and takes clauses: a [`Solver`], a [`Cnf`] or
/// the hard part of a [`Wcnf`]. The encoders in [`crate::encode`] write into any of them.
pub trait ClauseSink {
    /// A fresh variable.
    fn new_var(&mut self) -> Var;
    /// Add a clause.
    fn add_clause(&mut self, clause: &[Lit]);
}

impl ClauseSink for Solver {
    fn new_var(&mut self) -> Var {
        Solver::new_var(self)
    }
    fn add_clause(&mut self, clause: &[Lit]) {
        let _ = Solver::add_clause(self, clause);
    }
}

/// A CNF formula stored flat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cnf {
    num_vars: u32,
    lits: Vec<Lit>,
    /// End offset of each clause in `lits`.
    ends: Vec<usize>,
}

impl Cnf {
    /// An empty formula.
    pub fn new() -> Self {
        Cnf::default()
    }

    /// An empty formula over variables `0..n`.
    pub fn with_vars(n: u32) -> Self {
        Cnf { num_vars: n, ..Cnf::default() }
    }

    /// Number of variables (one past the largest variable index used or reserved).
    pub fn num_vars(&self) -> u32 {
        self.num_vars
    }

    /// Reserve variables `0..n`.
    pub fn reserve_vars(&mut self, n: u32) {
        self.num_vars = self.num_vars.max(n);
    }

    /// Number of clauses.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// No clauses.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Total number of literals.
    pub fn num_lits(&self) -> usize {
        self.lits.len()
    }

    /// Append a clause (variables are reserved as needed).
    pub fn push(&mut self, clause: &[Lit]) {
        for l in clause {
            self.num_vars = self.num_vars.max(l.var().0 + 1);
        }
        self.lits.extend_from_slice(clause);
        self.ends.push(self.lits.len());
    }

    /// Keep only the first `len` clauses (those added for one search and no longer
    /// wanted go); the variables stay reserved. A caller that adds a few clauses to a large
    /// formula for one solve and removes them after needs no copy of the formula.
    pub fn truncate(&mut self, len: usize) {
        if len < self.ends.len() {
            self.ends.truncate(len);
            self.lits.truncate(self.ends.last().copied().unwrap_or(0));
        }
    }

    /// Clause `i`.
    pub fn clause(&self, i: usize) -> &[Lit] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.lits[start..self.ends[i]]
    }

    /// All clauses in order.
    pub fn clauses(&self) -> impl Iterator<Item = &[Lit]> + '_ {
        (0..self.ends.len()).map(move |i| self.clause(i))
    }

    /// Largest variable index used by a clause, plus one (0 for no literals). Unlike
    /// [`Cnf::num_vars`] this ignores a header's declared count.
    pub fn vars_used(&self) -> u32 {
        self.lits.iter().map(|l| l.var().0 + 1).max().unwrap_or(0)
    }

    /// Load every clause into `solver`. Returns `false` if the solver found them
    /// unsatisfiable while adding. Only variables that occur are created (a header that
    /// declares millions of unused variables costs nothing).
    pub fn load_into(&self, solver: &mut Solver) -> bool {
        let mut ok = true;
        for c in self.clauses() {
            ok &= solver.add_clause(c);
        }
        ok
    }

    /// Index of the first clause `model` falsifies, if any. `model[v]` is the value of
    /// variable `v`; variables past the end count as false.
    pub fn first_falsified(&self, model: &[bool]) -> Option<usize> {
        self.clauses()
            .position(|c| !c.iter().any(|l| model.get(l.var().index()).copied().unwrap_or(false) == l.is_positive()))
    }
}

impl ClauseSink for Cnf {
    fn new_var(&mut self) -> Var {
        let v = Var::new(self.num_vars);
        self.num_vars += 1;
        v
    }
    fn add_clause(&mut self, clause: &[Lit]) {
        self.push(clause);
    }
}

/// A weighted partial MaxSAT instance: hard clauses that must hold and soft clauses with a
/// positive weight paid when the clause is false.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wcnf {
    /// Hard clauses.
    pub hard: Cnf,
    /// Soft clauses (`weights[i]` belongs to `soft.clause(i)`).
    pub soft: Cnf,
    /// Weight of each soft clause.
    pub weights: Vec<u64>,
}

impl Wcnf {
    /// An empty instance.
    pub fn new() -> Self {
        Wcnf::default()
    }

    /// Number of variables over hard and soft clauses.
    pub fn num_vars(&self) -> u32 {
        self.hard.num_vars().max(self.soft.num_vars())
    }

    /// Add a hard clause.
    pub fn add_hard(&mut self, clause: &[Lit]) {
        self.hard.push(clause);
    }

    /// Add a soft clause with `weight` (0 is allowed and never costs anything).
    pub fn add_soft(&mut self, clause: &[Lit], weight: u64) {
        self.soft.push(clause);
        self.weights.push(weight);
    }

    /// Sum of the weights of all soft clauses (saturating).
    pub fn total_weight(&self) -> u64 {
        self.weights.iter().fold(0u64, |a, &w| a.saturating_add(w))
    }

    /// Cost of `model`: the summed weight of the soft clauses it falsifies, or `None` if it
    /// falsifies a hard clause.
    pub fn cost(&self, model: &[bool]) -> Option<u64> {
        if self.hard.first_falsified(model).is_some() {
            return None;
        }
        Some(self.violated(model).iter().fold(0u64, |a, &i| a.saturating_add(self.weights[i])))
    }

    /// Indices of the soft clauses `model` falsifies.
    pub fn violated(&self, model: &[bool]) -> Vec<usize> {
        let value = |l: &Lit| model.get(l.var().index()).copied().unwrap_or(false) == l.is_positive();
        (0..self.soft.len()).filter(|&i| !self.soft.clause(i).iter().any(value)).collect()
    }
}

impl ClauseSink for Wcnf {
    fn new_var(&mut self) -> Var {
        let v = Var::new(self.num_vars());
        self.hard.reserve_vars(v.0 + 1);
        v
    }
    fn add_clause(&mut self, clause: &[Lit]) {
        self.hard.push(clause);
    }
}
