#![allow(clippy::needless_range_loop)] // grid indices mirror the probe script
//! The roster workload from the round-4 probe (research/nondev/probes4/p13_roster.py):
//! 25 nurses x 31 days x {D, E, N, OFF}. The same formula, variable for variable, solved
//! and the schedule checked by a rule checker that reads the schedule, not the clauses.

use std::time::Instant;

use satkit::maxsat::{self, Hooks, Options, Outcome};
use satkit::{Cnf, Lit, Solver, Status, Var, Wcnf};

const N: usize = 25;
const D: usize = 31;
const S: usize = 4;
const DD: usize = 0;
const EE: usize = 1;
const NN: usize = 2;
const OFF: usize = 3;

struct Builder {
    nv: u32,
    hard: Vec<Vec<i32>>,
    soft: Vec<(u64, Vec<i32>)>,
}

impl Builder {
    fn var(&mut self) -> i32 {
        self.nv += 1;
        self.nv as i32
    }
    // Sinz sequential counter, exactly as the probe writes it.
    fn atmost(&mut self, lits: &[i32], k: usize) {
        if k >= lits.len() {
            return;
        }
        if k == 0 {
            for &l in lits {
                self.hard.push(vec![-l]);
            }
            return;
        }
        let n = lits.len();
        let s: Vec<Vec<i32>> = (0..n).map(|_| (0..k).map(|_| self.var()).collect()).collect();
        self.hard.push(vec![-lits[0], s[0][0]]);
        for sj in &s[0][1..] {
            self.hard.push(vec![-sj]);
        }
        for i in 1..n {
            self.hard.push(vec![-lits[i], s[i][0]]);
            self.hard.push(vec![-s[i - 1][0], s[i][0]]);
            for j in 1..k {
                self.hard.push(vec![-lits[i], -s[i - 1][j - 1], s[i][j]]);
                self.hard.push(vec![-s[i - 1][j], s[i][j]]);
            }
            self.hard.push(vec![-lits[i], -s[i - 1][k - 1]]);
        }
    }
    fn atleast(&mut self, lits: &[i32], k: usize) {
        let neg: Vec<i32> = lits.iter().map(|&l| -l).collect();
        self.atmost(&neg, lits.len() - k);
    }
}

/// `need` = per-shift minimum (D, E, N); `soft` = headcount as weighted slots (10 per
/// missing nurse) plus 4 requested days OFF per nurse (1 each) instead of hard minimums.
fn roster(need: [usize; 3], soft: bool) -> (Builder, Vec<Vec<Vec<i32>>>) {
    let mut b = Builder { nv: 0, hard: Vec::new(), soft: Vec::new() };
    let x: Vec<Vec<Vec<i32>>> = (0..N).map(|_| (0..D).map(|_| (0..S).map(|_| b.var()).collect()).collect()).collect();
    for n in 0..N {
        for d in 0..D {
            b.hard.push(x[n][d].clone());
            b.atmost(&x[n][d].clone(), 1);
            if d + 1 < D {
                b.hard.push(vec![-x[n][d][NN], -x[n][d + 1][DD]]);
                b.hard.push(vec![-x[n][d][NN], -x[n][d + 1][EE]]);
                b.hard.push(vec![-x[n][d][EE], -x[n][d + 1][DD]]);
            }
            if d + 3 < D {
                b.hard.push((0..4).map(|i| -x[n][d + i][NN]).collect());
            }
            if d + 2 < D {
                b.hard.push(vec![-x[n][d][NN], x[n][d + 1][NN], x[n][d + 1][OFF]]);
                b.hard.push(vec![-x[n][d][NN], x[n][d + 1][NN], x[n][d + 2][OFF]]);
            }
        }
        let offs: Vec<i32> = (0..D).map(|d| x[n][d][OFF]).collect();
        b.atleast(&offs, 8);
        b.atmost(&offs, 10);
    }
    for d in 0..D {
        for (s, &k) in [DD, EE, NN].iter().zip(need.iter()) {
            let lits: Vec<i32> = (0..N).map(|n| x[n][d][*s]).collect();
            if soft {
                // Totalizer in both directions: out[j] <-> at least j+1 nurses on the shift,
                // so a false out[j] is a real empty slot (a one-directional counter would
                // let the solver leave slots "empty" on paper while the shift is staffed).
                let ins: Vec<Lit> = lits.iter().map(|&l| Lit::from_dimacs(l).unwrap()).collect();
                let mut sink = satkit::Cnf::with_vars(b.nv);
                let t = satkit::encode::Totalizer::new(&mut sink, &ins, k, true);
                b.nv = sink.num_vars();
                for c in sink.clauses() {
                    b.hard.push(c.iter().map(|l| l.to_dimacs()).collect());
                }
                for j in 0..k {
                    b.soft.push((10, vec![t.outputs()[j].to_dimacs()]));
                }
            } else {
                b.atleast(&lits, k);
            }
        }
    }
    if soft {
        for n in 0..N {
            for i in 0..4 {
                let d = (n * 7 + i * 8) % D;
                b.soft.push((1, vec![x[n][d][OFF]]));
            }
        }
    }
    (b, x)
}

