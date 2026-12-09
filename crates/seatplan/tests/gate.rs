//! The gate: random classes solved and every answer checked by the independent checker;
//! tiny classes against enumeration of every arrangement (yes/no, the clashing rules and
//! that each is needed, and that "best" really is best); reshuffles; determinism.

use seatplan::check::{self, Arrangement, partners};
use seatplan::model::{self, Origin, Rng};
use seatplan::problem::{Layout, Mode, PrevPair, Problem, Rule, Strength, Student};
use seatplan::solve::{self, Answer};

fn student(r: &mut Rng, i: usize) -> Student {
    let genders = ["남", "여", "남", "여", ""];
    let levels = ["상", "중", "하", ""];
    Student {
        name: format!("학생{i}"),
        number: (i + 1).to_string(),
        gender: {
            let k = if r.below(4) == 0 { 5 } else { 4 };
            genders[r.below(k)].into()
        },
        level: levels[r.below(4)].into(),
    }
}

/// A random class: `n` students, a room or groups, `k` rules of every kind.
fn random_problem(r: &mut Rng, mode: Mode, n: usize, rows: usize, cols: usize, k: usize) -> Problem {
    let students: Vec<Student> = (0..n).map(|i| student(r, i)).collect();
    let mut layout = Layout { rows, cols, pair: 1 + r.below(3), empty: Vec::new() };
    if mode == Mode::Seats {
        for _ in 0..r.below(3) {
            let e = (r.below(rows), r.below(cols));
            if !layout.empty.contains(&e) && layout.seats().len() > n {
                layout.empty.push(e);
            }
        }
    }
    let groups = 1 + r.below((n / 2).max(1));
    let group_sizes = seatplan::problem::even_sizes(n, groups);
    let mut rules = Vec::new();
    let two = |r: &mut Rng| {
        let a = r.below(n);
        let mut b = r.below(n);
        if b == a {
            b = (a + 1) % n;
        }
        (a, b)
    };
    if n >= 2 {
        for _ in 0..k {
            let t = r.below(10);
            let rule = match (t, mode) {
                (0..=3, _) => {
                    let (a, b) = two(r);
                    Rule::Apart(a, b)
                }
                (4..=5, _) => {
                    let (a, b) = two(r);
                    Rule::Together(a, b)
                }
                (6..=7, Mode::Seats) => Rule::Front { student: r.below(n), rows: 1 + r.below(rows) },
                (_, Mode::Seats) => Rule::Seat { student: r.below(n), row: r.below(rows), col: r.below(cols) },
                (_, Mode::Groups) => {
                    let extra = usize::from(r.below(8) == 0);
                    Rule::Group { student: r.below(n), group: r.below(groups + extra) }
                }
            };
            rules.push(rule);
        }
    }
    let mut previous = Vec::new();
    if n >= 2 {
        for _ in 0..r.below(n / 2 + 1) {
            let (a, b) = two(r);
            let (a, b) = (a.min(b), a.max(b));
            if !previous.iter().any(|p: &PrevPair| p.a == a && p.b == b) {
                previous.push(PrevPair { a, b, record: "지난번".into() });
            }
        }
    }
    Problem {
        mode,
        students,
        layout,
        group_sizes,
        rules,
        previous,
        avoid_previous: [Strength::Hard, Strength::Soft, Strength::Off][r.below(3)],
        balance_gender: r.below(2) == 0,
        balance_level: r.below(3) == 0,
        fill_front: r.below(4) != 0,
        seed: r.next_u64(),
        effort: 200_000,
        warnings: Vec::new(),
    }
    .tidy()
}

trait Tidy {
    fn tidy(self) -> Self;
}
impl Tidy for Problem {
    /// Previous pairs only count when avoided.
    fn tidy(mut self) -> Self {
        if self.avoid_previous == Strength::Off {
            self.previous.clear();
        }
        self
    }
}

/// The problem with only the rules in `core` (others dropped).
fn restrict(p: &Problem, core: &[Origin], drop: Option<Origin>) -> Problem {
    let keep = |o: Origin| core.contains(&o) && Some(o) != drop;
    let mut q = p.clone();
    q.rules = (0..p.rules.len()).filter(|&i| keep(Origin::Rule(i))).map(|i| p.rules[i]).collect();
    if p.avoid_previous == Strength::Hard {
        q.previous = (0..p.previous.len()).filter(|&i| keep(Origin::Previous(i))).map(|i| p.previous[i].clone()).collect();
    }
    q.fill_front = keep(Origin::Fill);
    q.balance_gender = false;
    q.balance_level = false;
    q
}

