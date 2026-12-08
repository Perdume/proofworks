//! Compiled row constraints: boolean formulas over column values, evaluated
//! in three-valued logic so that partial rows can be pruned, plus a small
//! backtracking solver that completes partial rows.
//!
//! Leaves are precomputed tables (`column value -> bool` or
//! `(value, value) -> bool`), so evaluation never touches strings.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use crate::array::Sym;
use crate::rng::Rng;

/// Marks an unassigned cell in a partial row.
pub const UNSET: Sym = Sym::MAX;

/// A compiled boolean formula over one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Formula {
    /// Constant.
    Const(bool),
    /// `allowed[row[col]]`.
    Unary { col: usize, allowed: Vec<bool> },
    /// `table[row[a] * levels[b] + row[b]]`.
    Binary { a: usize, b: usize, width: usize, table: Vec<bool> },
    /// Negation.
    Not(alloc::boxed::Box<Formula>),
    /// Conjunction.
    And(Vec<Formula>),
    /// Disjunction.
    Or(Vec<Formula>),
    /// At most `max` of the listed `(col, value)` literals hold.
    AtMost { lits: Vec<(usize, Sym)>, max: usize },
}

/// Three-valued truth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    False,
    True,
    Unknown,
}

impl Formula {
    /// `!f`.
    pub fn negate(f: Formula) -> Formula {
        match f {
            Formula::Const(b) => Formula::Const(!b),
            Formula::Not(g) => *g,
            g => Formula::Not(alloc::boxed::Box::new(g)),
        }
    }
    /// `a -> b`.
    pub fn implies(a: Formula, b: Formula) -> Formula {
        Formula::Or(vec![Formula::negate(a), b])
    }

    /// Columns the formula reads.
    pub fn scope(&self, out: &mut Vec<usize>) {
        match self {
            Formula::Const(_) => {}
            Formula::Unary { col, .. } => out.push(*col),
            Formula::Binary { a, b, .. } => {
                out.push(*a);
                out.push(*b);
            }
            Formula::Not(f) => f.scope(out),
            Formula::And(fs) | Formula::Or(fs) => fs.iter().for_each(|f| f.scope(out)),
            Formula::AtMost { lits, .. } => out.extend(lits.iter().map(|l| l.0)),
        }
    }

    /// Three-valued evaluation over a partial row (`UNSET` = unknown).
    pub fn eval(&self, row: &[Sym]) -> Tri {
        match self {
            Formula::Const(b) => {
                if *b {
                    Tri::True
                } else {
                    Tri::False
                }
            }
            Formula::Unary { col, allowed } => {
                let x = row[*col];
                if x == UNSET {
                    if allowed.iter().all(|&b| b) {
                        Tri::True
                    } else if allowed.iter().all(|&b| !b) {
                        Tri::False
                    } else {
                        Tri::Unknown
                    }
                } else if allowed[x as usize] {
                    Tri::True
                } else {
                    Tri::False
                }
            }
            Formula::Binary { a, b, width, table } => {
                let (x, y) = (row[*a], row[*b]);
                if x != UNSET && y != UNSET {
                    return if table[x as usize * width + y as usize] { Tri::True } else { Tri::False };
                }
                // Partial: scan the compatible entries.
                let rows = table.len() / width;
                let (mut any_t, mut any_f) = (false, false);
                for i in 0..rows {
                    if x != UNSET && i != x as usize {
                        continue;
                    }
                    for j in 0..*width {
                        if y != UNSET && j != y as usize {
                            continue;
                        }
                        if table[i * width + j] {
                            any_t = true;
                        } else {
                            any_f = true;
                        }
                    }
                }
                match (any_t, any_f) {
                    (true, false) => Tri::True,
                    (false, true) => Tri::False,
                    _ => Tri::Unknown,
                }
            }
            Formula::Not(f) => match f.eval(row) {
                Tri::True => Tri::False,
                Tri::False => Tri::True,
                Tri::Unknown => Tri::Unknown,
            },
            Formula::And(fs) => {
                let mut unk = false;
                for f in fs {
                    match f.eval(row) {
                        Tri::False => return Tri::False,
                        Tri::Unknown => unk = true,
                        Tri::True => {}
                    }
                }
                if unk { Tri::Unknown } else { Tri::True }
            }
            Formula::Or(fs) => {
                let mut unk = false;
                for f in fs {
                    match f.eval(row) {
                        Tri::True => return Tri::True,
                        Tri::Unknown => unk = true,
                        Tri::False => {}
                    }
                }
                if unk { Tri::Unknown } else { Tri::False }
            }
            Formula::AtMost { lits, max } => {
                let mut hold = 0;
                let mut open = 0;
                for &(c, v) in lits {
                    let x = row[c];
                    if x == UNSET {
                        open += 1;
                    } else if x == v {
                        hold += 1;
                    }
                }
                if hold > *max {
                    Tri::False
                } else if hold + open <= *max {
                    Tri::True
                } else {
                    Tri::Unknown
                }
            }
        }
    }
}

