//! Model -> weighted CNF, and solver bits -> roster.
//!
//! Variable `x(p, d, s)` ("person p works shift s on day d") is
//! `1 + (p * days + d) * shifts + s`; every other variable comes after these. Exactly one
//! shift per person per day is hard. Each soft clause stands for one unit of violation, so
//! the cost of any assignment that satisfies the hard clauses equals the weighted violation
//! count that [`crate::check`] computes from the decoded roster (counters are built in both
//! directions wherever a soft clause reads them, so no counter output can be "lazy").
//!
//! Cardinalities use totalizers (Bailleux and Boufkhad 2003) cut at the largest bound a rule
//! asks about, over the smaller side of a shift set (counting "OFF" instead of "D, E or N").

use alloc::vec;
use alloc::vec::Vec;

use crate::model::{Days, Kind, MAX_LITS, Mask, Model, ModelError, Rule, err};
use crate::roster::Roster;
use crate::wcnf::Wcnf;

/// Maps solver variables back to roster cells, and soft clauses back to rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoder {
    people: usize,
    days: u32,
    shifts: usize,
    num_vars: u32,
    soft_rule: Vec<u32>,
}

impl Decoder {
    /// DIMACS variable of "person `p` works shift `s` on day index `d` (from 0)".
    pub fn var(&self, p: usize, d: u32, s: usize) -> i32 {
        cell_var(self.days, self.shifts, p, d, s)
    }

    /// Variables in the instance.
    pub fn num_vars(&self) -> u32 {
        self.num_vars
    }

    /// Variables that are roster cells (`1..=cell_vars()`).
    pub fn cell_vars(&self) -> u32 {
        (self.people * self.days as usize * self.shifts) as u32
    }

    /// The rule (index into [`Model::rules`]) soft clause `i` belongs to.
    pub fn soft_rule(&self, i: usize) -> Option<usize> {
        self.soft_rule.get(i).map(|&r| r as usize)
    }
}

fn cell_var(days: u32, shifts: usize, p: usize, d: u32, s: usize) -> i32 {
    (1 + (p * days as usize + d as usize) * shifts + s) as i32
}

/// Solver bits do not give exactly one shift for some cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// Person index.
    pub person: usize,
    /// Day index (from 0).
    pub day: u32,
    /// How many shifts were true (0 or more than 1).
    pub shifts_true: usize,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "person {} day {}: {} shifts true (expected exactly 1)", self.person, self.day + 1, self.shifts_true)
    }
}

/// Read the roster out of a solver assignment: `bits[v - 1]` is the value of variable `v`
/// (variables past `bits.len()` count as false). Only cell variables are read.
pub fn decode(dec: &Decoder, bits: &[bool]) -> Result<Roster, DecodeError> {
    let mut r = Roster::new(dec.people, dec.days, 0);
    for p in 0..dec.people {
        for d in 0..dec.days {
            let mut found = None;
            let mut n = 0;
            for s in 0..dec.shifts {
                let v = dec.var(p, d, s) as usize;
                if bits.get(v - 1).copied().unwrap_or(false) {
                    n += 1;
                    found = Some(s);
                }
            }
            match (n, found) {
                (1, Some(s)) => r.set(p, d, s),
                _ => return Err(DecodeError { person: p, day: d, shifts_true: n }),
            }
        }
    }
    Ok(r)
}

/// The assignment of the cell variables that spells `roster` (`bits[v - 1]` for the cell
/// variables `v`): use it as solver assumptions to pin cells or to warm-start.
pub fn roster_bits(dec: &Decoder, roster: &Roster) -> Vec<bool> {
    let mut bits = vec![false; dec.cell_vars() as usize];
    for p in 0..dec.people.min(roster.people()) {
        for d in 0..dec.days.min(roster.days()) {
            let s = roster.get(p, d);
            if s < dec.shifts {
                bits[dec.var(p, d, s) as usize - 1] = true;
            }
        }
    }
    bits
}

/// Encode a model as weighted partial MaxSAT. Hard rules become hard clauses; a soft rule
/// with weight `w` becomes soft clauses of weight `w`, one per unit of violation.
pub fn encode(m: &Model) -> Result<(Wcnf, Decoder), ModelError> {
    m.validate()?;
    let mut e = Enc::new(m);
    e.cells();
    for (i, r) in m.rules.iter().enumerate() {
        if e.over {
            break;
        }
        if r.weight == Some(0) {
            continue;
        }
        e.rule = i as u32;
        e.encode_rule(r);
    }
    if e.over {
        return Err(err("", alloc::format!("모델이 너무 커서 식({MAX_LITS} 리터럴 이하)으로 바꿀 수 없습니다")));
    }
    e.w.num_vars = e.nv;
    let dec = Decoder {
        people: m.people.len(),
        days: m.days,
        shifts: m.shifts.len(),
        num_vars: e.nv,
        soft_rule: e.soft_rule,
    };
    Ok((e.w, dec))
}

