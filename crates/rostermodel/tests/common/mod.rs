#![allow(dead_code)] // each test file uses a different part

//! Shared test helpers: a seeded random model generator, brute force over every roster, and
//! the workspace MaxSAT solver (satkit, a dev-dependency only) to solve encodings.

use std::time::{Duration, Instant};

use rostermodel::{Days, Kind, Mask, Model, Person, Roster, Rule, Shift, Wcnf, score};
use satkit::maxsat::{self, Hooks, MaxSatResult, Options};

/// xorshift64*: small, seeded, reproducible.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

/// Shape of the random models.
#[derive(Clone, Copy)]
pub struct Shape {
    pub people: (u64, u64),
    pub days: (u64, u64),
    pub shifts: (u64, u64),
    pub rules: (u64, u64),
    /// Largest number of roster cells' assignments allowed (shifts ^ (people * days)); 0 = any.
    pub max_rosters: u64,
}

pub const SMALL: Shape = Shape { people: (1, 3), days: (1, 6), shifts: (2, 4), rules: (1, 7), max_rosters: 4096 };
pub const MEDIUM: Shape = Shape { people: (4, 8), days: (5, 10), shifts: (3, 5), rules: (4, 12), max_rosters: 0 };

fn rand_set(rng: &mut Rng, ns: usize) -> Mask {
    loop {
        let m = rng.next() & ((1u64 << ns) - 1);
        if m != 0 {
            return m;
        }
    }
}

fn rand_days(rng: &mut Rng, days: u32) -> Days {
    match rng.below(7) {
        0 => Days::Weekdays,
        1 => Days::Weekend,
        2 => Days::Holidays,
        3 => Days::WeekendOrHoliday,
        4 => {
            let mut l: Vec<u32> = (1..=days).filter(|_| rng.chance(1, 2)).collect();
            l.dedup();
            Days::List(l)
        }
        _ => Days::All,
    }
}

/// A random valid model of the given shape: every rule kind, hard and soft, filters,
/// history, holidays, cannot lists.
pub fn random_model(rng: &mut Rng, shape: Shape) -> Model {
    loop {
        let np = rng.range(shape.people.0, shape.people.1) as usize;
        let nd = rng.range(shape.days.0, shape.days.1) as u32;
        let ns = rng.range(shape.shifts.0, shape.shifts.1) as usize;
        if shape.max_rosters > 0 && (ns as f64).powi((np * nd as usize) as i32) > shape.max_rosters as f64 {
            continue;
        }
        let shifts: Vec<Shift> = (0..ns)
            .map(|i| Shift {
                id: ["D", "E", "N", "O", "V", "X"][i].to_string(),
                name: format!("근무{i}"),
                work: i + 1 < ns || rng.chance(1, 4),
            })
            .collect();
        let grades = ["경력", "신규"];
        let people: Vec<Person> = (0..np)
            .map(|i| Person {
                name: format!("사람{i}"),
                grades: grades.iter().filter(|_| rng.chance(1, 2)).map(|g| g.to_string()).collect(),
                cannot: if rng.chance(1, 6) { rand_set(rng, ns) & !1 } else { 0 },
                history: (0..rng.below(4)).map(|_| rng.below(ns as u64) as u8).collect(),
            })
            .collect();
        let holidays: Vec<u32> = (1..=nd).filter(|_| rng.chance(1, 5)).collect();
        let mut m = Model { days: nd, first_weekday: rng.below(7) as u8, holidays, shifts, people, rules: Vec::new() };
        let nr = rng.range(shape.rules.0, shape.rules.1);
        for _ in 0..nr {
            let weight = match rng.below(5) {
                0 | 1 => None,
                2 => Some(rng.range(1, 3)),
                3 => Some(rng.range(1, 10)),
                _ => Some(if rng.chance(1, 8) { 0 } else { 1 }),
            };
            let n_hi = np as u64;
            let kind = match rng.below(7) {
                0 => {
                    let min = rng.below(n_hi + 1) as u32;
                    let max = if rng.chance(1, 2) { Some(min + rng.below(n_hi + 1 - min as u64) as u32) } else { None };
                    Kind::Cover { shifts: rand_set(rng, ns), min, max, days: rand_days(rng, nd) }
                }
                1 => Kind::Forbid { pattern: (0..rng.range(1, 3)).map(|_| rand_set(rng, ns)).collect() },
                2 => Kind::MaxRun { shifts: rand_set(rng, ns), max: rng.below(3) as u32 },
                3 => Kind::RestAfter {
                    shifts: rand_set(rng, ns),
                    rest: rand_set(rng, ns),
                    rest_days: rng.range(1, 3) as u32,
                },
                4 => {
                    let min = rng.below(nd as u64 + 1) as u32;
                    let max =
                        if rng.chance(2, 3) { Some(min + rng.below(nd as u64 + 1 - min as u64) as u32) } else { None };
                    Kind::Count { shifts: rand_set(rng, ns), min, max, days: rand_days(rng, nd) }
                }
                5 => Kind::Request {
                    who: rng.below(np as u64) as usize,
                    day: rng.range(1, nd as u64) as u32,
                    shifts: rand_set(rng, ns),
                    want: rng.chance(2, 3),
                },
                _ => Kind::Fair { shifts: rand_set(rng, ns), days: rand_days(rng, nd) },
            };
            let people = if rng.chance(1, 4) {
                let l: Vec<usize> = (0..np).filter(|_| rng.chance(1, 2)).collect();
                Some(l)
            } else {
                None
            };
            let grade = if rng.chance(1, 5) { Some(grades[rng.below(2) as usize].to_string()) } else { None };
            let label = if rng.chance(1, 4) { Some(format!("규칙{}", m.rules.len())) } else { None };
            m.rules.push(Rule { kind, weight, label, people, grade });
        }
        m.validate().expect("generator makes valid models");
        return m;
    }
}

