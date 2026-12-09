//! The model as weighted partial MaxSAT (WCNF).
//!
//! Variable `x(p, d, c)` (person, day, code) is true when person `p` has code `c` on day
//! `d`; exactly one code per cell. Counting rules (headcounts, monthly counts, fairness)
//! sit on both-direction totalizers, whose outputs are equivalent to "at least j", so one
//! soft unit clause per missing or extra unit charges exactly the units [`super::check`]
//! counts. Sequence rules are one clause per window. Days of the previous month are
//! constants folded into the clauses.

use satkit::encode::{Totalizer, exactly_one};
use satkit::{Lit, Var, Wcnf};

use super::{Model, Roster, Rule};

/// How to encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Encode hard rules (except fixed cells and shifts people cannot work) as soft
    /// clauses of this weight per unit, so a model whose hard rules contradict each other
    /// still gets the roster that breaks them least.
    pub relax: Option<u64>,
}

/// Turns a solver model back into a roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoder {
    people: usize,
    days: usize,
    codes: usize,
}

impl Decoder {
    /// Variable of person `p`, day `d`, code `c`.
    pub fn var(&self, p: usize, d: usize, c: usize) -> Var {
        Var::new(((p * self.days + d) * self.codes + c) as u32)
    }
}

#[derive(Clone, Copy)]
enum T {
    C(bool),
    L(Lit),
}

struct Enc<'m> {
    m: &'m Model,
    w: Wcnf,
    dec: Decoder,
    relax: Option<u64>,
    /// Cached "night on day d" literal per person when there are several night shifts.
    night_aux: Vec<Vec<Option<Lit>>>,
}

impl Enc<'_> {
    fn x(&self, p: usize, d: usize, c: usize) -> Lit {
        self.dec.var(p, d, c).pos()
    }

    fn prev(&self, p: usize, t: i64) -> Option<usize> {
        let prev = &self.m.people[p].prev;
        let i = prev.len() as i64 + t;
        if i >= 0 { Some(prev[i as usize]) } else { None }
    }

    /// "Person p has code c on day t".
    fn is(&mut self, p: usize, t: i64, c: usize) -> T {
        if t < 0 { T::C(self.prev(p, t) == Some(c)) } else { T::L(self.x(p, t as usize, c)) }
    }

    fn night(&mut self, p: usize, t: i64) -> T {
        if t < 0 {
            return T::C(self.prev(p, t).is_some_and(|c| self.m.is_night(c)));
        }
        let d = t as usize;
        let ns: Vec<usize> = (0..self.m.shifts.len()).filter(|&s| self.m.shifts[s].night).collect();
        match ns.len() {
            0 => T::C(false),
            1 => T::L(self.x(p, d, ns[0])),
            _ => {
                if let Some(l) = self.night_aux[p][d] {
                    return T::L(l);
                }
                let v = satkit::ClauseSink::new_var(&mut self.w).pos();
                let mut long = vec![!v];
                for &s in &ns {
                    let xs = self.x(p, d, s);
                    long.push(xs);
                    self.w.add_hard(&[!xs, v]);
                }
                self.w.add_hard(&long);
                self.night_aux[p][d] = Some(v);
                T::L(v)
            }
        }
    }

    fn not(t: T) -> T {
        match t {
            T::C(b) => T::C(!b),
            T::L(l) => T::L(!l),
        }
    }

    /// Whether `rule` is encoded as hard clauses.
    fn hard(&self, rule: Rule) -> bool {
        rule.hard && self.relax.is_none()
    }

    fn weight(&self, rule: Rule) -> u64 {
        if rule.hard { self.relax.unwrap_or(0) } else { rule.weight }
    }

    /// One clause (a disjunction) for `rule`: hard, or soft at the rule's weight.
    fn clause(&mut self, rule: Rule, terms: &[T]) {
        let mut lits = Vec::with_capacity(terms.len());
        for t in terms {
            match *t {
                T::C(true) => return,
                T::C(false) => {}
                T::L(l) => lits.push(l),
            }
        }
        if self.hard(rule) {
            self.w.add_hard(&lits);
        } else {
            let wt = self.weight(rule);
            if wt > 0 {
                self.w.add_soft(&lits, wt);
            }
        }
    }

    /// A count of `inputs` against `lo` (each missing unit costs) and `hi` (each extra
    /// unit costs), on one both-direction totalizer.
    fn count(&mut self, inputs: &[Lit], lo: Option<(usize, Rule)>, hi: Option<(usize, Rule)>) {
        let n = inputs.len();
        let mut limit = 0;
        if let Some((lo, _)) = lo {
            limit = limit.max(lo.min(n));
        }
        if let Some((hi, r)) = hi
            && hi < n
        {
            limit = limit.max(if self.hard(r) { hi + 1 } else { n });
        }
        let outs: Vec<Lit> =
            if limit == 0 { Vec::new() } else { Totalizer::new(&mut self.w, inputs, limit, true).outputs().to_vec() };
        if let Some((lo, r)) = lo {
            for j in 0..lo {
                let t = outs.get(j).map_or(T::C(false), |&o| T::L(o));
                self.clause(r, &[t]);
            }
        }
        if let Some((hi, r)) = hi
            && hi < n
        {
            if self.hard(r) {
                self.w.add_hard(&[!outs[hi]]);
            } else {
                for o in outs.iter().take(n).skip(hi) {
                    self.clause(r, &[T::L(!*o)]);
                }
            }
        }
    }
}