/// A set of row constraints over columns with the given alphabets.
#[derive(Clone, Debug, Default)]
pub struct Constraints {
    levels: Vec<u16>,
    formulas: Vec<Formula>,
    /// formulas touching each column
    by_col: Vec<Vec<u32>>,
    /// connected component of each column (`u32::MAX` = unconstrained)
    comp: Vec<u32>,
    /// columns of each component, in search order
    comps: Vec<Vec<usize>>,
}

impl Constraints {
    /// Compiles constraint formulas for columns with alphabets `levels`.
    pub fn new(levels: &[u16], formulas: Vec<Formula>) -> Constraints {
        let k = levels.len();
        let mut by_col = vec![Vec::new(); k];
        let mut parent: Vec<usize> = (0..k).collect();
        fn find(p: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while p[r] != r {
                r = p[r];
            }
            let mut y = x;
            while p[y] != r {
                let n = p[y];
                p[y] = r;
                y = n;
            }
            r
        }
        let mut constrained = vec![false; k];
        let mut scope = Vec::new();
        for (i, f) in formulas.iter().enumerate() {
            scope.clear();
            f.scope(&mut scope);
            scope.sort_unstable();
            scope.dedup();
            for &c in &scope {
                by_col[c].push(i as u32);
                constrained[c] = true;
            }
            for w in scope.windows(2) {
                let (a, b) = (find(&mut parent, w[0]), find(&mut parent, w[1]));
                parent[a] = b;
            }
        }
        let mut comp = vec![u32::MAX; k];
        let mut comps: Vec<Vec<usize>> = Vec::new();
        let mut root_id: BTreeMap<usize, u32> = BTreeMap::new();
        for c in 0..k {
            if !constrained[c] {
                continue;
            }
            let r = find(&mut parent, c);
            let id = *root_id.entry(r).or_insert_with(|| {
                comps.push(Vec::new());
                (comps.len() - 1) as u32
            });
            comp[c] = id;
            comps[id as usize].push(c);
        }
        // Search order inside a component: most constrained columns first.
        for cols in comps.iter_mut() {
            cols.sort_by_key(|&c| (core::cmp::Reverse(by_col[c].len()), c));
        }
        Constraints { levels: levels.to_vec(), formulas, by_col, comp, comps }
    }

    /// No constraints at all.
    pub fn is_empty(&self) -> bool {
        self.formulas.is_empty()
    }
    /// The compiled formulas.
    pub fn formulas(&self) -> &[Formula] {
        &self.formulas
    }
    /// True if some formula reads column `c`.
    #[inline]
    pub fn involves(&self, c: usize) -> bool {
        !self.by_col[c].is_empty()
    }
    /// Component id of a constrained column.
    #[inline]
    pub fn component(&self, c: usize) -> Option<usize> {
        (self.comp[c] != u32::MAX).then_some(self.comp[c] as usize)
    }
    /// Columns of component `i`.
    pub fn component_cols(&self, i: usize) -> &[usize] {
        &self.comps[i]
    }
    /// Number of components.
    pub fn num_components(&self) -> usize {
        self.comps.len()
    }

