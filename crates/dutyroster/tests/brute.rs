//! The page's settings through `rostermodel`, against the product's own checker (the test
//! oracle in `oracle/`), by brute force: on thousands of small random models the MaxSAT
//! optimum of the engine's encoding equals the least oracle cost over every roster
//! (strict: hard rules hard; relaxed: hard rules as heavy soft clauses), the engine's
//! checker agrees with the oracle roster by roster, the decoded roster costs exactly what
//! the solver says, and the model survives a JSON round trip.

mod oracle;

use dutyroster::model::{
    Cover, EncodeOptions, Model, Person, Pin, Request, Roster, Rule, Rules, Shift, SkillReq, check, decode,
    encode_with, model_from_json, model_to_json,
};
use satkit::maxsat::{self, Hooks, Options, Outcome};
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

fn rule(r: &mut Rng) -> Rule {
    Rule { on: r.chance(70), hard: r.chance(35), weight: 1 + r.below(5) as u64 }
}

/// A random model; `large` ones are too big to enumerate (for roster-by-roster checks).
fn random_model(r: &mut Rng, large: bool) -> Model {
    let nshifts = if large { 1 + r.below(3) } else { 1 + r.below(2) };
    let codes = nshifts + 1;
    // keep the search space small enough to enumerate
    let max_cells = if large {
        200
    } else if codes == 2 {
        12
    } else {
        8
    };
    let people = if large { 1 + r.below(8) } else { 1 + r.below(3) };
    let days = if large { 1 + r.below(21) } else { 2 + r.below(4) }.min(max_cells / people).max(1);
    let shifts: Vec<Shift> = (0..nshifts)
        .map(|i| Shift {
            code: ["D", "N", "E"][i].into(),
            name: ["낮", "밤", "저녁"][i].into(),
            night: i == 1 || r.chance(30),
        })
        .collect();
    let grades = vec![String::from("신규"), String::from("숙련")];
    let people: Vec<Person> = (0..people)
        .map(|i| {
            let mut cannot = Vec::new();
            if r.chance(20) {
                cannot.push(r.below(nshifts));
            }
            let prev: Vec<usize> = (0..r.below(if large { 8 } else { 4 })).map(|_| r.below(codes)).collect();
            Person {
                name: format!("p{i}"),
                grade: r.below(2),
                cannot,
                prev,
                off_min: if r.chance(20) { Some(r.below(days + 1)) } else { None },
                off_max: if r.chance(20) { Some(r.below(days + 1)) } else { None },
                night_max: if r.chance(20) { Some(r.below(days + 1)) } else { None },
            }
        })
        .collect();
    let n = people.len();
    let cover: Vec<Vec<Cover>> = (0..days)
        .map(|_| {
            (0..nshifts)
                .map(|_| {
                    let min = r.below(n + 2);
                    let max = if r.chance(50) { Some(r.below(n + 1)) } else { None };
                    Cover { min, max }
                })
                .collect()
        })
        .collect();
    let skill = if r.chance(40) {
        vec![SkillReq { shift: r.below(nshifts), grade: r.below(2), min: 1 + r.below(2) }]
    } else {
        vec![]
    };
    let mut patterns: Vec<Vec<usize>> = Vec::new();
    for _ in 0..r.below(3) {
        let len = 2 + r.below(2);
        let p: Vec<usize> = (0..len).map(|_| r.below(codes)).collect();
        if !patterns.contains(&p) {
            patterns.push(p);
        }
    }
    let mut requests: Vec<Request> = Vec::new();
    for _ in 0..r.below(if large { 8 } else { 3 }) {
        let q = Request { who: r.below(n), day: r.below(days), code: r.below(codes), hard: r.chance(30) };
        requests.retain(|x| !(x.who == q.who && x.day == q.day));
        requests.push(q);
    }
    let mut pins: Vec<Pin> = Vec::new();
    for _ in 0..r.below(if large { 5 } else { 2 }) {
        let q = Pin { who: r.below(n), day: r.below(days), code: r.below(codes) };
        pins.retain(|x| !(x.who == q.who && x.day == q.day));
        pins.push(q);
    }
    let soft = |r: &mut Rng| Rule { on: r.chance(60), hard: false, weight: 1 + r.below(4) as u64 };
    let rules = Rules {
        cover_min: rule(r),
        cover_max: rule(r),
        skill: rule(r),
        forbid: rule(r),
        patterns,
        night_row: rule(r),
        night_row_max: 1 + r.below(if large { 4 } else { 2 }),
        off_after_night: rule(r),
        off_after_night_days: r.below(3),
        work_row: rule(r),
        work_row_max: 1 + r.below(if large { 6 } else { 3 }),
        off_count: rule(r),
        off_min: r.below(days + 1),
        off_max: r.below(days + 1),
        night_count: rule(r),
        night_max: r.below(days + 1),
        requests: soft(r),
        fair_nights: soft(r),
        fair_weekends: soft(r),
        fair_holidays: soft(r),
    };
    let start = (2026 + r.below(3) as i32, 1 + r.below(12) as u32, 1 + r.below(28) as u32);
    let holidays: Vec<usize> = (0..days).filter(|_| r.chance(25)).collect();
    Model {
        start,
        days,
        holidays,
        shifts,
        off_code: "O".into(),
        off_name: "휴무".into(),
        grades,
        people,
        cover,
        skill,
        requests,
        pins,
        rules,
    }
}