/// Encodes the model with hard rules hard.
pub fn encode(m: &Model) -> (Wcnf, Decoder) {
    encode_with(m, &EncodeOptions::default())
}

/// Encodes the model.
pub fn encode_with(m: &Model, opts: &EncodeOptions) -> (Wcnf, Decoder) {
    let n = m.people.len();
    let days = m.days;
    let codes = m.codes();
    let dec = Decoder { people: n, days, codes };
    let mut w = Wcnf::new();
    w.hard.reserve_vars((n * days * codes) as u32);
    let mut e = Enc { m, w, dec, relax: opts.relax, night_aux: vec![vec![None; days]; n] };
    let rules = &m.rules;
    let off = m.off();

    // One code per cell; shifts a person cannot work; fixed cells.
    for p in 0..n {
        for d in 0..days {
            let cell: Vec<Lit> = (0..codes).map(|c| e.x(p, d, c)).collect();
            exactly_one(&mut e.w, &cell);
            for &s in &m.people[p].cannot {
                e.w.add_hard(&[!cell[s]]);
            }
        }
    }
    for pin in &m.pins {
        let l = e.x(pin.who, pin.day, pin.code);
        e.w.add_hard(&[l]);
    }

    // Headcounts.
    for d in 0..days {
        for s in 0..m.shifts.len() {
            let inputs: Vec<Lit> = (0..n).filter(|&p| !m.people[p].cannot.contains(&s)).map(|p| e.x(p, d, s)).collect();
            let cov = m.cover[d][s];
            let lo = rules.cover_min.on.then_some((cov.min, rules.cover_min));
            let hi = if rules.cover_max.on { cov.max.map(|x| (x, rules.cover_max)) } else { None };
            e.count(&inputs, lo, hi);
        }
        if rules.skill.on {
            for k in &m.skill {
                let inputs: Vec<Lit> = (0..n)
                    .filter(|&p| m.people[p].grade >= k.grade && !m.people[p].cannot.contains(&k.shift))
                    .map(|p| e.x(p, d, k.shift))
                    .collect();
                e.count(&inputs, Some((k.min, rules.skill)), None);
            }
        }
    }

    // Forbidden sequences.
    if rules.forbid.on {
        for pat in &rules.patterns {
            let l = pat.len() as i64;
            for p in 0..n {
                let first = -(m.people[p].prev.len() as i64);
                for t in first..=(days as i64 - l) {
                    if t + l - 1 < 0 {
                        continue;
                    }
                    let terms: Vec<T> = (0..l).map(|i| Enc::not(e.is(p, t + i, pat[i as usize]))).collect();
                    e.clause(rules.forbid, &terms);
                }
            }
        }
    }

    // Runs: k + 1 days in a row is one violation per window.
    if rules.night_row.on {
        let k = rules.night_row_max as i64;
        for p in 0..n {
            let first = -(m.people[p].prev.len() as i64);
            for t in first..=(days as i64 - 1 - k) {
                if t + k < 0 {
                    continue;
                }
                let terms: Vec<T> = (0..=k).map(|i| Enc::not(e.night(p, t + i))).collect();
                e.clause(rules.night_row, &terms);
            }
        }
    }
    if rules.work_row.on {
        let k = rules.work_row_max as i64;
        for p in 0..n {
            let first = -(m.people[p].prev.len() as i64);
            for t in first..=(days as i64 - 1 - k) {
                if t + k < 0 {
                    continue;
                }
                let terms: Vec<T> = (0..=k).map(|i| e.is(p, t + i, off)).collect();
                e.clause(rules.work_row, &terms);
            }
        }
    }
    if rules.off_after_night.on {
        let k = rules.off_after_night_days as i64;
        for p in 0..n {
            let first = -(m.people[p].prev.len() as i64);
            for t in first..=(days as i64 - 2) {
                for j in 1..=k {
                    let u = t + j;
                    if u < 0 || u >= days as i64 {
                        continue;
                    }
                    let a = Enc::not(e.night(p, t));
                    let b = e.night(p, t + 1);
                    let c = e.is(p, u, off);
                    e.clause(rules.off_after_night, &[a, b, c]);
                }
            }
        }
    }

    // Monthly counts per person.
    for p in 0..n {
        if rules.off_count.on {
            let inputs: Vec<Lit> = (0..days).map(|d| e.x(p, d, off)).collect();
            let (lo, hi) = m.off_range(p);
            e.count(&inputs, Some((lo, rules.off_count)), Some((hi, rules.off_count)));
        }
        if rules.night_count.on && m.shifts.iter().any(|s| s.night) {
            let inputs: Vec<Lit> = (0..days)
                .filter_map(|d| match e.night(p, d as i64) {
                    T::L(l) => Some(l),
                    T::C(_) => None,
                })
                .collect();
            e.count(&inputs, None, Some((m.night_limit(p), rules.night_count)));
        }
    }

    // Requests.
    for q in &m.requests {
        if !q.hard && !rules.requests.on {
            continue;
        }
        let rule = if q.hard { Rule::hard(rules.requests.weight) } else { rules.requests };
        let l = e.x(q.who, q.day, q.code);
        e.clause(rule, &[T::L(l)]);
    }

    // Fairness (always soft).
    let bands = m.fair_bands();
    let fair = [rules.fair_nights, rules.fair_weekends, rules.fair_holidays];
    for (i, &rule) in fair.iter().enumerate() {
        if !rule.on {
            continue;
        }
        let (lo, hi) = bands[i];
        for p in 0..n {
            let inputs: Vec<Lit> = match i {
                0 => {
                    if !m.can_nights(p) {
                        continue;
                    }
                    (0..days)
                        .filter_map(|d| match e.night(p, d as i64) {
                            T::L(l) => Some(l),
                            T::C(_) => None,
                        })
                        .collect()
                }
                1 => (0..days).filter(|&d| m.is_weekend(d)).map(|d| !e.x(p, d, off)).collect(),
                _ => (0..days).filter(|&d| m.is_holiday(d)).map(|d| !e.x(p, d, off)).collect(),
            };
            e.count(&inputs, Some((lo, rule)), Some((hi, rule)));
        }
    }
    (e.w, e.dec)
}

/// The roster in a solver model (`bits[v]` is variable `v`). A cell with no true code
/// (impossible for a model of the encoding) reads as off.
pub fn decode(dec: &Decoder, bits: &[bool]) -> Roster {
    let cells = (0..dec.people)
        .map(|p| {
            (0..dec.days)
                .map(|d| {
                    (0..dec.codes)
                        .find(|&c| bits.get(dec.var(p, d, c).index()).copied().unwrap_or(false))
                        .unwrap_or(dec.codes - 1)
                })
                .collect()
        })
        .collect();
    Roster { cells }
}
