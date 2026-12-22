//! A small SMT solver: conditions on [`satkit`], numbers by simplex, functions by congruence.
//!
//! A condition is a node of an and/not graph over *atoms* (`x - y ≤ 3`), free truth values and
//! predicates (`like(x)`). [`Smt::check`] asks satkit for a truth assignment, keeps the atoms the
//! assignment really needs, and gives them to [`super::lra`]. Atoms that cannot hold together
//! come back as a clause, and so does every broken instance of "equal arguments, equal result".
//! The loop ends with numbers that satisfy everything, or with clauses no assignment satisfies.
//!
//! Text is ordered like numbers: each constant text gets a number that keeps the byte order, and
//! an unknown text is an unknown number. More orders exist among numbers than among texts, so
//! "impossible" stays right and "possible" has to be tried on real text by the caller.

use std::collections::{BTreeMap, HashMap};

use satkit::{Limits, Lit, Solver, Status};

use super::lra::{Eps, Fit, Simplex, combine};
use super::rat::Rat;

/// A condition: a node of the graph, or its negation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct B(u32);

impl B {
    /// Always true.
    pub const TRUE: B = B(0);
    /// Never true.
    pub const FALSE: B = B(1);
    pub(crate) fn node(self) -> usize {
        (self.0 >> 1) as usize
    }
    pub(crate) fn neg(self) -> bool {
        self.0 & 1 == 1
    }
    fn of(node: usize) -> B {
        B((node as u32) << 1)
    }
    /// `true` or `false`, when it is constant.
    pub fn known(self) -> Option<bool> {
        match self {
            B::TRUE => Some(true),
            B::FALSE => Some(false),
            _ => None,
        }
    }
}

impl core::ops::Not for B {
    type Output = B;
    fn not(self) -> B {
        B(self.0 ^ 1)
    }
}

impl From<bool> for B {
    fn from(b: bool) -> B {
        if b { B::TRUE } else { B::FALSE }
    }
}

/// `Σ c·x + k`; the unknowns `x` in rising order, no zero coefficients.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Lin {
    /// Unknowns and their coefficients.
    pub c: Vec<(usize, Rat)>,
    /// The constant.
    pub k: Rat,
}

