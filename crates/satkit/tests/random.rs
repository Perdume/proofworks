//! The solver against exhaustive enumeration: 100,000 random small formulas, assumptions and
//! incremental use, every UNSAT answer replayed through the DRAT checker.

mod common;

use common::{Rng, brute_sat, random_cnf};
use satkit::{Config, DratFormat, Lit, Restarts, Solver, Status, check_drat, check_model};

fn config(rng: &mut Rng) -> Config {
    let mut c = Config::default();
    if rng.chance(1, 2) {
        c.restarts = Restarts::Luby;
    }
    if rng.chance(1, 2) {
        // Reduce and garbage-collect almost every conflict, so those paths run on tiny formulas.
        c.reduce_first = 1 + rng.below(4);
        c.reduce_increment = rng.below(3);
    }
    if rng.chance(1, 4) {
        c.initial_phase = true;
    }
    c
}

/// One quarter of the 100,000 (the four quarters run on four threads).
fn quarter(seed: u64, count: u32) -> [u64; 4] {
    let mut rng = Rng(seed);
    let (mut sat, mut unsat, mut lemmas, mut conflicts) = (0u64, 0u64, 0u64, 0u64);
    for i in 0..count {
        // Around the 3-SAT threshold (4.26 clauses per variable), where search is needed.
        let n = 1 + rng.below(16) as u32;
        let m = 1 + rng.range(3 * n as u64, 6 * n as u64) as usize;
        let cnf = random_cnf(&mut rng, n, m);
        let cfg = config(&mut rng);
        let mut s = Solver::with_config(cfg);
        s.record_proof(if i % 2 == 0 { DratFormat::Text } else { DratFormat::Binary });
        cnf.load_into(&mut s);
        let got = s.solve();
        conflicts += s.stats().conflicts;
        let expect = brute_sat(&cnf, n, &[]);
        match got {
            Status::Sat => {
                assert!(expect.is_some(), "seed {seed} formula {i}: solver SAT, enumeration UNSAT");
                let mut m = s.model().to_vec();
                m.resize(n as usize, false);
                assert_eq!(check_model(&cnf, &m), Ok(()), "seed {seed} formula {i}: model does not satisfy");
                sat += 1;
            }
            Status::Unsat => {
                assert!(expect.is_none(), "seed {seed} formula {i}: solver UNSAT, enumeration SAT");
                let proof = s.take_proof().unwrap();
                let r = check_drat(&cnf, &proof.bytes)
                    .unwrap_or_else(|e| panic!("seed {seed} formula {i}: proof rejected: {e}"));
                lemmas += r.lemmas;
                unsat += 1;
            }
            Status::Unknown => panic!("seed {seed} formula {i}: unknown without limits"),
        }
    }
    [sat, unsat, lemmas, conflicts]
}

#[test]
fn hundred_thousand_formulas_against_enumeration() {
    let parts: Vec<[u64; 4]> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..4u64).map(|q| sc.spawn(move || quarter(0x5a7_c1d0 + q, 25_000))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let t = parts.iter().fold([0u64; 4], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2], a[3] + p[3]]);
    let (sat, unsat, lemmas, conflicts) = (t[0], t[1], t[2], t[3]);
    assert_eq!(sat + unsat, 100_000);
    println!(
        "random vs enumeration: 100000 formulas of 1-16 variables agree ({sat} SAT with models checked, {unsat} UNSAT with DRAT proofs checked; {conflicts} conflicts, {lemmas} lemmas)"
    );
}