fn to_lits(c: &[i32]) -> Vec<Lit> {
    c.iter().map(|&l| Lit::from_dimacs(l).unwrap()).collect()
}

/// The schedule's rule violations, read from the schedule alone. Headcount shortfalls are
/// counted (not violations) and returned separately.
fn check_schedule(model: &[bool], x: &[Vec<Vec<i32>>], need: [usize; 3]) -> (Vec<String>, usize) {
    let val = |l: i32| model[(l - 1) as usize];
    let mut sched = vec![[0usize; D]; N];
    let mut bad = Vec::new();
    for n in 0..N {
        for d in 0..D {
            let on: Vec<usize> = (0..S).filter(|&s| val(x[n][d][s])).collect();
            if on.len() != 1 {
                bad.push(format!("nurse {n} day {d}: {} shifts", on.len()));
            }
            sched[n][d] = on.first().copied().unwrap_or(OFF);
        }
        let row = &sched[n];
        for d in 0..D - 1 {
            let (a, b) = (row[d], row[d + 1]);
            if (a == NN && (b == DD || b == EE)) || (a == EE && b == DD) {
                bad.push(format!("nurse {n} day {d}: forbidden transition"));
            }
        }
        for d in 0..D.saturating_sub(3) {
            if (0..4).all(|i| row[d + i] == NN) {
                bad.push(format!("nurse {n} day {d}: four nights in a row"));
            }
        }
        for d in 0..D.saturating_sub(2) {
            if row[d] == NN && row[d + 1] != NN && (row[d + 1] != OFF || row[d + 2] != OFF) {
                bad.push(format!("nurse {n} day {d}: night block not followed by 2 OFF"));
            }
        }
        let offs = row.iter().filter(|&&s| s == OFF).count();
        if !(8..=10).contains(&offs) {
            bad.push(format!("nurse {n}: {offs} OFF days"));
        }
    }
    let mut short = 0;
    for d in 0..D {
        for (s, &k) in [DD, EE, NN].iter().zip(need.iter()) {
            let c = (0..N).filter(|&n| sched[n][d] == *s).count();
            short += k.saturating_sub(c);
        }
    }
    (bad, short)
}

#[test]
fn probe_roster_cnf_solves_and_the_schedule_follows_the_rules() {
    let need = [5, 5, 4];
    let (b, x) = roster(need, false);
    let lits: usize = b.hard.iter().map(|c| c.len()).sum();
    assert_eq!((b.nv, b.hard.len(), lits), (79_050, 159_641, 387_511), "same size as the probe");
    let mut cnf = Cnf::with_vars(b.nv);
    for c in &b.hard {
        cnf.push(&to_lits(c));
    }
    let t0 = Instant::now();
    let mut s = Solver::new();
    cnf.load_into(&mut s);
    let st = s.solve();
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    assert_eq!(st, Status::Sat);
    let model = s.model().to_vec();
    assert_eq!(cnf.first_falsified(&model), None);
    let (bad, short) = check_schedule(&model, &x, need);
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(short, 0);
    let stats = s.stats();
    println!(
        "roster: probe CNF (79,050 variables, 159,641 clauses) solved in {ms:.0} ms native ({} conflicts), schedule passes the independent rule check",
        stats.conflicts
    );
}

#[test]
fn understaffed_roster_still_gets_a_roster_with_the_shortfall_listed() {
    // 20 needed per day x 31 days = 620 nurse-shifts; 25 nurses x at most 23 working days =
    // 575: at least 45 shifts short, so no roster meets the minimums. MaxSAT returns the
    // best roster found within the time limit and the slots it leaves empty.
    let need = [7, 7, 6];
    let (b, x) = roster(need, true);
    let mut w = Wcnf::new();
    w.hard.reserve_vars(b.nv);
    for c in &b.hard {
        w.add_hard(&to_lits(c));
    }
    for (wt, c) in &b.soft {
        w.add_soft(&to_lits(c), *wt);
    }
    let t0 = Instant::now();
    let limit = std::time::Duration::from_secs(4);
    let mut stop = || t0.elapsed() >= limit;
    let r = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
    assert_eq!(r.outcome, Outcome::Feasible);
    let cost = r.cost.unwrap();
    let (bad, short) = check_schedule(&r.model, &x, need);
    assert!(bad.is_empty(), "hard rules broken: {bad:?}");
    assert!(short >= 45, "capacity argument: at least 45 short, got {short}");
    let slots_violated = r.violated.iter().filter(|&&i| w.weights[i] == 10).count();
    assert_eq!(slots_violated, short, "reported empty slots = shortfall read from the schedule");
    println!(
        "roster: understaffed month (620 needed, 575 possible), best after {:.1} s: {short} nurse-shifts short (floor 45), cost {cost}, schedule passes the rule check",
        t0.elapsed().as_secs_f64()
    );
    let _ = Var::new(0);
}
