//! The problem as clauses: students × seats (or groups) as Boolean variables, every rule
//! behind its own selector literal, preferences as weighted soft clauses.
//!
//! - `x[s][j]`: student `s` sits in seat `j` (seats mode) or is in group `j` (groups mode).
//! - Always: each student in exactly one slot; each seat holds at most one student; each
//!   group has exactly its size.
//! - Each rule (and each pair from a previous record, and "unused seats at the back") is
//!   written through [`satkit::encode::Guarded`] with its own selector: assuming every
//!   selector solves the problem, and on failure the failed selectors are the rules that
//!   cannot hold together.
//! - Soft clauses (weight): spread genders/levels over groups, mix desk partners, avoid
//!   last time's pairs when that is only a preference.
//!
//! The seed permutes the order in which students and slots get their variables, which
//! changes the arrangement the solver finds without changing what it means (다시 섞기).
//! The checker in [`crate::check`] reads arrangements without any of this.
#![allow(clippy::needless_range_loop)] // index loops over parallel tables read clearer here

use satkit::encode::{self, Guarded, Totalizer};
use satkit::{ClauseSink, Cnf, Lit, Var};

use crate::problem::{Mode, Problem, Rule, Strength};

/// What a selector stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// `problem.rules[i]`.
    Rule(usize),
    /// `problem.previous[i]`, when previous pairs are a hard rule.
    Previous(usize),
    /// Seats mode: unused seats only at the back.
    Fill,
}

/// The clauses and how to read them back.
pub struct Model {
    /// Hard clauses (base constraints, and every rule guarded by its selector).
    pub cnf: Cnf,
    /// `x[student][slot]`.
    pub x: Vec<Vec<Lit>>,
    /// Seats mode: the seats, `x[s][j]` is seat `seats[j]`.
    pub seats: Vec<(usize, usize)>,
    /// Selector literal of each rule.
    pub selectors: Vec<(Lit, Origin)>,
    /// Soft clauses and weights.
    pub soft: Vec<(Vec<Lit>, u64)>,
}

/// splitmix64: a small, fixed generator so a seed means the same arrangement everywhere
/// (native, wasm, any version of this crate with the same model).
pub struct Rng(u64);

impl Rng {
    /// Generator for `seed`.
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x5EA7_71A2_D00D_F00D)
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next_u64() as u128 * n as u128) >> 64) as usize
    }
    /// A random permutation of `0..n`.
    pub fn perm(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
        v
    }
}

/// Seat geometry used by the model.
struct Room {
    seats: Vec<(usize, usize)>,
    near: Vec<Vec<usize>>,
    mates: Vec<Vec<usize>>,
}

impl Room {
    fn new(p: &Problem) -> Room {
        let seats = p.layout.seats();
        let pair = p.layout.pair.max(1);
        let mut near = vec![Vec::new(); seats.len()];
        let mut mates = vec![Vec::new(); seats.len()];
        for (i, &(r, c)) in seats.iter().enumerate() {
            for (j, &(r2, c2)) in seats.iter().enumerate() {
                if i == j {
                    continue;
                }
                if r.abs_diff(r2) <= 1 && c.abs_diff(c2) <= 1 {
                    near[i].push(j);
                }
                let mate = r == r2 && if pair >= 2 { c / pair == c2 / pair } else { c.abs_diff(c2) == 1 };
                if mate {
                    mates[i].push(j);
                }
            }
        }
        Room { seats, near, mates }
    }
}

/// Values of an attribute worth balancing: at least two distinct non-empty values.
fn attribute_values(p: &Problem, level: bool) -> Vec<(String, Vec<usize>)> {
    let mut vals: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, s) in p.students.iter().enumerate() {
        let v = if level { &s.level } else { &s.gender };
        if v.is_empty() {
            continue;
        }
        match vals.iter_mut().find(|(k, _)| k == v) {
            Some((_, list)) => list.push(i),
            None => vals.push((v.clone(), vec![i])),
        }
    }
    if vals.len() < 2 { Vec::new() } else { vals }
}