impl Lin {
    /// A number.
    pub fn num(k: Rat) -> Lin {
        Lin { c: Vec::new(), k }
    }
    /// A whole number.
    pub fn int(k: i128) -> Lin {
        Lin::num(Rat::int(k))
    }
    /// An unknown.
    pub fn var(x: usize) -> Lin {
        Lin { c: vec![(x, Rat::ONE)], k: Rat::ZERO }
    }
    /// The number, when there is no unknown.
    pub fn constant(&self) -> Option<Rat> {
        if self.c.is_empty() { Some(self.k) } else { None }
    }
    /// Sum with `k` times another.
    pub fn plus(&self, o: &Lin, k: Rat) -> Lin {
        Lin { c: combine(&self.c, &o.c, k), k: self.k + o.k * k }
    }
    /// Times a number.
    pub fn times(&self, k: Rat) -> Lin {
        if k.is_zero() {
            return Lin::int(0);
        }
        Lin { c: self.c.iter().map(|&(x, a)| (x, a * k)).collect(), k: self.k * k }
    }
    /// Out of range?
    pub fn is_bad(&self) -> bool {
        self.k.is_bad() || self.c.iter().any(|t| t.1.is_bad())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Node {
    True,
    /// All of them, sorted; at least two.
    And(Vec<B>),
    Atom(usize),
    Free(u32),
    /// Predicate application.
    Pred(usize),
}

/// `form ≤ c`, or `form < c`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Atom {
    pub form: usize,
    pub c: Rat,
    pub strict: bool,
    /// Its node in the graph.
    pub node: usize,
}

/// A linear form without constant, scaled to whole coefficients without common factor, the
/// first one positive.
#[derive(Clone, Debug)]
pub(crate) struct Form {
    pub c: Vec<(usize, Rat)>,
    /// Its variable in the tableau.
    pub sx: usize,
    /// Every unknown is a whole number.
    pub int: bool,
    /// Atoms from strongest to weakest: bound, then `<` before `≤`.
    atoms: BTreeMap<(Rat, bool), B>,
}

/// What is known of an unknown number.
#[derive(Clone, Debug, Default)]
pub struct Range {
    /// Whole numbers only.
    pub int: bool,
    /// Least value.
    pub lo: Option<Rat>,
    /// Greatest value.
    pub hi: Option<Rat>,
}

#[derive(Clone, Debug)]
pub(crate) struct Unknown {
    pub range: Range,
    /// Function application this is the value of.
    pub app: Option<usize>,
    /// Conditions that hold whenever this unknown matters.
    defs: Vec<B>,
    /// Atoms that must be decided, either way, whenever this unknown matters.
    cuts: Vec<B>,
    pub sx: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Num(usize),
    Truth(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct App {
    pub f: u32,
    pub args: Vec<Lin>,
    out: Value,
}

/// Why a clause may be added.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// It spells out a node of the graph.
    Node,
    /// The caller said so: a fact, or the definition of an unknown.
    Given,
    /// Equal arguments give equal results, for these two applications.
    Congruence(usize, usize),
    /// The negated literals times these numbers, and these ranges (unknown, upper end, number),
    /// add up to `0 < 0`.
    Farkas(Vec<Rat>, Vec<(usize, bool, Rat)>),
}

/// Answer of a check.
#[derive(Clone, Debug)]
pub enum Answer {
    /// No values satisfy the conditions.
    No,
    /// These do (functions are read as unknown functions).
    Yes(Model),
    /// Stopped: time, size or number range.
    Open,
}

/// Values for every unknown.
#[derive(Clone, Debug, Default)]
pub struct Model {
    nums: Vec<Rat>,
    /// Truth of free nodes and predicates.
    truth: HashMap<usize, bool>,
}

impl Model {
    /// The value of a term.
    pub fn num(&self, l: &Lin) -> Rat {
        l.c.iter().fold(l.k, |s, &(x, k)| s + self.nums.get(x).copied().unwrap_or(Rat::ZERO) * k)
    }
}

/// Counters.
#[derive(Clone, Copy, Debug, Default)]
pub struct Work {
    /// Checks.
    pub checks: u64,
    /// Truth assignments tried.
    pub rounds: u64,
    /// Clauses from arithmetic.
    pub clashes: u64,
    /// Congruence instances.
    pub instances: u64,
    /// Whole-number splits.
    pub splits: u64,
}

/// The solver.
pub struct Smt {
    pub(crate) nodes: Vec<Node>,
    index: HashMap<Node, u32>,
    lits: Vec<Option<Lit>>,
    /// Conditions that come with a predicate node.
    node_defs: HashMap<usize, Vec<B>>,
    pub(crate) atoms: Vec<Atom>,
    pub(crate) forms: Vec<Form>,
    form_index: HashMap<Vec<(usize, Rat)>, usize>,
    pub(crate) unknowns: Vec<Unknown>,
    pub(crate) apps: Vec<App>,
    app_index: HashMap<(u32, Vec<Lin>), usize>,
    /// Pairs of applications whose congruence has been written down.
    done: std::collections::HashSet<(usize, usize)>,
    free: u32,
    facts: Vec<B>,
    simplex: Simplex,
    sat: Solver,
    /// Every clause given to `sat`, with its reason.
    pub(crate) log: Vec<(Vec<Lit>, Reason)>,
    /// Counters.
    pub work: Work,
    /// Truth assignments a single check may try.
    pub rounds: u64,
}

impl Default for Smt {
    fn default() -> Self {
        Smt::new()
    }
}

/// Marks a bound that is a range: unknown and end follow in the lower bits.
const RANGE: u32 = 1 << 31;

impl Smt {
    /// Without unknowns.
    pub fn new() -> Smt {
        let mut s = Smt {
            nodes: vec![Node::True],
            index: HashMap::new(),
            lits: vec![None],
            node_defs: HashMap::new(),
            atoms: Vec::new(),
            forms: Vec::new(),
            form_index: HashMap::new(),
            unknowns: Vec::new(),
            apps: Vec::new(),
            app_index: HashMap::new(),
            done: Default::default(),
            free: 0,
            facts: Vec::new(),
            simplex: Simplex::default(),
            sat: Solver::new(),
            log: Vec::new(),
            work: Work::default(),
            rounds: 20_000,
        };
        s.index.insert(Node::True, 0);
        let t = s.sat.new_var().pos();
        s.lits[0] = Some(t);
        s.clause(vec![t], Reason::Node);
        s
    }

    // ---- terms ----

    /// A new unknown number.
    pub fn unknown(&mut self, mut range: Range) -> Lin {
        if range.int {
            range.lo = range.lo.map(Rat::ceil);
            range.hi = range.hi.map(Rat::floor);
        }
        let sx = self.simplex.var();
        self.unknowns.push(Unknown { range, app: None, defs: Vec::new(), cuts: Vec::new(), sx });
        Lin::var(self.unknowns.len() - 1)
    }

    /// The value of function `f` at `args`: the same unknown for the same arguments.
    pub fn apply(&mut self, f: u32, args: Vec<Lin>, range: Range) -> Lin {
        if let Some(&a) = self.app_index.get(&(f, args.clone())) {
            let Value::Num(x) = self.apps[a].out else { unreachable!("{f} is a predicate") };
            return Lin::var(x);
        }
        let l = self.unknown(range);
        let x = l.c[0].0;
        self.unknowns[x].app = Some(self.apps.len());
        self.app_index.insert((f, args.clone()), self.apps.len());
        self.apps.push(App { f, args, out: Value::Num(x) });
        l
    }