/// Every roster of the model, in order (the first cell changes fastest).
pub fn for_each_roster(m: &Model, mut f: impl FnMut(&Roster)) {
    let np = m.people.len();
    let nd = m.days;
    let ns = m.shifts.len();
    let mut r = Roster::new(np, nd, 0);
    let cells = np * nd as usize;
    loop {
        f(&r);
        let mut i = 0;
        loop {
            if i == cells {
                return;
            }
            let (p, d) = (i / nd as usize, (i % nd as usize) as u32);
            let s = r.get(p, d) + 1;
            if s < ns {
                r.set(p, d, s);
                break;
            }
            r.set(p, d, 0);
            i += 1;
        }
    }
}

/// Smallest cost over every roster that keeps the hard rules (`None`: no such roster).
pub fn brute_min(m: &Model) -> Option<u64> {
    let mut best: Option<u64> = None;
    for_each_roster(m, |r| {
        let (hard, cost) = score(m, r).unwrap();
        if hard == 0 && best.is_none_or(|b| cost < b) {
            best = Some(cost);
        }
    });
    best
}

/// A random roster of the model.
pub fn random_roster(rng: &mut Rng, m: &Model) -> Roster {
    let mut r = Roster::new(m.people.len(), m.days, 0);
    for p in 0..m.people.len() {
        for d in 0..m.days {
            r.set(p, d, rng.below(m.shifts.len() as u64) as usize);
        }
    }
    r
}

/// The instance in satkit's types, with extra hard clauses.
pub fn to_satkit(w: &Wcnf, extra: &[Vec<i32>]) -> satkit::Wcnf {
    let mut s = satkit::Wcnf::new();
    for c in w.hard.iter() {
        s.add_hard(&satkit::lits(c));
    }
    for c in extra {
        s.add_hard(&satkit::lits(c));
    }
    for (wt, c) in w.soft_iter() {
        s.add_soft(&satkit::lits(c), wt);
    }
    s
}

/// Solve with satkit's MaxSAT; `limit` stops the search (anytime result).
pub fn solve(w: &Wcnf, extra: &[Vec<i32>], limit: Option<Duration>) -> MaxSatResult {
    let s = to_satkit(w, extra);
    let start = Instant::now();
    let mut stop = move || limit.is_some_and(|l| start.elapsed() > l);
    let mut hooks = Hooks { terminate: Some(&mut stop), improved: None };
    maxsat::solve(&s, &Options::default(), &mut hooks)
}

/// Unit clauses that pin every cell to `roster`.
pub fn pin(dec: &rostermodel::Decoder, m: &Model, roster: &Roster) -> Vec<Vec<i32>> {
    let mut out = Vec::new();
    for p in 0..m.people.len() {
        for d in 0..m.days {
            for s in 0..m.shifts.len() {
                let v = dec.var(p, d, s);
                out.push(vec![if roster.get(p, d) == s { v } else { -v }]);
            }
        }
    }
    out
}

/// Roster from rows of one-letter shift ids, e.g. `["DDN", "NOO"]`.
pub fn roster_from(m: &Model, rows: &[&str]) -> Roster {
    let mut r = Roster::new(m.people.len(), m.days, 0);
    assert_eq!(rows.len(), m.people.len());
    for (p, row) in rows.iter().enumerate() {
        let ids: Vec<char> = row.chars().filter(|c| !c.is_whitespace()).collect();
        assert_eq!(ids.len(), m.days as usize, "row {row}");
        for (d, c) in ids.iter().enumerate() {
            let s = m.shift_index(&c.to_string()).unwrap_or_else(|| panic!("shift {c}"));
            r.set(p, d as u32, s);
        }
    }
    r
}

/// The largest cost any assignment that satisfies the hard clauses (and `extra`) can have:
/// MaxSAT on the instance where each soft clause gets an indicator "this clause is false"
/// that is rewarded. Equal to the smallest cost exactly when no counter output can be lazy.
pub fn max_cost(w: &Wcnf, extra: &[Vec<i32>]) -> Option<u64> {
    let mut s = satkit::Wcnf::new();
    for c in w.hard.iter() {
        s.add_hard(&satkit::lits(c));
    }
    for c in extra {
        s.add_hard(&satkit::lits(c));
    }
    let base = w.num_vars as i32;
    for (i, c) in w.soft.iter().enumerate() {
        let v = base + 1 + i as i32;
        for &l in c {
            s.add_hard(&satkit::lits(&[-v, -l]));
        }
        s.add_soft(&satkit::lits(&[v]), w.weights[i]);
    }
    let r = maxsat::solve(&s, &Options::default(), &mut Hooks::default());
    r.cost.map(|c| w.total_weight() - c)
}