    /// Full-row validity.
    pub fn valid(&self, row: &[Sym]) -> bool {
        self.formulas.iter().all(|f| f.eval(row) == Tri::True)
    }

    /// True if no formula touching column `c` is already false.
    #[inline]
    pub fn consistent_at(&self, row: &[Sym], c: usize) -> bool {
        self.by_col[c].iter().all(|&i| self.formulas[i as usize].eval(row) != Tri::False)
    }

    /// Completes the `UNSET` cells of `row` so that every formula holds.
    /// Assigned cells stay. Unconstrained free cells take `prefer` (if given)
    /// or a random value. Within constrained columns values are tried with
    /// `prefer` first. Returns false if no completion exists (or the node
    /// limit is hit; `limit = 0` means unlimited).
    pub fn complete(&self, row: &mut [Sym], prefer: Option<&[Sym]>, rng: &mut Rng, limit: usize) -> bool {
        // Constrained part, component by component.
        for ci in 0..self.comps.len() {
            if !self.complete_component(ci, row, prefer, rng, limit) {
                return false;
            }
        }
        for c in 0..row.len() {
            if row[c] == UNSET {
                row[c] = match prefer {
                    Some(p) if p[c] != UNSET => p[c],
                    _ => rng.below(self.levels[c] as usize) as Sym,
                };
            }
        }
        true
    }

    /// Completes component `ci` only. Cells outside the component are untouched.
    pub fn complete_component(&self, ci: usize, row: &mut [Sym], prefer: Option<&[Sym]>, rng: &mut Rng, limit: usize) -> bool {
        let cols = &self.comps[ci];
        // Check assigned cells first.
        for &c in cols {
            if row[c] != UNSET && !self.consistent_at(row, c) {
                return false;
            }
        }
        let free: Vec<usize> = cols.iter().copied().filter(|&c| row[c] == UNSET).collect();
        if free.is_empty() {
            return true;
        }
        let mut nodes = 0usize;
        let start = rng.next_u64() as usize;
        let ok = self.backtrack(&free, 0, row, prefer, start, &mut nodes, limit);
        if !ok {
            for &c in &free {
                row[c] = UNSET;
            }
        }
        ok
    }

    #[allow(clippy::too_many_arguments)]
    fn backtrack(&self, free: &[usize], i: usize, row: &mut [Sym], prefer: Option<&[Sym]>, start: usize, nodes: &mut usize, limit: usize) -> bool {
        if i == free.len() {
            return true;
        }
        let c = free[i];
        let v = self.levels[c] as usize;
        let pref = prefer.map(|p| p[c]).filter(|&x| x != UNSET);
        let rot = start.wrapping_add(i * 7919) % v;
        for step in 0..=v {
            let x = if step == 0 {
                match pref {
                    Some(p) => p as usize,
                    None => continue,
                }
            } else {
                let x = (rot + step - 1) % v;
                if Some(x as Sym) == pref {
                    continue;
                }
                x
            };
            *nodes += 1;
            if limit != 0 && *nodes > limit {
                row[c] = UNSET;
                return false;
            }
            row[c] = x as Sym;
            if self.consistent_at(row, c) && self.backtrack(free, i + 1, row, prefer, start, nodes, limit) {
                return true;
            }
        }
        row[c] = UNSET;
        false
    }
}

/// Decides which tuples of an interaction space can appear in a valid row
/// (all others are excluded from the coverage requirement). Results for each
/// component-restricted partial assignment are cached.
pub struct Feasibility<'a> {
    cons: &'a Constraints,
    cache: BTreeMap<(u32, Vec<(u32, Sym)>), bool>,
    scratch: Vec<Sym>,
    rng: Rng,
}