/// Every roster, as `cells[p][d]`.
fn all_rosters(m: &Model, mut f: impl FnMut(&Roster)) {
    let n = m.people.len();
    let cells = n * m.days;
    let codes = m.codes();
    let total = codes.pow(cells as u32);
    let mut r = Roster { cells: vec![vec![0; m.days]; n] };
    for mut k in 0..total {
        for i in 0..cells {
            r.cells[i / m.days][i % m.days] = k % codes;
            k /= codes;
        }
        f(&r);
    }
}

fn solve(w: &satkit::Wcnf) -> maxsat::MaxSatResult {
    maxsat::solve(w, &Options::default(), &mut Hooks::default())
}

#[test]
fn encoding_matches_checker_by_brute_force() {
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let (mut sat, mut unsat, mut conflicts) = (0, 0, 0);
    for case in 0..6000 {
        let m = random_model(&mut rng, false);
        let (w, dec) = encode_with(&m, &EncodeOptions::default()).unwrap();
        let big = w.total_weight() + 1;

        // strict
        let mut best: Option<u64> = None;
        let mut best_relaxed: Option<u64> = None;
        let mut k = 0usize;
        all_rosters(&m, |r| {
            let c = oracle::check(&m, r);
            // the engine's checker agrees with the oracle (on a sample: it builds messages)
            if k % 7 == case % 7 {
                let e = check(&m, r);
                assert_eq!(
                    (e.cost, e.hard_units),
                    (c.cost, c.hard_units),
                    "case {case}: engine check vs oracle\n{m:?}\n{r:?}"
                );
            }
            k += 1;
            if c.valid() {
                best = Some(best.map_or(c.cost, |b| b.min(c.cost)));
            }
            // relaxed keeps fixed cells and "cannot" hard
            let keeps = c.violations.iter().all(|v| v.rule != "pin" && v.rule != "cannot");
            if keeps {
                let rc = c.relaxed_cost(big);
                best_relaxed = Some(best_relaxed.map_or(rc, |b| b.min(rc)));
            }
        });
        let res = solve(&w);
        match best {
            None => {
                assert_eq!(
                    res.outcome,
                    Outcome::HardUnsat,
                    "case {case}: no valid roster but solver says {:?}\n{m:?}",
                    res.outcome
                );
                unsat += 1;
            }
            Some(b) => {
                assert_eq!(res.outcome, Outcome::Optimum, "case {case}");
                assert_eq!(res.cost, Some(b), "case {case}: optimum differs from brute force\n{m:?}");
                let r = decode(&dec, &res.model);
                let c = check(&m, &r);
                assert!(c.valid(), "case {case}: decoded roster breaks a hard rule");
                assert_eq!(c.cost, b, "case {case}: decoded roster cost");
                sat += 1;
            }
        }

        // relaxed
        let (wr, decr) = encode_with(&m, &EncodeOptions { relax: Some(big) }).unwrap();
        let rr = solve(&wr);
        match best_relaxed {
            None => assert_eq!(rr.outcome, Outcome::HardUnsat, "case {case} relaxed"),
            Some(b) => {
                assert_eq!(rr.outcome, Outcome::Optimum, "case {case} relaxed");
                assert_eq!(rr.cost, Some(b), "case {case}: relaxed optimum differs from brute force\n{m:?}");
                let c = check(&m, &decode(&decr, &rr.model));
                assert_eq!(c.relaxed_cost(big), b, "case {case}: relaxed decoded cost");
                if best.is_none() {
                    conflicts += 1;
                }
            }
        }

        // JSON round trip
        let back =
            model_from_json(&model_to_json(&m)).unwrap_or_else(|e| panic!("case {case}: {e}\n{}", model_to_json(&m)));
        assert_eq!(back, m, "case {case}: JSON round trip");
    }
    eprintln!(
        "brute force: {sat} models with an optimum, {unsat} without a valid roster ({conflicts} resolved by relaxing)"
    );
    assert!(sat > 1500 && unsat > 500 && conflicts > 200, "the generator should cover all three kinds");
}

