//! Encodings for building models: cardinality and pseudo-Boolean constraints as clauses.
//!
//! Every encoder writes into a [`ClauseSink`] (a [`Solver`](crate::Solver), a
//! [`Cnf`](crate::Cnf) or the hard part of a [`Wcnf`](crate::Wcnf)). Wrap the sink in
//! [`Guarded`] to make a constraint conditional ("only when `g` is true"), which is how a
//! soft constraint gets a relaxation variable.
//!
//! | Constraint | Function | Encoding |
//! |---|---|---|
//! | at most one | [`at_most_one`] | pairwise up to 5 literals, else sequential counter |
//! | at most / at least / exactly k | [`at_most_k`], [`at_least_k`], [`exactly_k`] | sequential counter (Sinz 2005) |
//! | any bound, chosen later | [`Totalizer`] | totalizer (Bailleux & Boufkhad 2003), extendable |
//! | sum of weights at most / at least / exactly k | [`pb_at_most`], [`pb_at_least`], [`pb_exactly`] | reduced BDD with interval memo (Abío et al. 2012) |
//!
//! The gate checks each against every assignment of up to 9 inputs for every bound.

use alloc::vec;
use alloc::vec::Vec;

use crate::cnf::ClauseSink;
use crate::lit::{Lit, Var};

/// A sink that adds `¬guard` to every clause: the constraints written through it hold only
/// when `guard` is true.
pub struct Guarded<'a, S: ClauseSink + ?Sized> {
    inner: &'a mut S,
    guard: Lit,
    buf: Vec<Lit>,
}

impl<'a, S: ClauseSink + ?Sized> Guarded<'a, S> {
    /// Constraints written to the result hold only when `guard` is true.
    pub fn new(inner: &'a mut S, guard: Lit) -> Self {
        Guarded { inner, guard, buf: Vec::new() }
    }
}

impl<S: ClauseSink + ?Sized> ClauseSink for Guarded<'_, S> {
    fn new_var(&mut self) -> Var {
        self.inner.new_var()
    }
    fn add_clause(&mut self, clause: &[Lit]) {
        self.buf.clear();
        self.buf.extend_from_slice(clause);
        self.buf.push(!self.guard);
        self.inner.add_clause(&self.buf);
    }
}

/// At most one of `lits` is true.
pub fn at_most_one<S: ClauseSink + ?Sized>(s: &mut S, lits: &[Lit]) {
    if lits.len() <= 5 {
        for i in 0..lits.len() {
            for j in i + 1..lits.len() {
                s.add_clause(&[!lits[i], !lits[j]]);
            }
        }
    } else {
        at_most_k(s, lits, 1);
    }
}

/// Exactly one of `lits` is true.
pub fn exactly_one<S: ClauseSink + ?Sized>(s: &mut S, lits: &[Lit]) {
    s.add_clause(lits);
    at_most_one(s, lits);
}

/// At most `k` of `lits` are true (sequential counter: `n·k` auxiliary variables).
pub fn at_most_k<S: ClauseSink + ?Sized>(s: &mut S, lits: &[Lit], k: usize) {
    let n = lits.len();
    if k >= n {
        return;
    }
    if k == 0 {
        for &l in lits {
            s.add_clause(&[!l]);
        }
        return;
    }
    // r[i][j]: at least j+1 of lits[0..=i] are true (one direction).
    let mut prev: Vec<Lit> = Vec::with_capacity(k);
    for (i, &x) in lits.iter().enumerate() {
        if i == n - 1 {
            // Last input: only the overflow clause.
            s.add_clause(&[!x, !prev[k - 1]]);
            break;
        }
        let cur: Vec<Lit> = (0..k).map(|_| s.new_var().pos()).collect();
        s.add_clause(&[!x, cur[0]]);
        if i == 0 {
            // cur[j] for j >= 1 stays unconstrained (never forced true).
        } else {
            for j in 0..k {
                s.add_clause(&[!prev[j], cur[j]]);
            }
            for j in 1..k {
                s.add_clause(&[!x, !prev[j - 1], cur[j]]);
            }
            s.add_clause(&[!x, !prev[k - 1]]);
        }
        prev = cur;
    }
}

