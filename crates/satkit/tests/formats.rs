//! DIMACS and DRAT formats: accepted shapes, rejected shapes, round trips, fuzzing without a
//! panic, and the proof checker's soundness on random proofs.

mod common;

use common::{Rng, brute_sat, random_cnf};
use satkit::dimacs::{self, parse_cnf, parse_cnf_with_header, parse_wcnf};
use satkit::proof::{DratFormat, encode_step, parse_drat};
use satkit::{Lit, Solver, Status, check_drat, lits};

#[test]
fn cnf_shapes() {
    // SATLIB style: leading spaces, the `%` end marker, a stray 0 after it.
    let c = parse_cnf(b"c comment\np cnf 3 2\n 1 -2 0\n2 3\n0\n%\n0\n").unwrap();
    assert_eq!(c.len(), 2);
    assert_eq!(c.clause(1), &lits(&[2, 3])[..]);
    // CRLF, several clauses per line, comments between clauses, empty clause.
    let c = parse_cnf(b"p cnf 2 3\r\n1 0 -1 2 0\r\nc x\r\n0\r\n").unwrap();
    assert_eq!(c.len(), 3);
    assert!(c.clause(2).is_empty());
    // Header count mismatch is reported, not fatal.
    let (c, h) = parse_cnf_with_header(b"p cnf 5 10\n1 0\n").unwrap();
    assert_eq!((c.len(), h.clauses), (1, Some(10)));
    assert_eq!(c.num_vars(), 5);
    assert_eq!(c.vars_used(), 1);
    // Truncating drops the clauses added last and keeps the variables.
    let mut c = parse_cnf(b"p cnf 4 3\n1 -2 0\n2 3 0\n-4 0\n").unwrap();
    let all = c.clone();
    c.truncate(1);
    assert_eq!((c.len(), c.num_lits(), c.num_vars()), (1, 2, 4));
    assert_eq!(c.clause(0), &lits(&[1, -2])[..]);
    c.push(&lits(&[2, 3]));
    c.push(&lits(&[-4]));
    assert_eq!(c, all);
    c.truncate(9);
    assert_eq!(c, all);
    c.truncate(0);
    assert!(c.is_empty() && c.num_lits() == 0 && c.num_vars() == 4);
    for bad in [
        &b"1 2 0\n"[..],           // no header
        b"p cnf 2 1\n1 3 0\n",     // literal past the declared variables
        b"p cnf 2 1\n1 2\n",       // unterminated clause
        b"p cnf x 1\n",            // bad count
        b"p cnf 99999999999 1\n",  // past MAX_VAR
        b"p cnf 2 1\np cnf 2 1\n", // second header
        b"p dnf 2 1\n",            // wrong problem type
        b"p cnf 2 1\n1 - 0\n",     // lone minus
        b"p cnf 2 1\n1 2a 0\n",    // junk
    ] {
        assert!(parse_cnf(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn wcnf_shapes() {
    // 2022 format.
    let w = parse_wcnf(b"c x\nh 1 2 0\n5 -1 0\n3 -2 0\n").unwrap();
    assert_eq!((w.hard.len(), w.soft.len(), w.weights.clone()), (1, 2, vec![5, 3]));
    // Old format with top.
    let w = parse_wcnf(b"p wcnf 2 3 100\n100 1 2 0\n5 -1 0\n3 -2 0\n").unwrap();
    assert_eq!((w.hard.len(), w.soft.len(), w.weights.clone()), (1, 2, vec![5, 3]));
    // Old format without top: everything soft.
    let w = parse_wcnf(b"p wcnf 2 2\n7 1 0\n1 -2 0\n").unwrap();
    assert_eq!((w.hard.len(), w.weights.clone()), (0, vec![7, 1]));
    // Plain CNF as MaxSAT: every clause soft with weight 1.
    let w = parse_wcnf(b"p cnf 2 2\n1 0\n-1 2 0\n").unwrap();
    assert_eq!((w.hard.len(), w.weights.clone()), (0, vec![1, 1]));
    assert!(parse_wcnf(b"0 1 0\n").is_err(), "weight 0 in the 2022 format");
    assert!(parse_wcnf(b"x 1 0\n").is_err());
    assert!(parse_wcnf(b"h 1 2\n").is_err());
    // Round trip.
    let w = parse_wcnf(b"h 1 -3 0\n4 2 0\n9 -1 -2 0\n").unwrap();
    let again = parse_wcnf(&dimacs::write_wcnf(&w)).unwrap();
    assert_eq!(w, again);
}

#[test]
fn cnf_and_model_round_trip() {
    let mut rng = Rng(5);
    for _ in 0..500 {
        let n = 1 + rng.below(30) as u32;
        let m = rng.below(60) as usize;
        let cnf = random_cnf(&mut rng, n, m);
        let back = parse_cnf(&dimacs::write_cnf(&cnf)).unwrap();
        assert_eq!(cnf.clauses().collect::<Vec<_>>(), back.clauses().collect::<Vec<_>>());
        let model: Vec<bool> = (0..n).map(|_| rng.chance(1, 2)).collect();
        let parsed = dimacs::parse_model(&dimacs::write_model(&model), n).unwrap();
        assert_eq!(parsed, model.iter().map(|&b| Some(b)).collect::<Vec<_>>());
    }
}

#[test]
fn drat_round_trip_both_encodings() {
    let mut rng = Rng(6);
    for _ in 0..2000 {
        let steps: Vec<(bool, Vec<Lit>)> = (0..rng.below(20))
            .map(|_| {
                let len = rng.below(6) as usize;
                let d = rng.chance(1, 4);
                let c: Vec<Lit> = (0..len)
                    .map(|_| {
                        let nv = 1 + rng.below(100_000) as u32;
                        rng.lit(nv)
                    })
                    .collect();
                (d, c)
            })
            .collect();
        for format in [DratFormat::Text, DratFormat::Binary] {
            let mut bytes = Vec::new();
            for (d, c) in &steps {
                encode_step(format, *d, c, &mut bytes);
            }
            let mut back = Vec::new();
            parse_drat(&bytes, |d, c| back.push((d, c.to_vec()))).unwrap();
            assert_eq!(back, steps, "{format:?}");
        }
    }
}

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut b = base.to_vec();
    for _ in 0..1 + rng.below(6) {
        let alphabet = b"0123456789- \n\rpcnfwhd%\x00\xffa";
        match rng.below(5) {
            0 if !b.is_empty() => {
                let i = rng.below(b.len() as u64) as usize;
                b[i] = alphabet[rng.below(alphabet.len() as u64) as usize];
            }
            1 => {
                let i = rng.below(b.len() as u64 + 1) as usize;
                b.insert(i, alphabet[rng.below(alphabet.len() as u64) as usize]);
            }
            2 if !b.is_empty() => {
                let i = rng.below(b.len() as u64) as usize;
                b.remove(i);
            }
            3 if !b.is_empty() => {
                let i = rng.below(b.len() as u64) as usize;
                b.truncate(i);
            }
            _ => {
                let i = rng.below(b.len() as u64 + 1) as usize;
                let big = ["4294967296", "-2147483648", "16777215", "99999999999999999999", "18446744073709551616"];
                b.splice(i..i, big[rng.below(big.len() as u64) as usize].bytes());
            }
        }
    }
    b
}

#[test]
fn fuzz_parsers_and_solver_without_panic() {
    let mut rng = Rng(0xf022);
    let seeds: [&[u8]; 4] = [
        b"p cnf 5 4\n1 -2 3 0\n-1 2 0\n4 5 -3 0\n-5 0\n%\n0\n",
        b"p wcnf 3 3 10\n10 1 2 0\n3 -1 0\n2 -2 3 0\n",
        b"h 1 2 0\n5 -1 0\nc x\n3 -2 0\n",
        b"c x\np cnf 3 2\n1 2 3 0 -1 -2 -3 0\n",
    ];
    let (mut parsed, mut solved) = (0, 0);
    for i in 0..100_000 {
        let input = mutate(&mut rng, seeds[i % seeds.len()]);
        if let Ok(cnf) = parse_cnf(&input) {
            parsed += 1;
            // Solve the small ones; a mutated header can declare millions of unused
            // variables, which load_into does not allocate for.
            if cnf.vars_used() <= 64 {
                let mut s = Solver::new();
                cnf.load_into(&mut s);
                let st = s.solve();
                if st == Status::Sat {
                    let mut m = s.model().to_vec();
                    m.resize(cnf.num_vars().min(64) as usize, false);
                    assert_eq!(cnf.first_falsified(&m), None);
                }
                solved += 1;
            }
        }
        if let Ok(w) = parse_wcnf(&input) {
            parsed += 1;
            if w.hard.vars_used().max(w.soft.vars_used()) <= 64 && w.num_vars() <= 1 << 16 {
                let r = satkit::maxsat::solve(&w, &Default::default(), &mut Default::default());
                if let Some(c) = r.cost {
                    assert_eq!(w.cost(&r.model), Some(c));
                }
            }
        }
        let _ = parse_drat(&input, |_, _| {});
        let _ = dimacs::parse_model(&input, 8);
    }
    println!(
        "fuzz: 100000 mutated inputs through the CNF, WCNF, DRAT and model parsers without a panic ({parsed} parsed, {solved} solved)"
    );
}

#[test]
fn checker_never_accepts_a_proof_of_a_satisfiable_formula() {
    // Random proofs (random clauses, then the empty clause) for random formulas: whenever
    // the checker accepts, enumeration must confirm the formula is unsatisfiable.
    let mut rng = Rng(0xc4ec);
    let (mut accepted, mut rejected) = (0, 0);
    for _ in 0..30_000 {
        let n = 1 + rng.below(8) as u32;
        let m = rng.range(2 * n as u64, 5 * n as u64) as usize;
        let cnf = random_cnf(&mut rng, n, m);
        let mut proof = Vec::new();
        let format = if rng.chance(1, 2) { DratFormat::Text } else { DratFormat::Binary };
        for _ in 0..rng.below(12) {
            let len = rng.below(3) as usize;
            let c: Vec<Lit> = (0..len).map(|_| rng.lit(n)).collect();
            encode_step(format, rng.chance(1, 5), &c, &mut proof);
        }
        encode_step(format, false, &[], &mut proof);
        match check_drat(&cnf, &proof) {
            Ok(_) => {
                assert!(brute_sat(&cnf, n, &[]).is_none(), "accepted a proof of a satisfiable formula");
                accepted += 1;
            }
            Err(_) => rejected += 1,
        }
    }
    println!(
        "checker soundness: 30000 random proofs, {accepted} accepted (all for unsatisfiable formulas), {rejected} rejected"
    );
}

#[test]
fn checker_rejects_tampered_solver_proofs() {
    // A correct proof with one lemma replaced by a non-implied clause must fail at that step
    // (or still pass if the step was not needed, never for a satisfiable formula).
    let mut rng = Rng(0x7a);
    let mut caught = 0;
    for _ in 0..300 {
        let n = 30;
        let mut cnf = satkit::Cnf::with_vars(n);
        for _ in 0..140 {
            let c: Vec<Lit> = (0..3).map(|_| rng.lit(n)).collect();
            cnf.push(&c);
        }
        let mut s = Solver::new();
        s.record_proof(DratFormat::Text);
        cnf.load_into(&mut s);
        if s.solve() != Status::Unsat {
            continue;
        }
        let text = String::from_utf8(s.take_proof().unwrap().bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let adds: Vec<usize> = (0..lines.len()).filter(|&i| !lines[i].starts_with('d') && lines[i] != "0").collect();
        if adds.is_empty() {
            continue;
        }
        let k = adds[rng.below(adds.len() as u64) as usize];
        let mut t: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        t[k] = format!("{} 0", rng.lit(n));
        let tampered = t.join("\n") + "\n";
        if check_drat(&cnf, tampered.as_bytes()).is_err() {
            caught += 1;
        }
    }
    assert!(caught > 50, "tampering was caught only {caught} times");
    println!("tampered proofs: {caught} rejected");
}