/// Every arrangement of a tiny problem (seats: injective maps; groups: maps with the
/// right sizes).
fn all_arrangements(p: &Problem, f: &mut dyn FnMut(&Arrangement)) {
    let n = p.students.len();
    match p.mode {
        Mode::Seats => {
            let seats = p.layout.seats();
            let mut used = vec![false; seats.len()];
            let mut cur = Vec::new();
            fn go(i: usize, n: usize, seats: &[(usize, usize)], used: &mut [bool], cur: &mut Vec<(usize, usize)>, f: &mut dyn FnMut(&Arrangement)) {
                if i == n {
                    f(&Arrangement { seats: cur.clone(), groups: Vec::new() });
                    return;
                }
                for j in 0..seats.len() {
                    if !used[j] {
                        used[j] = true;
                        cur.push(seats[j]);
                        go(i + 1, n, seats, used, cur, f);
                        cur.pop();
                        used[j] = false;
                    }
                }
            }
            go(0, n, &seats, &mut used, &mut cur, f);
        }
        Mode::Groups => {
            let g = p.group_sizes.len();
            let mut cur = vec![0usize; n];
            let total = g.pow(n as u32);
            for mut code in 0..total {
                for c in cur.iter_mut() {
                    *c = code % g;
                    code /= g;
                }
                let ok = (0..g).all(|k| cur.iter().filter(|&&x| x == k).count() == p.group_sizes[k]);
                if ok {
                    f(&Arrangement { seats: Vec::new(), groups: cur.clone() });
                }
            }
        }
    }
}

/// Preference cost, computed from the arrangement alone: (previous pairs together again
/// when that is a preference, balance misses). Balance misses: groups, a value count below
/// floor or above ceil of its fair share; seats, partners with the same known value.
fn soft_cost(p: &Problem, a: &Arrangement) -> (usize, usize) {
    let n = p.students.len();
    let mut bal = 0;
    for (on, level) in [(p.balance_gender, false), (p.balance_level, true)] {
        if !on {
            continue;
        }
        let val = |i: usize| if level { p.students[i].level.as_str() } else { p.students[i].gender.as_str() };
        let mut values: Vec<&str> = (0..n).map(val).filter(|v| !v.is_empty()).collect();
        values.sort_unstable();
        values.dedup();
        if values.len() < 2 {
            continue;
        }
        match p.mode {
            Mode::Groups => {
                for (g, &size) in p.group_sizes.iter().enumerate() {
                    for v in &values {
                        let total = (0..n).filter(|&i| val(i) == *v).count();
                        let here = (0..n).filter(|&i| val(i) == *v && a.groups[i] == g).count();
                        if here < total * size / n {
                            bal += 1;
                        }
                        if here > (total * size).div_ceil(n) {
                            bal += 1;
                        }
                    }
                }
            }
            Mode::Seats => {
                for x in 0..n {
                    for y in x + 1..n {
                        if partners(p.layout.pair, a.seats[x], a.seats[y]) && !val(x).is_empty() && val(x) == val(y) {
                            bal += 1;
                        }
                    }
                }
            }
        }
    }
    let rep = if p.avoid_previous == Strength::Soft {
        p.previous
            .iter()
            .filter(|pp| match p.mode {
                Mode::Seats => partners(p.layout.pair, a.seats[pp.a], a.seats[pp.b]),
                Mode::Groups => a.groups[pp.a] == a.groups[pp.b],
            })
            .count()
    } else {
        0
    };
    (rep, bal)
}

/// Best (repeats, balance) over every arrangement keeping the hard rules; None if none.
fn brute(p: &Problem) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    all_arrangements(p, &mut |a| {
        if check::check(p, a).hard_ok(p) {
            let c = soft_cost(p, a);
            if best.is_none_or(|b| c < b) {
                best = Some(c);
            }
        }
    });
    best
}

fn feasible(p: &Problem) -> bool {
    let mut any = false;
    all_arrangements(p, &mut |a| {
        if !any && check::check(p, a).hard_ok(p) {
            any = true;
        }
    });
    any
}