/// At least `k` of `lits` are true. `k > lits.len()` adds the empty clause.
pub fn at_least_k<S: ClauseSink + ?Sized>(s: &mut S, lits: &[Lit], k: usize) {
    if k == 0 {
        return;
    }
    if k > lits.len() {
        s.add_clause(&[]);
        return;
    }
    let neg: Vec<Lit> = lits.iter().map(|&l| !l).collect();
    at_most_k(s, &neg, lits.len() - k);
}

/// Exactly `k` of `lits` are true.
pub fn exactly_k<S: ClauseSink + ?Sized>(s: &mut S, lits: &[Lit], k: usize) {
    at_most_k(s, lits, k);
    at_least_k(s, lits, k);
}

// ------------------------------------------------------------------- totalizer

const LEAF: u32 = u32::MAX;

#[derive(Clone, Debug)]
struct TNode {
    left: u32,
    right: u32,
    size: usize,
    outs: Vec<Lit>,
}

/// A totalizer: unary counter of how many inputs are true, built once and asked for any
/// bound later. `outputs()[i]` is true when at least `i + 1` inputs are true.
///
/// Built "upward only" (`both = false`) it can enforce upper bounds (the half MaxSAT needs);
/// with both directions it can also enforce lower bounds. Outputs are created up to a limit
/// and [`Totalizer::extend`] adds more when a looser bound is needed.
#[derive(Clone, Debug)]
pub struct Totalizer {
    nodes: Vec<TNode>,
    root: Option<u32>,
    limit: usize,
    both: bool,
    inputs: usize,
}

impl Totalizer {
    /// Totalizer over `inputs` with outputs `0..limit` ("at least 1" .. "at least limit").
    pub fn new<S: ClauseSink + ?Sized>(s: &mut S, inputs: &[Lit], limit: usize, both: bool) -> Self {
        let mut t = Totalizer { nodes: Vec::new(), root: None, limit: limit.max(1), both, inputs: inputs.len() };
        if !inputs.is_empty() {
            let r = t.build(s, inputs);
            t.root = Some(r);
        }
        t
    }

    fn build<S: ClauseSink + ?Sized>(&mut self, s: &mut S, inputs: &[Lit]) -> u32 {
        if inputs.len() == 1 {
            self.nodes.push(TNode { left: LEAF, right: LEAF, size: 1, outs: vec![inputs[0]] });
            return self.nodes.len() as u32 - 1;
        }
        let mid = inputs.len() / 2;
        let l = self.build(s, &inputs[..mid]);
        let r = self.build(s, &inputs[mid..]);
        let size = inputs.len();
        self.nodes.push(TNode { left: l, right: r, size, outs: Vec::new() });
        let id = self.nodes.len() as u32 - 1;
        self.grow_node(s, id, self.limit);
        id
    }

    /// Give node `id` outputs up to `min(size, m)` (children first), adding the clauses for
    /// the new outputs.
    fn grow_node<S: ClauseSink + ?Sized>(&mut self, s: &mut S, id: u32, m: usize) {
        let n = &self.nodes[id as usize];
        if n.left == LEAF {
            return;
        }
        let (l, r, size, old) = (n.left, n.right, n.size, n.outs.len());
        let want = size.min(m);
        if want <= old {
            return;
        }
        self.grow_node(s, l, m);
        self.grow_node(s, r, m);
        for _ in old..want {
            let v = s.new_var().pos();
            self.nodes[id as usize].outs.push(v);
        }
        let lo = self.nodes[l as usize].outs.clone();
        let ro = self.nodes[r as usize].outs.clone();
        let o = self.nodes[id as usize].outs.clone();
        // Upward: left >= a and right >= b  =>  out >= a + b, for a + b in (old, want].
        for a in 0..=lo.len() {
            for b in 0..=ro.len() {
                let sum = a + b;
                if sum <= old || sum > want {
                    continue;
                }
                let mut c: Vec<Lit> = Vec::with_capacity(3);
                if a > 0 {
                    c.push(!lo[a - 1]);
                }
                if b > 0 {
                    c.push(!ro[b - 1]);
                }
                c.push(o[sum - 1]);
                s.add_clause(&c);
            }
        }
        if self.both {
            // Downward: left < a + 1 and right < b + 1  =>  out < a + b + 1.
            for a in 0..=lo.len() {
                for b in 0..=ro.len() {
                    let sum = a + b + 1;
                    if sum <= old || sum > want {
                        continue;
                    }
                    let mut c: Vec<Lit> = Vec::with_capacity(3);
                    if a < lo.len() {
                        c.push(lo[a]);
                    }
                    if b < ro.len() {
                        c.push(ro[b]);
                    }
                    c.push(!o[sum - 1]);
                    s.add_clause(&c);
                }
            }
        }
    }

