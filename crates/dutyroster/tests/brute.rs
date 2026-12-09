//! The encoding against the checker, by brute force: on thousands of small random models,
//! the MaxSAT optimum of the encoding equals the least checker cost over every roster
//! (strict: hard rules hard; relaxed: hard rules as heavy soft clauses), the decoded roster
//! costs exactly what the solver says, and the model survives a JSON round trip.

use dutyroster::model::{
    Cover, EncodeOptions, Model, Person, Pin, Request, Roster, Rule, Rules, Shift, SkillReq, check, decode,
    encode_with, model_from_json, model_to_json,
};
use satkit::maxsat::{self, Hooks, Options, Outcome};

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

fn random_model(r: &mut Rng) -> Model {
    let nshifts = 1 + r.below(2);
    let codes = nshifts + 1;
    // keep the search space small enough to enumerate
    let max_cells = if codes == 2 { 12 } else { 8 };
    let people = 1 + r.below(3);
    let days = (2 + r.below(4)).min(max_cells / people).max(1);
    let shifts: Vec<Shift> = (0..nshifts)
        .map(|i| Shift { code: ["D", "N"][i].into(), name: ["낮", "밤"][i].into(), night: i == 1 || r.chance(30) })
        .collect();
    let grades = vec![String::from("신규"), String::from("숙련")];
    let people: Vec<Person> = (0..people)
        .map(|i| {
            let mut cannot = Vec::new();
            if r.chance(20) {
                cannot.push(r.below(nshifts));
            }
            let prev: Vec<usize> = (0..r.below(4)).map(|_| r.below(codes)).collect();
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
    let skill =
        if r.chance(40) { vec![SkillReq { shift: r.below(nshifts), grade: 1, min: 1 + r.below(2) }] } else { vec![] };
    let mut patterns: Vec<Vec<usize>> = Vec::new();
    for _ in 0..r.below(3) {
        let len = 2 + r.below(2);
        let p: Vec<usize> = (0..len).map(|_| r.below(codes)).collect();
        if !patterns.contains(&p) {
            patterns.push(p);
        }
    }
    let mut requests: Vec<Request> = Vec::new();
    for _ in 0..r.below(3) {
        let q = Request { who: r.below(n), day: r.below(days), code: r.below(codes), hard: r.chance(30) };
        requests.retain(|x| !(x.who == q.who && x.day == q.day));
        requests.push(q);
    }
    let mut pins: Vec<Pin> = Vec::new();
    for _ in 0..r.below(2) {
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
        night_row_max: 1 + r.below(2),
        off_after_night: rule(r),
        off_after_night_days: r.below(3),
        work_row: rule(r),
        work_row_max: 1 + r.below(3),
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
        let m = random_model(&mut rng);
        let (w, dec) = encode_with(&m, &EncodeOptions::default());
        let big = w.total_weight() + 1;

        // strict
        let mut best: Option<u64> = None;
        let mut best_relaxed: Option<u64> = None;
        all_rosters(&m, |r| {
            let c = check(&m, r);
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
        let (wr, decr) = encode_with(&m, &EncodeOptions { relax: Some(big) });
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