#[test]
fn tiny_classes_against_enumeration() {
    let mut r = Rng::new(20261209);
    let (mut placed, mut clashes, mut optimal, mut cores) = (0, 0, 0, 0);
    // 5,000 in the quick gate; verify-full sets SEATPLAN_TINY=100000
    let count: usize = std::env::var("SEATPLAN_TINY").ok().and_then(|v| v.parse().ok()).unwrap_or(5_000);
    for case in 0..count {
        let mode = if case % 2 == 0 { Mode::Seats } else { Mode::Groups };
        let (n, rows, cols) = match mode {
            Mode::Seats => (2 + r.below(4), 1 + r.below(3), 1 + r.below(3)),
            Mode::Groups => (2 + r.below(6), 0, 0),
        };
        let (rows, cols) = if mode == Mode::Seats && rows * cols < n { (rows + 1, cols + 1) } else { (rows, cols) };
        let k = r.below(5);
        let p = random_problem(&mut r, mode, n, rows, cols, k);
        let (ans, _) = solve::solve(&p);
        let truth = brute(&p);
        match ans {
            Answer::Placed { arrangement, optimal: opt, .. } => {
                placed += 1;
                let rep = check::check(&p, &arrangement);
                assert!(rep.hard_ok(&p), "case {case}: checker rejects {arrangement:?} for {p:?}: {rep:?}");
                let best = truth.unwrap_or_else(|| panic!("case {case}: solver placed but enumeration finds no arrangement: {p:?}"));
                if opt == Some(true) {
                    optimal += 1;
                    assert_eq!(soft_cost(&p, &arrangement), best, "case {case}: 'optimal' is not the best: {p:?} {arrangement:?}");
                }
            }
            Answer::Conflict { rules, minimal, proof, reason } => {
                clashes += 1;
                assert!(truth.is_none(), "case {case}: solver says clash ({rules:?} {reason:?}) but enumeration finds {truth:?}: {p:?}");
                if reason.is_none() {
                    cores += 1;
                    let pr = proof.expect("a SAT clash comes with a proof");
                    assert!(pr.verified, "case {case}: proof not verified");
                    let only = restrict(&p, &rules, None);
                    assert!(!feasible(&only), "case {case}: the reported rules {rules:?} alone are satisfiable: {p:?}");
                    if minimal {
                        for &o in &rules {
                            assert!(feasible(&restrict(&p, &rules, Some(o))), "case {case}: {o:?} is not needed in {rules:?}: {p:?}");
                        }
                    }
                }
            }
            Answer::Unknown => panic!("case {case}: tiny problem out of budget"),
        }
    }
    eprintln!("tiny: {placed} placed ({optimal} optimal, all checked), {clashes} clashes ({cores} SAT cores, minimal by enumeration)");
    assert!(placed * 4 > count && clashes * 8 > count && cores * 16 > count);
}