    /// The truth of predicate `f` at `args`.
    pub fn holds(&mut self, f: u32, args: Vec<Lin>) -> B {
        if let Some(&a) = self.app_index.get(&(f, args.clone())) {
            let Value::Truth(n) = self.apps[a].out else { unreachable!("{f} is a function") };
            return B::of(n);
        }
        let a = self.apps.len();
        let b = self.node(Node::Pred(a));
        self.app_index.insert((f, args.clone()), a);
        self.apps.push(App { f, args, out: Value::Truth(b.node()) });
        b
    }

    /// `b` holds whenever the unknowns of `of` matter. It must be satisfiable whatever values the
    /// rest takes: it defines `of`, it does not say anything new.
    pub fn define(&mut self, of: &Lin, b: B) {
        self.attach(of.c.first().map(|t| t.0), None, b, Reason::Given);
    }

    /// Like [`Smt::define`] for a predicate or a free truth value.
    pub fn define_truth(&mut self, of: B, b: B) {
        self.attach(None, Some(of.node()), b, Reason::Given);
    }

    fn attach(&mut self, x: Option<usize>, n: Option<usize>, b: B, why: Reason) {
        if b == B::TRUE {
            return;
        }
        if let Some(x) = x {
            self.unknowns[x].defs.push(b);
        }
        if let Some(n) = n {
            self.node_defs.entry(n).or_default().push(b);
        }
        let l = self.lit(b);
        self.clause(vec![l], why);
    }

    /// Range of a term's single unknown, if it is one.
    pub fn range(&self, l: &Lin) -> Option<&Range> {
        match l.c[..] {
            [(x, _)] => Some(&self.unknowns[x].range),
            _ => None,
        }
    }

    /// Are all values of the term whole multiples of `unit`?
    pub fn whole(&self, l: &Lin, unit: Rat) -> bool {
        (l.k / unit).is_int() && l.c.iter().all(|&(x, k)| self.unknowns[x].range.int && (k / unit).is_int())
    }

    // ---- conditions ----

    fn node(&mut self, n: Node) -> B {
        if let Some(&i) = self.index.get(&n) {
            return B(i << 1);
        }
        let i = self.nodes.len();
        self.index.insert(n.clone(), i as u32);
        self.nodes.push(n);
        self.lits.push(None);
        B::of(i)
    }

    /// A free truth value.
    pub fn truth(&mut self) -> B {
        self.free += 1;
        self.node(Node::Free(self.free))
    }

    /// All of them.
    pub fn all(&mut self, v: &[B]) -> B {
        let mut o: Vec<B> = Vec::with_capacity(v.len());
        for &b in v {
            match b {
                B::TRUE => {}
                B::FALSE => return B::FALSE,
                b => {
                    // Take conjunctions apart, so that equal ones look equal.
                    match &self.nodes[b.node()] {
                        Node::And(w) if !b.neg() && w.len() <= 8 => o.extend(w.iter().copied()),
                        _ => o.push(b),
                    }
                }
            }
        }
        o.sort_unstable();
        o.dedup();
        if o.windows(2).any(|w| w[0] == !w[1]) {
            return B::FALSE;
        }
        // a ∧ ¬(a ∧ b) = a ∧ ¬b, and a ∧ ¬(¬a ∧ b) = a
        for i in 0..if o.len() <= 16 { o.len() } else { 0 } {
            let Node::And(w) = &self.nodes[o[i].node()] else { continue };
            if !o[i].neg() {
                continue;
            }
            if w.iter().any(|x| o.binary_search(&!*x).is_ok()) {
                o.remove(i);
                return self.all(&o);
            }
            let rest: Vec<B> = w.iter().copied().filter(|x| o.binary_search(x).is_err()).collect();
            if rest.len() < w.len() {
                o[i] = !self.all(&rest);
                return self.all(&o);
            }
        }
        match o[..] {
            [] => B::TRUE,
            [b] => b,
            _ => self.node(Node::And(o)),
        }
    }

    /// Any of them.
    pub fn any(&mut self, v: &[B]) -> B {
        let n: Vec<B> = v.iter().map(|&b| !b).collect();
        !self.all(&n)
    }
    /// Both.
    pub fn and(&mut self, a: B, b: B) -> B {
        self.all(&[a, b])
    }
    /// Either.
    pub fn or(&mut self, a: B, b: B) -> B {
        !self.all(&[!a, !b])
    }
    /// `a` where `c` holds, else `b`.
    pub fn ite(&mut self, c: B, a: B, b: B) -> B {
        if a == b {
            return a;
        }
        match (c, a, b) {
            (B::TRUE, ..) => return a,
            (B::FALSE, ..) => return b,
            (_, B::TRUE, _) => return self.or(c, b),
            (_, B::FALSE, _) => return self.and(!c, b),
            (_, _, B::TRUE) => return self.or(!c, a),
            (_, _, B::FALSE) => return self.and(c, a),
            _ => {}
        }
        let x = self.and(c, a);
        let y = self.and(!c, b);
        self.or(x, y)
    }
    /// The same truth value.
    pub fn iff(&mut self, a: B, b: B) -> B {
        self.ite(a, b, !b)
    }