    /// Number of inputs.
    pub fn len(&self) -> usize {
        self.inputs
    }

    /// No inputs.
    pub fn is_empty(&self) -> bool {
        self.inputs == 0
    }

    /// Outputs built so far: `outputs()[i]` means "at least `i + 1` inputs are true".
    pub fn outputs(&self) -> &[Lit] {
        match self.root {
            Some(r) => &self.nodes[r as usize].outs,
            None => &[],
        }
    }

    /// Build outputs up to "at least `m`".
    pub fn extend<S: ClauseSink + ?Sized>(&mut self, s: &mut S, m: usize) {
        if m > self.limit {
            self.limit = m;
            if let Some(r) = self.root {
                self.grow_node(s, r, m);
            }
        }
    }

    /// A literal that, when true, enforces "at most `k` inputs true"; `None` when the bound
    /// always holds (`k >= len`). Extends the outputs if needed.
    pub fn at_most<S: ClauseSink + ?Sized>(&mut self, s: &mut S, k: usize) -> Option<Lit> {
        if k >= self.inputs {
            return None;
        }
        self.extend(s, k + 1);
        Some(!self.outputs()[k])
    }

    /// A literal that, when true, enforces "at least `k` inputs true" (needs a totalizer
    /// built with both directions); `None` when `k == 0`. For `k > len` it returns a fresh
    /// literal fixed false, so assuming it fails.
    pub fn at_least<S: ClauseSink + ?Sized>(&mut self, s: &mut S, k: usize) -> Option<Lit> {
        assert!(self.both, "at_least needs a totalizer built with both directions");
        if k == 0 {
            return None;
        }
        if k > self.inputs {
            let f = s.new_var().pos();
            s.add_clause(&[!f]);
            return Some(f);
        }
        self.extend(s, k);
        Some(self.outputs()[k - 1])
    }
}

// ------------------------------------------------------------------- pseudo-Boolean

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Node {
    True,
    False,
    Lit(Lit),
}

struct Bdd<'a, S: ClauseSink + ?Sized> {
    s: &'a mut S,
    terms: Vec<(Lit, u64)>,
    suffix: Vec<u64>,
    /// Per level: intervals `[lo, hi]` of budgets that give the same node.
    memo: Vec<Vec<(u64, u64, Node)>>,
}

impl<S: ClauseSink + ?Sized> Bdd<'_, S> {
    /// Node for "sum of terms[i..] <= k", with the interval of budgets it is valid for.
    /// Budgets are offset by +1 so that "negative" is 0 (interval bounds in u64).
    fn node(&mut self, i: usize, k: u64) -> (u64, u64, Node) {
        // k is the real budget (>= 0 here).
        if k >= self.suffix[i] {
            return (self.suffix[i], u64::MAX, Node::True);
        }
        if let Some(&hit) = self.memo[i].iter().find(|&&(lo, hi, _)| lo <= k && k <= hi) {
            return hit;
        }
        let (x, w) = self.terms[i];
        let (lo0, hi0, f) = self.node(i + 1, k);
        let (lo1, hi1, t) = if k >= w {
            let (a, b, n) = self.node(i + 1, k - w);
            (a.saturating_add(w), b.saturating_add(w), n)
        } else {
            // Budget below w with x true: false for every budget in [0, w - 1].
            (0, w - 1, Node::False)
        };
        let lo = lo0.max(lo1);
        let hi = hi0.min(hi1);
        let n = if t == f {
            t
        } else {
            let n = self.s.new_var().pos();
            // n -> (x ? t : f); and n -> f (t implies f: a smaller budget is stronger).
            match t {
                Node::True => {}
                Node::False => self.s.add_clause(&[!n, !x]),
                Node::Lit(tl) => self.s.add_clause(&[!n, !x, tl]),
            }
            match f {
                Node::True => {}
                Node::False => self.s.add_clause(&[!n]),
                Node::Lit(fl) => self.s.add_clause(&[!n, fl]),
            }
            Node::Lit(n)
        };
        self.memo[i].push((lo, hi, n));
        (lo, hi, n)
    }
}