/// Units per page rule, from a list of (rule, units).
fn units<'a>(vs: impl Iterator<Item = (&'a str, usize, bool)>) -> BTreeMap<(&'a str, bool), usize> {
    let mut out = BTreeMap::new();
    for (rule, n, hard) in vs {
        *out.entry((rule, hard)).or_insert(0) += n;
    }
    out
}

#[test]
fn engine_checker_matches_the_oracle_rule_by_rule() {
    let mut rng = Rng(0x0dd5_eed5_7777_0003);
    let mut seen = BTreeMap::new();
    for case in 0..3000 {
        let m = random_model(&mut rng, true);
        // half the rosters random, half the solver's answer (fewer violations, other shapes)
        let mut rosters = Vec::new();
        for _ in 0..20 {
            let cells = (0..m.people.len()).map(|_| (0..m.days).map(|_| rng.below(m.codes())).collect()).collect();
            rosters.push(Roster { cells });
        }
        let (w, dec) = encode_with(&m, &EncodeOptions::default()).unwrap();
        let mut polls = 0;
        let mut stop = || {
            polls += 1;
            polls > 200
        };
        let res = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
        if matches!(res.outcome, Outcome::Optimum | Outcome::Feasible) {
            let r = decode(&dec, &res.model);
            assert_eq!(res.cost, Some(check(&m, &r).cost), "case {case}: solver cost vs engine check");
            rosters.push(r);
        }
        for r in &rosters {
            let (e, o) = (check(&m, r), oracle::check(&m, r));
            let eu = units(e.violations.iter().map(|v| (v.rule, v.how_much, v.hard)));
            let ou = units(o.violations.iter().map(|v| (v.rule, v.how_much, v.hard)));
            assert_eq!(eu, ou, "case {case}: units per rule\n{m:?}\n{r:?}");
            assert_eq!((e.cost, e.hard_units), (o.cost, o.hard_units), "case {case}");
            for v in &e.violations {
                assert!(!v.text.is_empty(), "case {case}: every violation is explained");
                if let (Some(d), Some(_)) = (v.day, v.who) {
                    assert!(d < m.days && v.span >= 1 && v.prev < v.span + 1, "case {case}: placed in the month {v:?}");
                }
                *seen.entry(v.rule).or_insert(0usize) += 1;
            }
        }
    }
    eprintln!("violations seen per rule: {seen:?}");
    for key in [
        "cover_min",
        "cover_max",
        "skill",
        "forbid",
        "night_row",
        "off_after_night",
        "work_row",
        "off_count",
        "night_count",
        "request",
        "pin",
        "cannot",
        "fair_nights",
        "fair_weekends",
        "fair_holidays",
    ] {
        assert!(seen.get(key).copied().unwrap_or(0) > 20, "{key} should be exercised: {seen:?}");
    }
}