#[test]
fn random_classes_checked() {
    // 400 in the quick gate (4 threads); verify-full sets SEATPLAN_RANDOM=4000
    let count: usize = std::env::var("SEATPLAN_RANDOM").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    // SEATPLAN_SEED picks another generator stream (exploration); the gate uses 42
    let seed: u64 = std::env::var("SEATPLAN_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(42);
    let mut r = Rng::new(seed);
    let mut problems = Vec::new();
    for case in 0..count {
        let mode = if case % 2 == 0 { Mode::Seats } else { Mode::Groups };
        let n = 6 + r.below(35);
        let (rows, cols) = (3 + r.below(5), 4 + r.below(5));
        let (rows, cols) = if rows * cols < n + 2 { (n.div_ceil(cols) + 1, cols) } else { (rows, cols) };
        let k = r.below(n / 2 + 2);
        let mut p = random_problem(&mut r, mode, n, rows, cols, k);
        // the hard rules are what this test checks; preferences get a small budget
        p.effort = 100_000;
        problems.push(p);
    }
    // SEATPLAN_CASES=1826,3798 reruns only those cases (from the same generator)
    let only: Vec<usize> = std::env::var("SEATPLAN_CASES").map(|v| v.split(',').filter_map(|c| c.trim().parse().ok()).collect()).unwrap_or_default();
    let cases: Vec<usize> = (0..count).filter(|c| only.is_empty() || only.contains(c)).collect();
    let tally = std::sync::Mutex::new((0, 0, 0));
    std::thread::scope(|sc| {
        for t in 0..4 {
            let (problems, tally, cases) = (&problems, &tally, &cases);
            sc.spawn(move || {
                for &case in cases.iter().skip(t).step_by(4) {
                    let o = one_random(&problems[case], case);
                    let mut g = tally.lock().unwrap();
                    match o {
                        0 => g.0 += 1,
                        1 => g.1 += 1,
                        _ => g.2 += 1,
                    }
                }
            });
        }
    });
    let (placed, clashes, unknown) = tally.into_inner().unwrap();
    eprintln!("random: {placed} placed and checked, {clashes} clashes confirmed, {unknown} out of budget");
    assert_eq!(unknown, 0, "cases out of budget");
    if only.is_empty() {
        assert!(placed * 3 > count && clashes * 8 > count, "the generator should give both kinds");
    }
}

/// Solve one random class and check the answer: 0 placed, 1 clash, 2 out of budget.
fn one_random(p: &Problem, case: usize) -> u8 {
    let (ans, stats) = solve::solve(p);
    match ans {
        Answer::Placed { arrangement, .. } => {
            let rep = check::check(p, &arrangement);
            assert!(rep.hard_ok(p), "case {case}: checker rejects the answer: {rep:?}");
            0
        }
        Answer::Conflict { rules, minimal, proof, reason } => {
            match reason {
                None => {
                    assert!(proof.is_some_and(|p| p.verified), "case {case}: unverified proof");
                    let (only, _) = solve::solve(&restrict(p, &rules, None));
                    assert!(matches!(only, Answer::Conflict { .. }), "case {case}: {rules:?} alone solve");
                    if minimal && rules.len() <= 6 {
                        for &o in &rules {
                            let (a, _) = solve::solve(&restrict(p, &rules, Some(o)));
                            assert!(matches!(a, Answer::Placed { .. }), "case {case}: {o:?} not needed");
                        }
                    }
                }
                Some(_) => hall_witness(p, &rules, case),
            }
            1
        }
        Answer::Unknown => {
            eprintln!("unknown case {case}: {stats:?} {p:?}");
            if let Ok(dir) = std::env::var("SEATPLAN_DUMP") {
                // the hard part as DIMACS (every selector as a unit), for another solver
                let m = model::build(p);
                let mut out = format!("p cnf {} {}\n", m.cnf.num_vars(), m.cnf.len() + m.selectors.len());
                for c in m.cnf.clauses() {
                    for l in c {
                        out += &format!("{} ", l.to_dimacs());
                    }
                    out += "0\n";
                }
                for (l, _) in &m.selectors {
                    out += &format!("{} 0\n", l.to_dimacs());
                }
                std::fs::write(format!("{dir}/case{case}.cnf"), out).unwrap();
            }
            2
        }
    }
}

/// A counting clash: the students named by the rules can sit in fewer seats than they are
/// (or a group is named by more students than it holds), counted from the geometry.
fn hall_witness(p: &Problem, rules: &[Origin], case: usize) {
    let n = p.students.len();
    if rules.is_empty() {
        assert!(p.mode == Mode::Seats && p.layout.seats().len() < n, "case {case}: empty clash");
        return;
    }
    if rules.contains(&Origin::Fill) {
        return fill_witness(p, rules, case);
    }
    match p.mode {
        Mode::Seats => {
            let mut who: Vec<usize> = Vec::new();
            for o in rules {
                let Origin::Rule(i) = *o else { panic!("case {case}: counting clash names {o:?}") };
                let s = match p.rules[i] {
                    Rule::Front { student, .. } | Rule::Seat { student, .. } => student,
                    _ => panic!("case {case}: counting clash names {:?}", p.rules[i]),
                };
                if !who.contains(&s) {
                    who.push(s);
                }
            }
            let seats = p.layout.seats();
            let ok_for = |s: usize, seat: (usize, usize)| {
                p.rules.iter().all(|r| match *r {
                    Rule::Front { student, rows } if student == s => seat.0 < rows,
                    Rule::Seat { student, row, col } if student == s => seat == (row, col),
                    _ => true,
                })
            };
            let room = seats.iter().filter(|&&seat| who.iter().any(|&s| ok_for(s, seat))).count();
            assert!(room < who.len(), "case {case}: {} students, {room} seats", who.len());
        }
        Mode::Groups => {
            let Origin::Rule(i0) = rules[0] else { panic!() };
            let Rule::Group { group, .. } = p.rules[i0] else { panic!() };
            let mut who: Vec<usize> = Vec::new();
            for o in rules {
                let Origin::Rule(i) = *o else { panic!() };
                let Rule::Group { student, group: g } = p.rules[i] else { panic!() };
                assert_eq!(g, group);
                if !who.contains(&student) {
                    who.push(student);
                }
            }
            assert!(who.len() > p.group_sizes[group], "case {case}: group not overfull");
        }
    }
}

/// "Unused seats at the back" clash: with only the reported rules, the seats in front of
/// the back zone cannot all be taken (a matching written here, separately from the
/// solver's).
fn fill_witness(p: &Problem, rules: &[Origin], case: usize) {
    let n = p.students.len();
    let seats = p.layout.seats();
    let spare = seats.len() - n;
    let (mut zone, mut first) = (0, p.layout.rows);
    while zone < spare && first > 0 {
        first -= 1;
        zone += seats.iter().filter(|s| s.0 == first).count();
    }
    let must: Vec<(usize, usize)> = seats.iter().copied().filter(|s| s.0 < first).collect();
    let kept: Vec<Rule> = rules.iter().filter_map(|o| if let Origin::Rule(i) = *o { Some(p.rules[i]) } else { None }).collect();
    let may = |s: usize, seat: (usize, usize)| {
        kept.iter().all(|r| match *r {
            Rule::Front { student, rows } if student == s => seat.0 < rows,
            Rule::Seat { student, row, col } if student == s => seat == (row, col),
            _ => true,
        })
    };
    // Kuhn's algorithm: front seats to students
    let mut owner: Vec<Option<usize>> = vec![None; n];
    fn try_seat(k: usize, must: &[(usize, usize)], n: usize, may: &dyn Fn(usize, (usize, usize)) -> bool, owner: &mut Vec<Option<usize>>, seen: &mut Vec<bool>) -> bool {
        for s in 0..n {
            if may(s, must[k]) && !seen[s] {
                seen[s] = true;
                if owner[s].is_none() || try_seat(owner[s].unwrap(), must, n, may, owner, seen) {
                    owner[s] = Some(k);
                    return true;
                }
            }
        }
        false
    }
    let mut covered = 0;
    for k in 0..must.len() {
        if try_seat(k, &must, n, &may, &mut owner, &mut vec![false; n]) {
            covered += 1;
        }
    }
    assert!(covered < must.len(), "case {case}: front seats can all be taken under {rules:?}");
}

#[test]
fn reshuffle_gives_different_arrangements() {
    let mut r = Rng::new(7);
    let mut p = random_problem(&mut r, Mode::Seats, 24, 4, 6, 0);
    p.previous.clear();
    p.layout.empty.clear();
    p.rules = vec![Rule::Apart(0, 1), Rule::Together(2, 3), Rule::Front { student: 4, rows: 1 }];
    let mut seen = Vec::new();
    for seed in 0..20 {
        p.seed = seed;
        let (Answer::Placed { arrangement, .. }, _) = solve::solve(&p) else { panic!("seed {seed}") };
        assert!(check::check(&p, &arrangement).hard_ok(&p));
        if !seen.contains(&arrangement.seats) {
            seen.push(arrangement.seats);
        }
    }
    assert!(seen.len() >= 18, "only {} different arrangements in 20 shuffles", seen.len());
    // the same seed is the same arrangement, every time
    p.seed = 3;
    let a = seatplan::solve_json(&p);
    assert_eq!(a, seatplan::solve_json(&p));
}

#[test]
fn big_class_is_fast() {
    let mut r = Rng::new(99);
    let mut p = random_problem(&mut r, Mode::Seats, 40, 7, 6, 20);
    p.balance_gender = true;
    p.balance_level = true;
    p.layout.pair = 2;
    p.layout.empty.clear();
    p.rules.retain(|r| !matches!(r, Rule::Together(..) | Rule::Seat { .. }));
    p.effort = seatplan::problem::DEFAULT_EFFORT;
    let t = std::time::Instant::now();
    let (a, s) = solve::solve(&p);
    let dt = t.elapsed();
    eprintln!("40 students, {} rules: {:?} in {dt:?} ({s:?})", p.rules.len(), matches!(a, Answer::Placed { .. }));
    assert!(dt.as_secs_f64() < 5.0);
}