    /// `a ≤ b`
    pub fn le(&mut self, a: &Lin, b: &Lin) -> B {
        self.cmp(a, b, false)
    }
    /// `a < b`
    pub fn lt(&mut self, a: &Lin, b: &Lin) -> B {
        self.cmp(a, b, true)
    }
    /// `a = b`
    pub fn eq(&mut self, a: &Lin, b: &Lin) -> B {
        if a == b {
            return B::TRUE;
        }
        let (x, y) = (self.le(a, b), self.lt(a, b));
        self.and(x, !y)
    }

    fn cmp(&mut self, a: &Lin, b: &Lin, strict: bool) -> B {
        let d = a.plus(b, -Rat::ONE);
        if d.is_bad() {
            // Out of range: say nothing about it.
            return self.truth();
        }
        if d.c.is_empty() {
            return B::from(if strict { d.k < Rat::ZERO } else { d.k <= Rat::ZERO });
        }
        // Scale to whole coefficients without common factor, the first one positive.
        let mut k = Rat::ONE / d.c[0].1.abs();
        for &(_, c) in &d.c {
            let c = c * k;
            if c.is_bad() {
                return self.truth();
            }
            k = k * Rat::int(c.den());
        }
        let g = d.c.iter().fold(0i128, |g, &(_, c)| gcd(g, (c * k).num()));
        k = k / Rat::int(g.max(1));
        let flip = d.c[0].1.sign() < 0;
        let k = if flip { -k } else { k };
        let c: Vec<(usize, Rat)> = d.c.iter().map(|&(x, a)| (x, a * k)).collect();
        // form + d.k·k ≤ 0  (or ≥ 0 when flipped)
        let bound = -(d.k * k);
        if bound.is_bad() || c.iter().any(|t| t.1.is_bad()) {
            return self.truth();
        }
        let f = self.form(c);
        if flip {
            // form ≥ bound  =  ¬(form < bound);  form > bound  =  ¬(form ≤ bound)
            !self.atom(f, bound, !strict)
        } else {
            self.atom(f, bound, strict)
        }
    }

    fn form(&mut self, c: Vec<(usize, Rat)>) -> usize {
        if let Some(&f) = self.form_index.get(&c) {
            return f;
        }
        let sx = match c[..] {
            [(x, Rat::ONE)] => self.unknowns[x].sx,
            _ => {
                let t: Vec<(usize, Rat)> = c.iter().map(|&(x, k)| (self.unknowns[x].sx, k)).collect();
                self.simplex.form(&t)
            }
        };
        let int = c.iter().all(|&(x, _)| self.unknowns[x].range.int);
        self.form_index.insert(c.clone(), self.forms.len());
        self.forms.push(Form { c, sx, int, atoms: BTreeMap::new() });
        self.forms.len() - 1
    }

    fn atom(&mut self, f: usize, c: Rat, strict: bool) -> B {
        let (c, strict) = if self.forms[f].int {
            // Whole numbers: x < 3 is x ≤ 2, and x ≤ 2.5 is x ≤ 2.
            (if strict { c.ceil() - Rat::ONE } else { c.floor() }, false)
        } else {
            (c, strict)
        };
        // Outside the range of a single unknown the answer is known.
        if let [(x, Rat::ONE)] = self.forms[f].c[..] {
            let r = &self.unknowns[x].range;
            if r.hi.is_some_and(|h| if strict { h < c } else { h <= c }) {
                return B::TRUE;
            }
            if r.lo.is_some_and(|l| if strict { l >= c } else { l > c }) {
                return B::FALSE;
            }
        }
        let key = (c, !strict);
        if let Some(&b) = self.forms[f].atoms.get(&key) {
            return b;
        }
        let b = self.node(Node::Atom(self.atoms.len()));
        self.atoms.push(Atom { form: f, c, strict, node: b.node() });
        // A bound implies every weaker one.
        let near = &self.forms[f].atoms;
        let below = near.range(..key).next_back().map(|(_, b)| *b);
        let above = near.range(key..).next().map(|(_, b)| *b);
        self.forms[f].atoms.insert(key, b);
        for (x, y) in below.map(|w| (w, b)).into_iter().chain(above.map(|w| (b, w))) {
            let (x, y) = (self.lit(x), self.lit(y));
            self.clause(vec![!x, y], Reason::Farkas(vec![Rat::ONE, Rat::ONE], Vec::new()));
        }
        b
    }

    // ---- clauses ----

    fn clause(&mut self, c: Vec<Lit>, why: Reason) {
        self.sat.add_clause(&c);
        self.log.push((c, why));
    }