/// Literal (or constant) for "Σ wᵢ·lᵢ ≤ k", one direction (the literal implies the
/// constraint). `Err(true)` = always holds, `Err(false)` = never holds.
fn pb_le_node<S: ClauseSink + ?Sized>(s: &mut S, terms: &[(Lit, u64)], k: u64) -> Result<Lit, bool> {
    let mut t: Vec<(Lit, u64)> = Vec::with_capacity(terms.len());
    let mut forced_false: Vec<Lit> = Vec::new();
    for &(l, w) in terms {
        if w == 0 {
            continue;
        }
        if w > k {
            forced_false.push(l);
        } else {
            t.push((l, w));
        }
    }
    // Merge repeated literals; x and ¬x together: w·x + v·¬x = v + (w - v)·x.
    t.sort_unstable_by_key(|&(l, _)| l);
    let mut merged: Vec<(Lit, u64)> = Vec::with_capacity(t.len());
    let mut k = k;
    for (l, w) in t {
        if let Some(last) = merged.last_mut() {
            if last.0 == l {
                last.1 = last.1.saturating_add(w);
                continue;
            }
            if last.0 == !l {
                let (pl, pw) = *last;
                let common = pw.min(w);
                if common > k {
                    return Err(false);
                }
                k -= common;
                if pw > w {
                    last.1 = pw - w;
                } else if w > pw {
                    *last = (l, w - pw);
                } else {
                    merged.pop();
                }
                let _ = pl;
                continue;
            }
        }
        merged.push((l, w));
    }
    // After merging, terms heavier than the remaining budget are forced false too.
    let mut rest: Vec<(Lit, u64)> = Vec::with_capacity(merged.len());
    for (l, w) in merged {
        if w > k {
            forced_false.push(l);
        } else {
            rest.push((l, w));
        }
    }
    rest.sort_unstable_by_key(|t| core::cmp::Reverse(t.1));
    let mut suffix = vec![0u64; rest.len() + 1];
    for i in (0..rest.len()).rev() {
        suffix[i] = suffix[i + 1].saturating_add(rest[i].1);
    }
    let node = if k >= suffix[0] {
        Node::True
    } else {
        let n = rest.len();
        let mut b = Bdd { s: &mut *s, terms: rest, suffix, memo: vec![Vec::new(); n + 1] };
        b.node(0, k).2
    };
    if forced_false.is_empty() {
        return match node {
            Node::True => Err(true),
            Node::False => Err(false),
            Node::Lit(l) => Ok(l),
        };
    }
    // Conjunction of the BDD with the forced-false literals under one literal.
    let g = s.new_var().pos();
    for l in forced_false {
        s.add_clause(&[!g, !l]);
    }
    match node {
        Node::True => {}
        Node::False => s.add_clause(&[!g]),
        Node::Lit(l) => s.add_clause(&[!g, l]),
    }
    Ok(g)
}

/// Σ wᵢ·lᵢ ≤ k (weights are non-negative).
pub fn pb_at_most<S: ClauseSink + ?Sized>(s: &mut S, terms: &[(Lit, u64)], k: u64) {
    match pb_le_node(s, terms, k) {
        Ok(l) => s.add_clause(&[l]),
        Err(true) => {}
        Err(false) => s.add_clause(&[]),
    }
}

/// Σ wᵢ·lᵢ ≥ k, as Σ wᵢ·¬lᵢ ≤ Σ wᵢ − k.
pub fn pb_at_least<S: ClauseSink + ?Sized>(s: &mut S, terms: &[(Lit, u64)], k: u64) {
    let total = terms.iter().fold(0u64, |a, &(_, w)| a.saturating_add(w));
    if k > total {
        s.add_clause(&[]);
        return;
    }
    let neg: Vec<(Lit, u64)> = terms.iter().map(|&(l, w)| (!l, w)).collect();
    pb_at_most(s, &neg, total - k);
}

/// Σ wᵢ·lᵢ = k.
pub fn pb_exactly<S: ClauseSink + ?Sized>(s: &mut S, terms: &[(Lit, u64)], k: u64) {
    pb_at_most(s, terms, k);
    pb_at_least(s, terms, k);
}