impl<'a> Feasibility<'a> {
    /// New oracle.
    pub fn new(cons: &'a Constraints) -> Self {
        Feasibility { cons, cache: BTreeMap::new(), scratch: vec![UNSET; cons.levels.len()], rng: Rng::new(0x5eed) }
    }

    /// True if the partial assignment `(col, value)*` extends to a valid row.
    pub fn extendable(&mut self, assign: &[(usize, Sym)]) -> bool {
        // Group by component.
        let mut groups: BTreeMap<u32, Vec<(u32, Sym)>> = BTreeMap::new();
        for &(c, x) in assign {
            if let Some(ci) = self.cons.component(c) {
                groups.entry(ci as u32).or_default().push((c as u32, x));
            }
        }
        // Constant-false formulas (empty scope) make everything infeasible.
        if self.cons.formulas.iter().any(|f| matches!(f, Formula::Const(false))) {
            return false;
        }
        // Unconstrained columns are free, but the constrained components must
        // still be satisfiable on their own.
        for ci in 0..self.cons.num_components() as u32 {
            groups.entry(ci).or_default();
        }
        for (ci, mut lits) in groups {
            lits.sort_unstable();
            let key = (ci, lits);
            if let Some(&b) = self.cache.get(&key) {
                if !b {
                    return false;
                }
                continue;
            }
            for &c in self.cons.component_cols(ci as usize) {
                self.scratch[c] = UNSET;
            }
            for &(c, x) in &key.1 {
                self.scratch[c as usize] = x;
            }
            let mut row = core::mem::take(&mut self.scratch);
            let ok = self.cons.complete_component(ci as usize, &mut row, None, &mut self.rng, 0);
            for &c in self.cons.component_cols(ci as usize) {
                row[c] = UNSET;
            }
            self.scratch = row;
            self.cache.insert(key, ok);
            if !ok {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_valued_and_completion() {
        // levels 3,3,2 ; (c0 = 0) -> (c1 != 0) ; c1 == c0 is forbidden when c2 = 1
        let levels = [3u16, 3, 2];
        let f1 = Formula::implies(Formula::Unary { col: 0, allowed: vec![true, false, false] }, Formula::Unary { col: 1, allowed: vec![false, true, true] });
        let mut tab = vec![true; 9];
        for i in 0..3 {
            tab[i * 3 + i] = false;
        }
        let f2 = Formula::implies(Formula::Unary { col: 2, allowed: vec![false, true] }, Formula::Binary { a: 0, b: 1, width: 3, table: tab });
        let cons = Constraints::new(&levels, vec![f1, f2]);
        assert!(cons.valid(&[0, 1, 1]));
        assert!(!cons.valid(&[0, 0, 0]));
        assert!(!cons.valid(&[2, 2, 1]));
        assert_eq!(cons.formulas[0].eval(&[0, UNSET, UNSET]), Tri::Unknown);
        let mut rng = Rng::new(1);
        let mut row = [0, UNSET, 1];
        assert!(cons.complete(&mut row, None, &mut rng, 0));
        assert!(cons.valid(&row));
        let mut row = [0, 0, UNSET];
        assert!(!cons.complete(&mut row, None, &mut rng, 0));
        let mut fz = Feasibility::new(&cons);
        assert!(!fz.extendable(&[(0, 0), (1, 0)]));
        assert!(fz.extendable(&[(1, 1), (2, 1)]));
        assert!(fz.extendable(&[(0, 2), (1, 2)])); // with c2 = 0
        let at = Formula::AtMost { lits: vec![(0, 2), (1, 2)], max: 1 };
        assert_eq!(at.eval(&[2, 2, 0]), Tri::False);
        assert_eq!(at.eval(&[2, UNSET, 0]), Tri::Unknown);
        assert_eq!(at.eval(&[1, UNSET, 0]), Tri::True);
    }
}