/// A literal that may be a constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tri {
    True,
    False,
    Lit(i32),
}

impl Tri {
    fn not(self) -> Tri {
        match self {
            Tri::True => Tri::False,
            Tri::False => Tri::True,
            Tri::Lit(l) => Tri::Lit(-l),
        }
    }
}

/// A clause under construction: literals plus "already satisfied by a constant".
struct Cl {
    lits: Vec<i32>,
    sat: bool,
}

impl Cl {
    fn new() -> Cl {
        Cl { lits: Vec::new(), sat: false }
    }
    fn tri(&mut self, t: Tri) -> &mut Cl {
        match t {
            Tri::True => self.sat = true,
            Tri::False => {}
            Tri::Lit(l) => self.lits.push(l),
        }
        self
    }
}

/// A counter of how many items are "in" a shift set: a totalizer over one literal per item,
/// on the side (set or complement) that is cheaper. `outs[j]` relates to "at least j + 1
/// inputs true"; on the complement side the value is `n - inputs true`.
struct Counter {
    outs: Vec<i32>,
    inputs: usize,
    n: usize,
    neg: bool,
}

impl Counter {
    fn raw_ge(&self, j: usize) -> Tri {
        if j == 0 {
            Tri::True
        } else if j > self.inputs {
            Tri::False
        } else {
            Tri::Lit(self.outs[j - 1])
        }
    }

    /// "value >= k".
    fn ge(&self, k: usize) -> Tri {
        if k == 0 {
            Tri::True
        } else if k > self.n {
            Tri::False
        } else if !self.neg {
            self.raw_ge(k)
        } else {
            self.raw_ge(self.n - k + 1).not()
        }
    }
}

struct Enc<'m> {
    m: &'m Model,
    nv: u32,
    w: Wcnf,
    soft_rule: Vec<u32>,
    false_var: Option<i32>,
    all: Mask,
    rule: u32,
    /// The encoding passed [`MAX_LITS`]; clauses are no longer stored.
    over: bool,
}

