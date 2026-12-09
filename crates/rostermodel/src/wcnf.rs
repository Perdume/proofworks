//! Weighted partial MaxSAT instances in DIMACS numbering (variables from 1, a negative
//! number is a negated variable), ready for any MaxSAT solver.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// A list of clauses stored back to back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clauses {
    lits: Vec<i32>,
    ends: Vec<u32>,
}

impl Clauses {
    /// Number of clauses.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// No clauses.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Total literals over all clauses.
    pub fn num_lits(&self) -> usize {
        self.lits.len()
    }

    /// Clause `i`.
    pub fn get(&self, i: usize) -> &[i32] {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.lits[start..self.ends[i] as usize]
    }

    /// Every clause in order.
    pub fn iter(&self) -> impl Iterator<Item = &[i32]> + '_ {
        (0..self.len()).map(move |i| self.get(i))
    }

    pub(crate) fn push(&mut self, c: &[i32]) {
        self.lits.extend_from_slice(c);
        self.ends.push(self.lits.len() as u32);
    }
}

/// A weighted partial MaxSAT instance: hard clauses must hold; each soft clause costs its
/// weight when false.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wcnf {
    /// Variables are `1..=num_vars`.
    pub num_vars: u32,
    /// Hard clauses.
    pub hard: Clauses,
    /// Soft clauses; `weights[i]` belongs to `soft.get(i)`.
    pub soft: Clauses,
    /// Weight of each soft clause (at least 1).
    pub weights: Vec<u64>,
}

/// Is literal `l` true under `bits` (`bits[v - 1]` = value of variable `v`)?
fn holds(bits: &[bool], l: i32) -> bool {
    let v = l.unsigned_abs() as usize;
    bits.get(v - 1).copied().unwrap_or(false) == (l > 0)
}

impl Wcnf {
    /// Soft clauses with their weights.
    pub fn soft_iter(&self) -> impl Iterator<Item = (u64, &[i32])> + '_ {
        self.weights.iter().copied().zip(self.soft.iter())
    }

    /// Sum of all soft weights (saturating): the cost of violating everything.
    pub fn total_weight(&self) -> u64 {
        self.weights.iter().fold(0u64, |a, &w| a.saturating_add(w))
    }

    /// Indices of the soft clauses `bits` falsifies (`bits[v - 1]` = variable `v`;
    /// missing variables count as false).
    pub fn violated(&self, bits: &[bool]) -> Vec<usize> {
        (0..self.soft.len()).filter(|&i| !self.soft.get(i).iter().any(|&l| holds(bits, l))).collect()
    }

    /// Cost of `bits`: summed weight of the falsified soft clauses, or `None` when a hard
    /// clause is false.
    pub fn cost(&self, bits: &[bool]) -> Option<u64> {
        if self.hard.iter().any(|c| !c.iter().any(|&l| holds(bits, l))) {
            return None;
        }
        Some(self.violated(bits).iter().fold(0u64, |a, &i| a.saturating_add(self.weights[i])))
    }

    /// DIMACS WCNF in the 2022 MaxSAT Evaluation format: `h` lines for hard clauses,
    /// `weight lits 0` for soft ones.
    pub fn to_dimacs(&self) -> String {
        let mut out = String::with_capacity(self.hard.num_lits() * 7 + self.soft.num_lits() * 7 + 64);
        let _ = writeln!(
            out,
            "c rostermodel: {} variables, {} hard clauses, {} soft clauses",
            self.num_vars,
            self.hard.len(),
            self.soft.len()
        );
        for c in self.hard.iter() {
            out.push('h');
            for &l in c {
                let _ = write!(out, " {l}");
            }
            out.push_str(" 0\n");
        }
        for (w, c) in self.soft_iter() {
            let _ = write!(out, "{w}");
            for &l in c {
                let _ = write!(out, " {l}");
            }
            out.push_str(" 0\n");
        }
        out
    }

    /// The hard clauses alone as DIMACS CNF (`p cnf`), for a plain SAT solver.
    pub fn hard_dimacs(&self) -> String {
        let mut out = String::with_capacity(self.hard.num_lits() * 7 + 64);
        let _ = writeln!(out, "p cnf {} {}", self.num_vars, self.hard.len());
        for c in self.hard.iter() {
            for &l in c {
                let _ = write!(out, "{l} ");
            }
            out.push_str("0\n");
        }
        out
    }
}