    /// The literal that stands for `b`, writing down its nodes first.
    pub(crate) fn lit(&mut self, b: B) -> Lit {
        let mut todo = vec![b.node()];
        while let Some(&n) = todo.last() {
            if self.lits[n].is_some() {
                todo.pop();
                continue;
            }
            if let Node::And(v) = &self.nodes[n] {
                let v = v.clone();
                let before = todo.len();
                todo.extend(v.iter().map(|c| c.node()).filter(|&c| self.lits[c].is_none()));
                if todo.len() > before {
                    continue;
                }
                let a = self.sat.new_var().pos();
                self.lits[n] = Some(a);
                let c: Vec<Lit> = v.iter().map(|&c| self.known_lit(c)).collect();
                for &l in &c {
                    self.clause(vec![!a, l], Reason::Node);
                }
                let mut all: Vec<Lit> = c.iter().map(|&l| !l).collect();
                all.push(a);
                self.clause(all, Reason::Node);
            } else {
                self.lits[n] = Some(self.sat.new_var().pos());
            }
            todo.pop();
        }
        self.known_lit(b)
    }

    fn known_lit(&self, b: B) -> Lit {
        let l = self.lits[b.node()].expect("written down");
        if b.neg() { !l } else { l }
    }

    /// `b` holds from now on.
    pub fn assert(&mut self, b: B) {
        if b != B::TRUE {
            self.facts.push(b);
            self.attach(None, None, b, Reason::Given);
        }
    }

    // ---- solving ----

    /// Can all of `v` (and the facts asserted so far) hold together?
    pub fn check(&mut self, v: &[B], stop: &mut dyn FnMut() -> bool) -> Answer {
        self.work.checks += 1;
        if v.contains(&B::FALSE) {
            return Answer::No;
        }
        let want: Vec<B> = v.iter().copied().filter(|b| *b != B::TRUE).chain(self.facts.clone()).collect();
        let lits: Vec<Lit> = v.iter().map(|&b| self.lit(b)).collect();
        let limit = self.work.rounds + self.rounds;
        loop {
            if stop() || self.work.rounds >= limit {
                return Answer::Open;
            }
            self.work.rounds += 1;
            match self.sat.solve_limited(&lits, Limits { conflicts: Some(200_000), propagations: None }, Some(stop)) {
                Status::Unsat => return Answer::No,
                Status::Unknown => return Answer::Open,
                Status::Sat => {}
            }
            let need = self.needed(&want);
            match self.numbers(&need) {
                Ok(Some(m)) => return Answer::Yes(m),
                Ok(None) => {}
                Err(()) => return Answer::Open,
            }
        }
    }

    fn sat_value(&self, n: usize) -> bool {
        let l = self.lits[n].expect("written down");
        self.sat.model_value(l) == Some(true)
    }

    /// The atoms and applications that make `want` true under satkit's assignment: of a false
    /// conjunction one false part is enough, so most atoms do not matter.
    fn needed(&mut self, want: &[B]) -> Need {
        let mut need = Need { atoms: Vec::new(), unknowns: vec![false; self.unknowns.len()], preds: Vec::new() };
        let mut seen = vec![false; self.nodes.len()];
        let mut todo: Vec<usize> = want.iter().map(|b| b.node()).collect();
        let mut xs: Vec<usize> = Vec::new();
        loop {
            let Some(n) = todo.pop() else {
                // Unknowns bring their definitions, applications their arguments.
                let Some(x) = xs.pop() else { break };
                if core::mem::replace(&mut need.unknowns[x], true) {
                    continue;
                }
                let u = &self.unknowns[x];
                todo.extend(u.defs.iter().chain(&u.cuts).map(|b| b.node()));
                if let Some(a) = u.app {
                    xs.extend(self.apps[a].args.iter().flat_map(|l| l.c.iter().map(|t| t.0)));
                }
                continue;
            };
            if core::mem::replace(&mut seen[n], true) {
                continue;
            }
            let value = self.sat_value(n);
            match &self.nodes[n] {
                Node::True | Node::Free(_) => todo.extend(self.node_defs.get(&n).into_iter().flatten().map(|b| b.node())),
                Node::Atom(a) => {
                    need.atoms.push((*a, value));
                    xs.extend(self.forms[self.atoms[*a].form].c.iter().map(|t| t.0));
                }
                Node::Pred(a) => {
                    need.preds.push(*a);
                    xs.extend(self.apps[*a].args.iter().flat_map(|l| l.c.iter().map(|t| t.0)));
                    todo.extend(self.node_defs.get(&n).into_iter().flatten().map(|b| b.node()));
                }
                Node::And(v) if value => todo.extend(v.iter().map(|b| b.node())),
                Node::And(v) => {
                    let off = |b: &&B| self.sat_value(b.node()) == b.neg();
                    let c = v.iter().filter(off).find(|b| seen[b.node()]).or_else(|| v.iter().find(off));
                    todo.push(c.expect("a false conjunction has a false part").node());
                }
            }
        }
        need
    }