impl<'m> Enc<'m> {
    fn new(m: &'m Model) -> Enc<'m> {
        let cells = (m.people.len() * m.days as usize * m.shifts.len()) as u32;
        Enc {
            m,
            nv: cells,
            w: Wcnf::default(),
            soft_rule: Vec::new(),
            false_var: None,
            all: m.all_mask(),
            rule: u32::MAX,
            over: false,
        }
    }

    fn fresh(&mut self) -> i32 {
        self.nv += 1;
        self.nv as i32
    }

    fn x(&self, p: usize, d: u32, s: usize) -> i32 {
        cell_var(self.m.days, self.m.shifts.len(), p, d, s)
    }

    /// Add a clause, hard (`weight == None`) or soft. Constants and repeated literals are
    /// simplified; a tautology is dropped; an empty clause becomes a clause over a variable
    /// that is fixed false.
    fn emit(&mut self, mut c: Cl, weight: Option<u64>) {
        if c.sat {
            return;
        }
        c.lits.sort_unstable_by_key(|l| (l.unsigned_abs(), *l));
        c.lits.dedup();
        if c.lits.windows(2).any(|w| w[0] == -w[1]) {
            return;
        }
        if c.lits.is_empty() {
            let f = match self.false_var {
                Some(f) => f,
                None => {
                    let f = self.fresh();
                    self.w.hard.push(&[-f]);
                    self.false_var = Some(f);
                    f
                }
            };
            c.lits.push(f);
        }
        if !self.room(c.lits.len()) {
            return;
        }
        match weight {
            None => self.w.hard.push(&c.lits),
            Some(w) => {
                self.w.soft.push(&c.lits);
                self.w.weights.push(w);
                self.soft_rule.push(self.rule);
            }
        }
    }

    /// Room for `n` more literals under [`MAX_LITS`].
    fn room(&mut self, n: usize) -> bool {
        if self.w.hard.num_lits() + self.w.soft.num_lits() + n > MAX_LITS {
            self.over = true;
        }
        !self.over
    }

    fn hard(&mut self, lits: &[i32]) {
        if self.room(lits.len()) {
            self.w.hard.push(lits);
        }
    }

    /// The shift of person `p` on day `d` (negative = history) is in `mask`, as a
    /// disjunction added to `c`. Days before the known history must not be asked about.
    fn in_set(&self, c: &mut Cl, p: usize, d: i64, mask: Mask) {
        if d < 0 {
            let h = &self.m.people[p].history;
            let s = h[(h.len() as i64 + d) as usize];
            if mask >> s & 1 == 1 {
                c.sat = true;
            }
            return;
        }
        let d = d as u32;
        let mask = mask & self.all;
        let comp = self.all & !mask;
        if mask == 0 {
            return;
        }
        if comp == 0 {
            c.sat = true;
            return;
        }
        if comp.count_ones() == 1 && mask.count_ones() > 1 {
            // Exactly one shift per day: "in mask" is "not the one other shift".
            c.lits.push(-self.x(p, d, comp.trailing_zeros() as usize));
            return;
        }
        let mut b = mask;
        while b != 0 {
            let s = b.trailing_zeros() as usize;
            b &= b - 1;
            c.lits.push(self.x(p, d, s));
        }
    }

    fn not_in(&self, c: &mut Cl, p: usize, d: i64, mask: Mask) {
        self.in_set(c, p, d, self.all & !mask);
    }

    // ------------------------------------------------------------------ cells

    fn cells(&mut self) {
        let ns = self.m.shifts.len();
        for p in 0..self.m.people.len() {
            for d in 0..self.m.days {
                let xs: Vec<i32> = (0..ns).map(|s| self.x(p, d, s)).collect();
                self.hard(&xs);
                if ns <= 6 {
                    for i in 0..ns {
                        for j in i + 1..ns {
                            self.hard(&[-xs[i], -xs[j]]);
                        }
                    }
                } else {
                    // Sequential at-most-one (Sinz 2005).
                    let mut prev = 0;
                    for (i, &x) in xs.iter().enumerate() {
                        if i + 1 == ns {
                            self.hard(&[-x, -prev]);
                            break;
                        }
                        let s = self.fresh();
                        self.hard(&[-x, s]);
                        if i > 0 {
                            self.hard(&[-prev, s]);
                            self.hard(&[-x, -prev]);
                        }
                        prev = s;
                    }
                }
                let cannot = self.m.people[p].cannot;
                for (s, &x) in xs.iter().enumerate() {
                    if cannot >> s & 1 == 1 {
                        self.hard(&[-x]);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ counters

    /// Totalizer over `inputs` with outputs "at least 1" .. "at least limit"; `up` adds
    /// "count >= j => out[j-1]", `down` adds "out[j-1] => count >= j".
    fn totalizer(&mut self, inputs: &[i32], limit: usize, up: bool, down: bool) -> Vec<i32> {
        if inputs.is_empty() || limit == 0 {
            return Vec::new();
        }
        if inputs.len() == 1 {
            return vec![inputs[0]];
        }
        let mid = inputs.len() / 2;
        let lo = self.totalizer(&inputs[..mid], limit, up, down);
        let ro = self.totalizer(&inputs[mid..], limit, up, down);
        let want = inputs.len().min(limit);
        let o: Vec<i32> = (0..want).map(|_| self.fresh()).collect();
        if up {
            for a in 0..=lo.len() {
                for b in 0..=ro.len() {
                    let sum = a + b;
                    if sum == 0 || sum > want {
                        continue;
                    }
                    let mut c = Vec::with_capacity(3);
                    if a > 0 {
                        c.push(-lo[a - 1]);
                    }
                    if b > 0 {
                        c.push(-ro[b - 1]);
                    }
                    c.push(o[sum - 1]);
                    self.hard(&c);
                }
            }
        }
        if down {
            for a in 0..=lo.len() {
                for b in 0..=ro.len() {
                    let sum = a + b + 1;
                    if sum > want {
                        continue;
                    }
                    let mut c = Vec::with_capacity(3);
                    if a < lo.len() {
                        c.push(lo[a]);
                    }
                    if b < ro.len() {
                        c.push(ro[b]);
                    }
                    c.push(-o[sum - 1]);
                    self.hard(&c);
                }
            }
        }
        o
    }

    /// A counter of `items` (one list of cell literals per item for the set side, one for the
    /// complement side) that answers `ge(k)` for `k` in `kmin..=kmax`. `sound`: a true
    /// `ge(k)` forces the count; `complete`: the count forces `ge(k)` true.
    fn counter(
        &mut self,
        set_side: &[Vec<i32>],
        comp_side: &[Vec<i32>],
        kmin: usize,
        kmax: usize,
        sound: bool,
        complete: bool,
    ) -> Counter {
        let n = set_side.len();
        let kmin = kmin.max(1);
        let kmax = kmax.min(n);
        let per = |side: &[Vec<i32>]| side.first().map_or(0, |v| v.len());
        // Outputs each side needs, and a rough clause count to choose the cheaper one.
        let lim_set = kmax;
        let lim_comp = (n + 1).saturating_sub(kmin);
        let est = |per: usize, lim: usize| {
            if per == 0 { 0 } else { n * lim + if per > 1 { n * (per + 1) } else { 0 } }
        };
        let neg = est(per(comp_side), lim_comp) < est(per(set_side), lim_set);
        let (side, limit) = if neg { (comp_side, lim_comp) } else { (set_side, lim_set) };
        let (up, down) = if neg { (sound, complete) } else { (complete, sound) };
        if per(side) == 0 || n == 0 || kmin > kmax {
            return Counter { outs: Vec::new(), inputs: 0, n, neg };
        }
        let mut inputs = Vec::with_capacity(n);
        for item in side {
            if item.len() == 1 {
                inputs.push(item[0]);
            } else {
                // y <-> (l1 or l2 or ...); at most one of them is true.
                let y = self.fresh();
                let mut c = Vec::with_capacity(item.len() + 1);
                c.push(-y);
                c.extend_from_slice(item);
                self.hard(&c);
                for &l in item {
                    self.hard(&[-l, y]);
                }
                inputs.push(y);
            }
        }
        let outs = self.totalizer(&inputs, limit, up, down);
        Counter { outs, inputs: inputs.len(), n, neg }
    }

    /// Cell literals of `mask` and of its complement for person `p` on day `d`.
    fn sides(&self, p: usize, d: u32, mask: Mask) -> (Vec<i32>, Vec<i32>) {
        let mut a = Vec::new();
        let mut b = Vec::new();
        for s in 0..self.m.shifts.len() {
            if mask >> s & 1 == 1 {
                a.push(self.x(p, d, s));
            } else {
                b.push(self.x(p, d, s));
            }
        }
        (a, b)
    }

    /// `min <= value <= max` over the counted items, hard or one soft clause per unit.
    fn bounds(
        &mut self,
        set_side: &[Vec<i32>],
        comp_side: &[Vec<i32>],
        min: u32,
        max: Option<u32>,
        weight: Option<u64>,
    ) {
        let n = set_side.len();
        let min = min as usize;
        let max = max.map(|x| x as usize).filter(|&x| x < n);
        if min == 0 && max.is_none() {
            return;
        }
        match weight {
            None => {
                let kmin = if min > 0 { min } else { max.map_or(usize::MAX, |x| x + 1) };
                let kmax = max.map_or(min, |x| (x + 1).max(min));
                let c = self.counter(set_side, comp_side, kmin, kmax, min > 0, max.is_some());
                if min > 0 {
                    let mut cl = Cl::new();
                    cl.tri(c.ge(min));
                    self.emit(cl, None);
                }
                if let Some(x) = max {
                    let mut cl = Cl::new();
                    cl.tri(c.ge(x + 1).not());
                    self.emit(cl, None);
                }
            }
            Some(_) => {
                let kmax = if max.is_some() { n } else { min };
                let c = self.counter(set_side, comp_side, 1, kmax, true, true);
                for j in 1..=min {
                    let mut cl = Cl::new();
                    cl.tri(c.ge(j));
                    self.emit(cl, weight);
                }
                if let Some(x) = max {
                    for j in x + 1..=n {
                        let mut cl = Cl::new();
                        cl.tri(c.ge(j).not());
                        self.emit(cl, weight);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------ rules

    fn known(&self, p: usize) -> i64 {
        -(self.m.people[p].history.len() as i64)
    }

    fn encode_rule(&mut self, r: &Rule) {
        let m = self.m;
        let days = m.days as i64;
        let weight = r.weight;
        match &r.kind {
            Kind::Cover { shifts, min, max, days: sel } => {
                for d in 0..m.days {
                    if !m.selects(sel, d) {
                        continue;
                    }
                    let mut a = Vec::new();
                    let mut b = Vec::new();
                    for p in 0..m.people.len() {
                        if m.applies(r, p) {
                            let (x, y) = self.sides(p, d, *shifts);
                            a.push(x);
                            b.push(y);
                        }
                    }
                    self.bounds(&a, &b, *min, *max, weight);
                }
            }
            Kind::Count { shifts, min, max, days: sel } => {
                for p in 0..m.people.len() {
                    if !m.applies(r, p) {
                        continue;
                    }
                    let mut a = Vec::new();
                    let mut b = Vec::new();
                    for d in 0..m.days {
                        if m.selects(sel, d) {
                            let (x, y) = self.sides(p, d, *shifts);
                            a.push(x);
                            b.push(y);
                        }
                    }
                    self.bounds(&a, &b, *min, *max, weight);
                }
            }
            Kind::Forbid { pattern } => {
                let len = pattern.len() as i64;
                for p in 0..m.people.len() {
                    if !m.applies(r, p) {
                        continue;
                    }
                    let mut t = self.known(p).max(1 - len);
                    while t + len <= days {
                        let mut c = Cl::new();
                        for (i, &set) in pattern.iter().enumerate() {
                            self.not_in(&mut c, p, t + i as i64, set);
                        }
                        self.emit(c, weight);
                        t += 1;
                    }
                }
            }
            Kind::MaxRun { shifts, max } => {
                let k = *max as i64;
                for p in 0..m.people.len() {
                    if !m.applies(r, p) {
                        continue;
                    }
                    // Windows of k + 1 days that end inside the period.
                    let mut t = self.known(p).max(-k);
                    while t + k < days {
                        let mut c = Cl::new();
                        for i in 0..=k {
                            self.not_in(&mut c, p, t + i, *shifts);
                        }
                        self.emit(c, weight);
                        t += 1;
                    }
                }
            }
            Kind::RestAfter { shifts, rest, rest_days } => {
                let len = *rest_days as i64;
                for p in 0..m.people.len() {
                    if !m.applies(r, p) {
                        continue;
                    }
                    // A block ends on day d (d in the set, d + 1 not); rest days d+1 .. d+len.
                    let mut d = self.known(p).max(-len);
                    while d + 1 < days {
                        for i in 1..=len {
                            let e = d + i;
                            if e < 0 || e >= days {
                                continue;
                            }
                            let mut c = Cl::new();
                            self.not_in(&mut c, p, d, *shifts);
                            self.in_set(&mut c, p, d + 1, *shifts);
                            self.in_set(&mut c, p, e, *rest);
                            self.emit(c, weight);
                        }
                        d += 1;
                    }
                }
            }
            Kind::Request { who, day, shifts, want } => {
                let mut c = Cl::new();
                if *want {
                    self.in_set(&mut c, *who, *day as i64 - 1, *shifts);
                } else {
                    self.not_in(&mut c, *who, *day as i64 - 1, *shifts);
                }
                self.emit(c, weight);
            }
            Kind::Fair { shifts, days: sel } => self.fair(r, *shifts, sel),
        }
    }

    /// Spread (most minus fewest) of each group member's count, one soft clause per unit:
    /// `hi[j]` <-> someone has at least j, `lo[j]` <-> everyone has at least j, and
    /// "hi[j] -> lo[j]" is violated exactly for min < j <= max.
    fn fair(&mut self, r: &Rule, mask: Mask, sel: &Days) {
        let m = self.m;
        let group: Vec<usize> = (0..m.people.len()).filter(|&p| m.applies(r, p)).collect();
        let sel_days: Vec<u32> = (0..m.days).filter(|&d| m.selects(sel, d)).collect();
        let n = sel_days.len();
        if group.len() < 2 || n == 0 {
            return;
        }
        let mut counters = Vec::with_capacity(group.len());
        for &p in &group {
            let mut a = Vec::new();
            let mut b = Vec::new();
            for &d in &sel_days {
                let (x, y) = self.sides(p, d, mask);
                a.push(x);
                b.push(y);
            }
            counters.push(self.counter(&a, &b, 1, n, true, true));
        }
        // All counters picked the same side (same set sizes); the spread is the same on
        // either side. A side with no literals counts a constant: no spread.
        if counters.iter().all(|c| c.inputs == 0) {
            return;
        }
        for j in 1..=n {
            let outs: Vec<Tri> = counters.iter().map(|c| c.raw_ge(j)).collect();
            let hi = self.fresh();
            let lo = self.fresh();
            let mut any = Cl::new();
            any.tri(Tri::Lit(-hi));
            let mut every = Cl::new();
            every.tri(Tri::Lit(lo));
            for &o in &outs {
                let mut c = Cl::new();
                c.tri(o.not()).tri(Tri::Lit(hi));
                self.emit(c, None);
                let mut c = Cl::new();
                c.tri(Tri::Lit(-lo)).tri(o);
                self.emit(c, None);
                any.tri(o);
                every.tri(o.not());
            }
            self.emit(any, None);
            self.emit(every, None);
            let mut c = Cl::new();
            c.tri(Tri::Lit(-hi)).tri(Tri::Lit(lo));
            self.emit(c, r.weight);
        }
    }
}