/// Build the model of `p`.
pub fn build(p: &Problem) -> Model {
    let mut rng = Rng::new(p.seed);
    let n = p.students.len();
    let room = if p.mode == Mode::Seats { Some(Room::new(p)) } else { None };
    let slots = match &room {
        Some(r) => r.seats.len(),
        None => p.group_sizes.len(),
    };
    let order_s = rng.perm(n);
    let order_j = rng.perm(slots);
    let mut cnf = Cnf::new();
    let placeholder = Var::new(0).pos();
    let mut x = vec![vec![placeholder; slots]; n];
    for &s in &order_s {
        for &j in &order_j {
            x[s][j] = cnf.new_var().pos();
        }
    }
    // Base: each student exactly one slot; seats hold one student; groups their size.
    for &s in &order_s {
        let l: Vec<Lit> = order_j.iter().map(|&j| x[s][j]).collect();
        encode::exactly_one(&mut cnf, &l);
    }
    match p.mode {
        Mode::Seats => {
            for &j in &order_j {
                let l: Vec<Lit> = order_s.iter().map(|&s| x[s][j]).collect();
                encode::at_most_one(&mut cnf, &l);
            }
        }
        Mode::Groups => {
            for &j in &order_j {
                let l: Vec<Lit> = order_s.iter().map(|&s| x[s][j]).collect();
                encode::exactly_k(&mut cnf, &l, p.group_sizes[j]);
            }
            // Groups of equal size are interchangeable unless a rule names a group: the
            // i-th student (in variable order) may only use the first i+1 groups of each
            // size, which keeps one labelling of every solution (value precedence).
            if !p.rules.iter().any(|r| matches!(r, Rule::Group { .. })) {
                let mut sizes: Vec<usize> = p.group_sizes.clone();
                sizes.sort_unstable();
                sizes.dedup();
                for size in sizes {
                    let class: Vec<usize> = (0..slots).filter(|&g| p.group_sizes[g] == size).collect();
                    for (i, &s) in order_s.iter().enumerate() {
                        for (k, &g) in class.iter().enumerate() {
                            if k > i {
                                cnf.add_clause(&[!x[s][g]]);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut selectors = Vec::new();
    // Hard rules, one selector each.
    for (i, r) in p.rules.iter().enumerate() {
        let sel = cnf.new_var().pos();
        selectors.push((sel, Origin::Rule(i)));
        let mut g = Guarded::new(&mut cnf, sel);
        match (*r, &room) {
            (Rule::Apart(a, b), Some(room)) => {
                for i in 0..slots {
                    for &j in &room.near[i] {
                        g.add_clause(&[!x[a][i], !x[b][j]]);
                    }
                }
            }
            (Rule::Apart(a, b), None) => {
                for j in 0..slots {
                    g.add_clause(&[!x[a][j], !x[b][j]]);
                }
            }
            (Rule::Together(a, b), Some(room)) => {
                for (u, v) in [(a, b), (b, a)] {
                    for i in 0..slots {
                        let mut c = vec![!x[u][i]];
                        c.extend(room.mates[i].iter().map(|&j| x[v][j]));
                        g.add_clause(&c);
                    }
                }
            }
            (Rule::Together(a, b), None) => {
                for j in 0..slots {
                    g.add_clause(&[!x[a][j], x[b][j]]);
                    g.add_clause(&[!x[b][j], x[a][j]]);
                }
            }
            (Rule::Front { student, rows }, Some(room)) => {
                for (i, &(r, _)) in room.seats.iter().enumerate() {
                    if r >= rows {
                        g.add_clause(&[!x[student][i]]);
                    }
                }
            }
            (Rule::Seat { student, row, col }, Some(room)) => match room.seats.iter().position(|&s| s == (row, col)) {
                Some(i) => g.add_clause(&[x[student][i]]),
                None => g.add_clause(&[]),
            },
            (Rule::Group { student, group }, None) => {
                if group < slots {
                    g.add_clause(&[x[student][group]]);
                } else {
                    g.add_clause(&[]);
                }
            }
            // A rule for the other mode never reaches the model (problem.rs drops it).
            _ => g.add_clause(&[]),
        }
    }
    // Previous pairs as hard rules.
    if p.avoid_previous == Strength::Hard {
        for (k, pp) in p.previous.iter().enumerate() {
            let sel = cnf.new_var().pos();
            selectors.push((sel, Origin::Previous(k)));
            let mut g = Guarded::new(&mut cnf, sel);
            together_clauses(&mut g, &x, &room, slots, pp.a, pp.b, None);
        }
    }
    // Unused seats at the back.
    if let Some(room) = &room {
        let spare = room.seats.len().saturating_sub(n);
        if p.fill_front && spare > 0 {
            let mut zone = 0;
            let mut first_zone_row = p.layout.rows;
            while zone < spare && first_zone_row > 0 {
                first_zone_row -= 1;
                zone += room.seats.iter().filter(|s| s.0 == first_zone_row).count();
            }
            let must: Vec<usize> = (0..slots).filter(|&i| room.seats[i].0 < first_zone_row).collect();
            if !must.is_empty() {
                let sel = cnf.new_var().pos();
                selectors.push((sel, Origin::Fill));
                let back = n.saturating_sub(must.len());
                let mut g = Guarded::new(&mut cnf, sel);
                for &i in &must {
                    let c: Vec<Lit> = order_s.iter().map(|&s| x[s][i]).collect();
                    g.add_clause(&c);
                }
                // Implied, but CDCL cannot count: filling the front leaves only `back`
                // students for the back zone. Without this, a fixed back seat plus its
                // "짝으로" partner one over the limit is a pigeonhole the solver can
                // spend its whole budget on. `b[s]`: student s sits in the back zone.
                let b: Vec<Lit> = order_s
                    .iter()
                    .map(|&s| {
                        let bs = g.new_var().pos();
                        for i in (0..slots).filter(|&i| room.seats[i].0 >= first_zone_row) {
                            g.add_clause(&[!x[s][i], bs]);
                        }
                        bs
                    })
                    .collect();
                encode::at_most_k(&mut g, &b, back);
            }
        }
    }

    // Soft: balance or mixing, weight 1 each.
    let mut soft: Vec<(Vec<Lit>, u64)> = Vec::new();
    for (on, level) in [(p.balance_gender, false), (p.balance_level, true)] {
        if !on {
            continue;
        }
        let vals = attribute_values(p, level);
        match &room {
            None => {
                for (g, &size) in p.group_sizes.iter().enumerate() {
                    for (_, members) in &vals {
                        let (lo, hi) = bounds(members.len(), size, n);
                        let ins: Vec<Lit> = order_s.iter().filter(|s| members.contains(s)).map(|&s| x[s][g]).collect();
                        let t = Totalizer::new(&mut cnf, &ins, hi + 1, true);
                        let outs = t.outputs();
                        if lo >= 1 {
                            soft.push((vec![outs[lo - 1]], 1));
                        }
                        if hi < outs.len() {
                            soft.push((vec![!outs[hi]], 1));
                        }
                    }
                }
            }
            Some(room) => {
                for (_, members) in &vals {
                    // has[i]: seat i holds a student with this value (one direction is
                    // enough: the soft clause only pays when both are true).
                    let has: Vec<Lit> = (0..slots).map(|_| cnf.new_var().pos()).collect();
                    for &s in members {
                        for (i, &h) in has.iter().enumerate() {
                            cnf.add_clause(&[!x[s][i], h]);
                        }
                    }
                    for i in 0..slots {
                        for &j in &room.mates[i] {
                            if i < j {
                                soft.push((vec![!has[i], !has[j]], 1));
                            }
                        }
                    }
                }
            }
        }
    }
    // Soft: previous pairs, above every balance clause together.
    if p.avoid_previous == Strength::Soft && !p.previous.is_empty() {
        let w = soft.len() as u64 + 1;
        for pp in &p.previous {
            let r = cnf.new_var().pos();
            together_clauses(&mut cnf, &x, &room, slots, pp.a, pp.b, Some(r));
            soft.push((vec![!r], w));
        }
    }
    Model { cnf, x, seats: room.map(|r| r.seats).unwrap_or_default(), selectors, soft }
}

/// Clauses "a and b are not partners / not in the same group" (`then = None`), or "if
/// they are, `then` is true".
fn together_clauses<S: ClauseSink>(
    s: &mut S,
    x: &[Vec<Lit>],
    room: &Option<Room>,
    slots: usize,
    a: usize,
    b: usize,
    then: Option<Lit>,
) {
    let mut push = |c: &mut Vec<Lit>| {
        if let Some(t) = then {
            c.push(t);
        }
        s.add_clause(c);
    };
    match room {
        Some(room) => {
            for i in 0..slots {
                for &j in &room.mates[i] {
                    push(&mut vec![!x[a][i], !x[b][j]]);
                }
            }
        }
        None => {
            for j in 0..slots {
                push(&mut vec![!x[a][j], !x[b][j]]);
            }
        }
    }
}

/// Fair share of `count` students with a value in a group of `size` out of `n`:
/// `floor` and `ceil` of `count * size / n`.
pub fn bounds(count: usize, size: usize, n: usize) -> (usize, usize) {
    let num = count * size;
    (num / n, num.div_ceil(n))
}

/// Read the slot of each student from a model (`model[v]` = value of variable `v`).
pub fn slots_of(m: &Model, model: &[bool]) -> Vec<usize> {
    m.x.iter()
        .map(|row| {
            row.iter()
                .position(|l| model.get(l.var().index()).copied().unwrap_or(false) == l.is_positive())
                .unwrap_or(usize::MAX)
        })
        .collect()
}