    /// Numbers for the needed atoms. `Ok(None)`: a clause was added, ask satkit again.
    fn numbers(&mut self, need: &Need) -> Result<Option<Model>, ()> {
        self.simplex.clear();
        let bound = |r: Rat, d: i128| Eps { r, d: Rat::int(d) };
        for (x, u) in self.unknowns.iter().enumerate() {
            if need.unknowns[x] {
                let why = RANGE | (x as u32) << 1;
                let lo = u.range.lo.map_or(Ok(()), |l| self.simplex.at_least(u.sx, Eps::of(l), why));
                let hi = u.range.hi.map_or(Ok(()), |h| self.simplex.at_most(u.sx, Eps::of(h), why | 1));
                debug_assert!(lo.is_ok() && hi.is_ok(), "an empty range");
            }
        }
        let mut clash = None;
        for (i, &(a, value)) in need.atoms.iter().enumerate() {
            let at = self.atoms[a];
            let sx = self.forms[at.form].sx;
            let int = self.forms[at.form].int;
            let r = if value {
                self.simplex.at_most(sx, bound(at.c, -(at.strict as i128)), i as u32)
            } else if int {
                self.simplex.at_least(sx, bound(at.c + Rat::ONE, 0), i as u32)
            } else {
                self.simplex.at_least(sx, bound(at.c, !at.strict as i128), i as u32)
            };
            if let Err(c) = r {
                clash = Some(vec![c]);
                break;
            }
        }
        if clash.is_none() {
            match self.simplex.check() {
                Fit::Ok => {}
                Fit::Range => return Err(()),
                Fit::No(c) => {
                    let mut all = vec![c];
                    for c in self.simplex.clashes() {
                        if !all.contains(&c) && all.len() < 8 {
                            all.push(c);
                        }
                    }
                    clash = Some(all);
                }
            }
        }
        if let Some(all) = clash {
            for c in all {
                self.work.clashes += 1;
                let (mut lits, mut mul, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
                for (why, k) in c {
                    if why & RANGE != 0 {
                        ranges.push(((why & !RANGE) as usize >> 1, why & 1 == 1, k));
                        continue;
                    }
                    let (a, value) = need.atoms[why as usize];
                    let l = self.lits[self.atoms[a].node].expect("written down");
                    lits.push(if value { !l } else { l });
                    mul.push(k);
                }
                self.clause(lits, Reason::Farkas(mul, ranges));
            }
            return Ok(None);
        }
        let m = self.model(need);
        if m.nums.iter().any(|r| r.is_bad()) {
            return Err(());
        }
        // Whole numbers: x = 2.5 becomes a choice between x ≤ 2 and x ≥ 3.
        let off = (0..self.unknowns.len()).find(|&x| need.unknowns[x] && self.unknowns[x].range.int && !m.nums[x].is_int());
        if let Some(x) = off {
            self.work.splits += 1;
            let b = self.le(&Lin::var(x), &Lin::num(m.nums[x].floor()));
            self.lit(b);
            self.unknowns[x].cuts.push(b);
            return Ok(None);
        }
        self.congruence(need, &m).map(|new| if new { None } else { Some(m) })
    }

    /// Add "equal arguments, equal result" for applications that break it in `m`.
    fn congruence(&mut self, need: &Need, m: &Model) -> Result<bool, ()> {
        let mut at: BTreeMap<(u32, Vec<Rat>), Vec<usize>> = BTreeMap::new();
        let live = (0..self.apps.len()).filter(|&a| match self.apps[a].out {
            Value::Num(x) => need.unknowns[x],
            Value::Truth(_) => need.preds.contains(&a),
        });
        for a in live {
            let key = (self.apps[a].f, self.apps[a].args.iter().map(|l| m.num(l)).collect::<Vec<_>>());
            if key.1.iter().any(|r| r.is_bad()) {
                return Err(());
            }
            at.entry(key).or_default().push(a);
        }
        let mut new = false;
        for v in at.into_values().filter(|v| v.len() > 1) {
            for &b in &v[1..] {
                let a = v[0];
                let same = match (self.apps[a].out, self.apps[b].out) {
                    (Value::Num(x), Value::Num(y)) => m.nums[x] == m.nums[y],
                    (Value::Truth(x), Value::Truth(y)) => self.sat_value(x) == self.sat_value(y),
                    _ => unreachable!("one symbol, one kind"),
                };
                if same || !self.done.insert((a, b)) {
                    continue;
                }
                self.work.instances += 1;
                let c = self.instance(a, b);
                let (x, n) = match self.apps[b].out {
                    Value::Num(y) => (Some(y), None),
                    Value::Truth(y) => (None, Some(y)),
                };
                self.attach(x, n, c, Reason::Congruence(a, b));
                new = true;
            }
        }
        Ok(new)
    }

    /// "If the arguments are equal, so are the results", for two applications of one symbol.
    pub(crate) fn instance(&mut self, a: usize, b: usize) -> B {
        let (pa, pb) = (self.apps[a].args.clone(), self.apps[b].args.clone());
        let mut v: Vec<B> = Vec::new();
        for (x, y) in pa.iter().zip(&pb) {
            let e = self.eq(x, y);
            v.push(!e);
        }
        v.push(match (self.apps[a].out, self.apps[b].out) {
            (Value::Num(x), Value::Num(y)) => self.eq(&Lin::var(x), &Lin::var(y)),
            (Value::Truth(x), Value::Truth(y)) => self.iff(B::of(x), B::of(y)),
            _ => unreachable!("one symbol, one kind"),
        });
        self.any(&v)
    }

    pub(crate) fn node_lit(&self, n: usize) -> Option<Lit> {
        self.lits.get(n).copied().flatten()
    }

    /// Replace `δ` by a number small enough for every bound in use.
    fn model(&self, need: &Need) -> Model {
        let mut d = Rat::ONE;
        let mut room = |v: Eps, w: Eps| {
            // v ≤ w must survive.
            if v.r < w.r && v.d > w.d {
                d = d.min((w.r - v.r) / (v.d - w.d));
            }
        };
        for &(a, value) in &need.atoms {
            let at = self.atoms[a];
            let v = self.simplex.value(self.forms[at.form].sx);
            let c = |k: i128| Eps { r: at.c, d: Rat::int(k) };
            if value { room(v, c(-(at.strict as i128))) } else { room(c(!at.strict as i128), v) }
        }
        for (x, u) in self.unknowns.iter().enumerate() {
            if need.unknowns[x] {
                let v = self.simplex.value(u.sx);
                if let Some(l) = u.range.lo {
                    room(Eps::of(l), v);
                }
                if let Some(h) = u.range.hi {
                    room(v, Eps::of(h));
                }
            }
        }
        let d = d / Rat::int(2);
        let nums = self.unknowns.iter().map(|u| self.simplex.value(u.sx)).map(|v| if v.d.is_zero() { v.r } else { v.r + v.d * d }).collect();
        let truth = (0..self.nodes.len())
            .filter(|&n| matches!(self.nodes[n], Node::Free(_) | Node::Pred(_)) && self.lits[n].is_some())
            .map(|n| (n, self.sat_value(n)))
            .collect();
        Model { nums, truth }
    }

    /// Is `b` true in `m`?
    pub fn eval(&self, m: &Model, b: B) -> bool {
        let mut memo: HashMap<usize, bool> = HashMap::new();
        self.eval_in(m, b, &mut memo)
    }

    fn eval_in(&self, m: &Model, b: B, memo: &mut HashMap<usize, bool>) -> bool {
        let n = b.node();
        let v = match memo.get(&n) {
            Some(v) => *v,
            None => {
                let v = match &self.nodes[n] {
                    Node::True => true,
                    Node::Free(_) | Node::Pred(_) => m.truth.get(&n).copied().unwrap_or(false),
                    Node::Atom(a) => {
                        let at = self.atoms[*a];
                        let v = m.num(&Lin { c: self.forms[at.form].c.clone(), k: Rat::ZERO });
                        if at.strict { v < at.c } else { v <= at.c }
                    }
                    Node::And(v) => v.iter().all(|&c| self.eval_in(m, c, memo)),
                };
                memo.insert(n, v);
                v
            }
        };
        v != b.neg()
    }
}

struct Need {
    /// Atoms and their truth.
    atoms: Vec<(usize, bool)>,
    unknowns: Vec<bool>,
    /// Applications of predicates.
    preds: Vec<usize>,
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a as i128
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, k: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) % k as u64) as usize
        }
    }

    /// A random condition over `terms` and the predicate 9.
    fn cond(s: &mut Smt, r: &mut Rng, terms: &[Lin], depth: usize) -> B {
        if depth == 0 || r.below(5) == 0 {
            let (a, b) = (terms[r.below(terms.len())].clone(), terms[r.below(terms.len())].clone());
            let b = match r.below(3) {
                0 => Lin::int(r.below(4) as i128 - 1),
                1 => b.plus(&Lin::int(r.below(3) as i128 - 1), Rat::ONE),
                _ => b.times(Rat::int(2)),
            };
            let c = match r.below(6) {
                0 => s.le(&a, &b),
                1 => s.lt(&a, &b),
                2 | 3 => s.eq(&a, &b),
                4 => s.holds(9, vec![a]),
                _ => s.truth(),
            };
            return if r.below(2) == 0 { c } else { !c };
        }
        let v: Vec<B> = (0..2 + r.below(2)).map(|_| cond(s, r, terms, depth - 1)).collect();
        match r.below(4) {
            0 => s.all(&v),
            1 => s.any(&v),
            2 => s.iff(v[0], v[1]),
            _ => s.ite(v[0], v[1], *v.last().unwrap()),
        }
    }

    /// Small whole-number problems with a function and a predicate against every assignment.
    #[test]
    fn against_enumeration() {
        let mut r = Rng(11);
        let (mut yes, mut no, mut clauses) = (0, 0, 0);
        for round in 0..4_000 {
            let mut s = Smt::new();
            let small = || Range { int: true, lo: Some(Rat::int(-1)), hi: Some(Rat::int(2)) };
            let xs: Vec<Lin> = (0..1 + r.below(3)).map(|_| s.unknown(small())).collect();
            let mut terms = xs.clone();
            for i in 0..r.below(3) {
                let a = terms[r.below(terms.len())].clone();
                let a = if i == 1 { a.plus(&Lin::int(1), Rat::ONE) } else { a };
                terms.push(s.apply(5, vec![a], small()));
            }
            let depth = 1 + r.below(3);
            let goals: Vec<B> = (0..1 + r.below(3)).map(|_| cond(&mut s, &mut r, &terms, depth)).collect();
            // Every table of f and p over -2..=3, given lazily by enumerating the unknowns.
            let (nx, frees) = (s.unknowns.len(), s.free as usize);
            let preds: Vec<usize> = (0..s.apps.len()).filter(|&a| matches!(s.apps[a].out, Value::Truth(_))).collect();
            let truths: Vec<usize> = (0..s.nodes.len()).filter(|&n| matches!(s.nodes[n], Node::Free(_) | Node::Pred(_))).collect();
            assert_eq!(truths.len(), frees + preds.len());
            let mut found = false;
            'all: for code in 0..4usize.pow(nx as u32) {
                let nums: Vec<Rat> = (0..nx).map(|i| Rat::int((code >> (2 * i) & 3) as i128 - 1)).collect();
                for bits in 0..1usize << truths.len() {
                    let truth = truths.iter().enumerate().map(|(i, &n)| (n, bits >> i & 1 == 1)).collect();
                    let m = Model { nums: nums.clone(), truth };
                    if lawful(&s, &m) && goals.iter().all(|&g| s.eval(&m, g)) {
                        found = true;
                        break 'all;
                    }
                }
            }
            match s.check(&goals, &mut || false) {
                Answer::Yes(m) => {
                    assert!(found, "round {round}");
                    assert!(goals.iter().all(|&g| s.eval(&m, g)), "round {round}: model");
                    yes += 1;
                }
                Answer::No => {
                    assert!(!found, "round {round}");
                    clauses += s.certify(&goals).unwrap_or_else(|e| panic!("round {round}: {e}")).clauses;
                    no += 1;
                }
                Answer::Open => panic!("round {round}: open"),
            }
        }
        assert!(yes > 1_000 && no > 300 && clauses > 1_000, "{yes} {no} {clauses}");
    }

    /// Equal arguments, equal results.
    fn lawful(s: &Smt, m: &Model) -> bool {
        let val = |v: Value| match v {
            Value::Num(x) => m.nums[x],
            Value::Truth(n) => Rat::int(m.truth[&n] as i128),
        };
        s.apps.iter().enumerate().all(|(i, a)| {
            s.apps[..i].iter().all(|b| a.f != b.f || a.args.iter().zip(&b.args).any(|(x, y)| m.num(x) != m.num(y)) || val(a.out) == val(b.out))
        })
    }

    /// Unknown fractions: a yes comes with numbers that work, a no with a certificate.
    #[test]
    fn fractions_both_ways() {
        let mut r = Rng(5);
        let (mut yes, mut no) = (0, 0);
        for round in 0..3_000 {
            let mut s = Smt::new();
            let mut terms: Vec<Lin> = (0..2 + r.below(4)).map(|i| s.unknown(Range { int: i == 0, lo: None, hi: None })).collect();
            for _ in 0..r.below(3) {
                let a = terms[r.below(terms.len())].clone();
                terms.push(s.apply(5, vec![a], Range::default()));
            }
            let goals: Vec<B> = (0..2 + r.below(5)).map(|_| cond(&mut s, &mut r, &terms, 2)).collect();
            // Asked twice, with more each time: clauses of the first answer stay right.
            for goals in [&goals[..1], &goals[..]] {
                match s.check(goals, &mut || false) {
                    Answer::Yes(m) => {
                        yes += 1;
                        assert!(goals.iter().all(|&g| s.eval(&m, g)), "round {round}: model");
                    }
                    Answer::No => {
                        no += 1;
                        s.certify(goals).unwrap_or_else(|e| panic!("round {round}: {e}"));
                    }
                    Answer::Open => panic!("round {round}: open"),
                }
            }
        }
        assert!(yes > 1_000 && no > 200, "{yes} {no}");
    }

    #[test]
    fn a_wrong_clause_is_refused() {
        let mut s = Smt::new();
        let (x, y) = (s.unknown(Range::default()), s.unknown(Range::default()));
        let (a, b) = (s.lt(&x, &y), s.lt(&y, &x));
        assert!(matches!(s.check(&[a, b], &mut || false), Answer::No));
        assert!(s.certify(&[a, b]).is_ok());
        let i = s.log.iter().position(|c| matches!(&c.1, Reason::Farkas(k, _) if k.len() == 2)).unwrap();
        s.log[i].0.pop();
        s.log[i].1 = Reason::Farkas(vec![Rat::ONE], Vec::new());
        assert!(s.certify(&[a, b]).is_err());
    }
}
