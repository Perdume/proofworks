//! Checking a "no" of [`super::smt`] without trusting its search.
//!
//! The solver's answer rests on a list of clauses. Each one is looked at again by itself: a
//! clause that spells out a node must follow from that node, an arithmetic clause must come with
//! multipliers that add its negated literals up to `0 < 0`, a congruence clause must be exactly
//! that instance. Then a fresh satkit solver refutes the clauses with a DRAT proof, and satkit's
//! separate checker replays the proof.

use std::collections::HashMap;

use satkit::{Cnf, DratFormat, Lit, Solver, Status, check_drat};

use super::lra::{Eps, combine};
use super::rat::Rat;
use super::smt::{B, Lin, Node, Reason, Smt};

/// What was checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// Clauses.
    pub clauses: usize,
    /// Of these, arithmetic with multipliers.
    pub farkas: usize,
    /// Of these, congruence instances.
    pub congruence: usize,
    /// Steps of the DRAT proof.
    pub lemmas: u64,
}

impl Smt {
    /// After [`Smt::check`] answered no for `v`: check it.
    pub fn certify(&mut self, v: &[B]) -> Result<Checked, String> {
        let mut out = Checked::default();
        let lits: Vec<Lit> = v.iter().map(|&b| self.lit(b)).collect();
        let node_of: HashMap<usize, usize> = (0..self.nodes.len()).filter_map(|n| self.node_lit(n).map(|l| (l.var().index(), n))).collect();
        let log = core::mem::take(&mut self.log);
        let mut cnf = Cnf::new();
        let mut wrong = None;
        for (i, (c, why)) in log.iter().enumerate() {
            let ok = match why {
                Reason::Given => c.len() == 1,
                Reason::Node => self.spells(c, &node_of),
                Reason::Farkas(k, ranges) => {
                    out.farkas += 1;
                    self.adds_up(c, k, ranges, &node_of)
                }
                Reason::Congruence(a, b) => {
                    out.congruence += 1;
                    self.congruent(c, *a, *b)
                }
            };
            if !ok {
                wrong = Some(format!("clause {i} does not follow: {why:?}"));
                break;
            }
            cnf.push(c);
        }
        out.clauses = log.len();
        let new = core::mem::replace(&mut self.log, log);
        self.log.extend(new);
        if let Some(e) = wrong {
            return Err(e);
        }
        lits.iter().for_each(|&l| cnf.push(&[l]));
        let mut s = Solver::new();
        s.record_proof(DratFormat::Binary);
        cnf.load_into(&mut s);
        if s.solve() != Status::Unsat {
            return Err("the clauses are satisfiable".into());
        }
        let proof = s.take_proof().ok_or("no proof")?;
        let r = check_drat(&cnf, &proof.bytes).map_err(|e| e.to_string())?;
        out.lemmas = r.lemmas;
        Ok(out)
    }

    /// One clause of `a = b ∧ c ∧ ..`: `¬a ∨ b`, or `a ∨ ¬b ∨ ¬c ..`; or the constant.
    fn spells(&self, c: &[Lit], node_of: &HashMap<usize, usize>) -> bool {
        let node = |l: Lit| node_of.get(&l.var().index()).copied();
        if let [l] = c {
            return l.is_positive() && node(*l) == Some(0);
        }
        // The node's own literal is the one whose parts are the others.
        c.iter().any(|&own| {
            let Some(Node::And(parts)) = node(own).map(|n| &self.nodes[n]) else { return false };
            let part = |b: &B| self.node_lit(b.node()).map(|l| if b.neg() { !l } else { l });
            let rest: Vec<Lit> = c.iter().copied().filter(|&l| l != own).collect();
            if own.is_negative() {
                rest.len() == 1 && parts.iter().any(|b| part(b) == Some(rest[0]))
            } else {
                parts.iter().all(|b| part(b).is_some_and(|l| rest.contains(&!l)))
            }
        })
    }

    /// `Σ k·(negated literal) + Σ k·(range)` reads `0 < 0`.
    fn adds_up(&self, c: &[Lit], k: &[Rat], ranges: &[(usize, bool, Rat)], node_of: &HashMap<usize, usize>) -> bool {
        let (mut sum, mut rhs) = (Vec::new(), Eps::of(Rat::ZERO));
        // Add `k` times `form ≤ v`; a lower bound enters negated.
        let mut add = |form: &[(usize, Rat)], v: Eps, upper: bool, k: Rat| {
            let k = if upper { k } else { -k };
            sum = combine(&sum, form, k);
            rhs = rhs + v * k;
        };
        if k.len() != c.len() || k.iter().chain(ranges.iter().map(|r| &r.2)).any(|k| k.sign() <= 0) {
            return false;
        }
        for (&l, &k) in c.iter().zip(k) {
            let Some(Node::Atom(a)) = node_of.get(&l.var().index()).map(|&n| &self.nodes[n]) else { return false };
            let at = self.atoms[*a];
            let f = &self.forms[at.form];
            if f.int && !(at.c.is_int() && !at.strict && f.c.iter().all(|&(x, a)| a.is_int() && self.unknowns[x].range.int)) {
                return false;
            }
            // The clause says ¬(all of these), so a negative literal stands for the atom itself.
            if l.is_negative() {
                add(&f.c, Eps { r: at.c, d: if at.strict { -Rat::ONE } else { Rat::ZERO } }, true, k);
            } else if f.int {
                add(&f.c, Eps::of(at.c + Rat::ONE), false, k);
            } else {
                add(&f.c, Eps { r: at.c, d: if at.strict { Rat::ZERO } else { Rat::ONE } }, false, k);
            }
        }
        for &(x, upper, k) in ranges {
            let r = &self.unknowns[x].range;
            let Some(v) = (if upper { r.hi } else { r.lo }) else { return false };
            add(&[(x, Rat::ONE)], Eps::of(v), upper, k);
        }
        sum.is_empty() && !rhs.r.is_bad() && !rhs.d.is_bad() && rhs < Eps::of(Rat::ZERO)
    }

    fn congruent(&mut self, c: &[Lit], a: usize, b: usize) -> bool {
        let e = self.instance(a, b);
        self.apps[a].f == self.apps[b].f && self.apps[a].args.len() == self.apps[b].args.len() && c == [self.lit(e)]
    }

    /// `form ≤ 0` style text of a term, for messages.
    pub fn show(&self, l: &Lin) -> String {
        let mut o = String::new();
        for (x, k) in &l.c {
            o.push_str(&format!("{}{k}·x{x}", if o.is_empty() { "" } else { " + " }));
        }
        if o.is_empty() || !l.k.is_zero() {
            o.push_str(&format!("{}{}", if o.is_empty() { "" } else { " + " }, l.k));
        }
        o
    }
}