#[test]
fn assumptions_and_failed_cores() {
    let mut rng = Rng(0xa550e);
    let mut cores = 0;
    for i in 0..20_000u32 {
        let n = 1 + rng.below(10) as u32;
        let m = rng.below(4 * n as u64 + 1) as usize;
        let cnf = random_cnf(&mut rng, n, m);
        let mut s = Solver::with_config(config(&mut rng));
        cnf.load_into(&mut s);
        s.reserve_vars(n as usize);
        for round in 0..3 {
            let k = rng.below(5) as usize;
            let a: Vec<Lit> = (0..k).map(|_| rng.lit(n)).collect();
            let got = s.solve_with(&a);
            let expect = brute_sat(&cnf, n, &a);
            match got {
                Status::Sat => {
                    assert!(expect.is_some(), "case {i}/{round}");
                    for &l in &a {
                        assert_eq!(s.model_value(l), Some(true), "case {i}/{round}: assumption not honoured");
                    }
                    let mut mm = s.model().to_vec();
                    mm.resize(n as usize, false);
                    assert_eq!(check_model(&cnf, &mm), Ok(()));
                }
                Status::Unsat => {
                    assert!(expect.is_none(), "case {i}/{round}");
                    let f = s.failed_assumptions().to_vec();
                    for l in &f {
                        assert!(a.contains(l), "case {i}/{round}: failed literal {l} is not an assumption");
                    }
                    assert!(brute_sat(&cnf, n, &f).is_none(), "case {i}/{round}: failed set {f:?} is satisfiable");
                    if !f.is_empty() {
                        cores += 1;
                    }
                }
                Status::Unknown => panic!(),
            }
        }
    }
    println!("assumptions: 60000 calls agree, {cores} failed-assumption sets each confirmed unsatisfiable");
}

#[test]
fn incremental_clauses_between_calls() {
    let mut rng = Rng(0x1c);
    for i in 0..5_000u32 {
        let n = 2 + rng.below(9) as u32;
        let m = 1 + rng.below(5 * n as u64) as usize;
        let total = random_cnf(&mut rng, n, m);
        let mut s = Solver::with_config(config(&mut rng));
        s.record_proof(DratFormat::Binary);
        let mut prefix = satkit::Cnf::with_vars(n);
        let mut done = false;
        for c in total.clauses() {
            prefix.push(c);
            s.add_clause(c);
            if rng.chance(1, 3) {
                let got = s.solve();
                let expect = brute_sat(&prefix, n, &[]);
                assert_eq!(got == Status::Sat, expect.is_some(), "sequence {i}");
                if got == Status::Unsat {
                    let p = s.proof().unwrap();
                    check_drat(&prefix, &p.bytes).unwrap_or_else(|e| panic!("sequence {i}: {e}"));
                    done = true;
                    break;
                }
            }
        }
        if !done {
            assert_eq!(s.solve() == Status::Sat, brute_sat(&prefix, n, &[]).is_some());
        }
    }
    println!("incremental: 5000 clause sequences, every intermediate answer agrees");
}

#[test]
fn larger_random_formulas_agree_across_configurations() {
    // Too big to enumerate: two configurations must agree, models must satisfy, proofs must check.
    let mut rng = Rng(77);
    let (mut sat, mut unsat) = (0, 0);
    for i in 0..300u32 {
        let n = 20 + rng.below(41) as u32;
        let m = (n as f64 * 4.26) as usize;
        let mut cnf = satkit::Cnf::with_vars(n);
        for _ in 0..m {
            let c: Vec<Lit> = (0..3).map(|_| rng.lit(n)).collect();
            cnf.push(&c);
        }
        let mut a = Solver::with_config(Config { reduce_first: 50, reduce_increment: 10, ..Config::default() });
        a.record_proof(DratFormat::Binary);
        cnf.load_into(&mut a);
        let mut b = Solver::with_config(Config { restarts: Restarts::Luby, ..Config::default() });
        cnf.load_into(&mut b);
        let (ra, rb) = (a.solve(), b.solve());
        assert_eq!(ra, rb, "formula {i}");
        if ra == Status::Sat {
            let mut m = a.model().to_vec();
            m.resize(n as usize, false);
            assert_eq!(check_model(&cnf, &m), Ok(()));
            sat += 1;
        } else {
            check_drat(&cnf, &a.proof().unwrap().bytes).unwrap_or_else(|e| panic!("formula {i}: {e}"));
            unsat += 1;
        }
    }
    println!(
        "random 3-SAT at the threshold: 300 formulas of 20-60 variables, {sat} SAT, {unsat} UNSAT, configurations agree, models and proofs checked"
    );
}
