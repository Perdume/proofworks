//! Every encoder against every assignment of its inputs, for every bound.

mod common;

use common::Rng;
use satkit::encode::{self, Guarded, Totalizer};
use satkit::{ClauseSink, Lit, Solver, Status, Var};

/// For each assignment of the inputs (as assumptions), the solver must agree with `holds`.
fn exhaustive(n: usize, build: &dyn Fn(&mut Solver, &[Lit]) -> Option<Lit>, holds: &dyn Fn(u32) -> bool) -> usize {
    let mut s = Solver::new();
    let inputs: Vec<Lit> = (0..n).map(|_| s.new_var().pos()).collect();
    let guard = build(&mut s, &inputs);
    let mut checked = 0;
    for bits in 0..(1u32 << n) {
        let mut a: Vec<Lit> = (0..n).map(|i| inputs[i].var().lit((bits >> i) & 1 == 1)).collect();
        if let Some(g) = guard {
            a.push(g);
        }
        let got = s.solve_with(&a) == Status::Sat;
        assert_eq!(got, holds(bits), "n={n} bits={bits:b}");
        checked += 1;
    }
    checked
}

#[test]
fn cardinality_encodings_exhaustive() {
    let mut total = 0;
    for n in 0..=9usize {
        for k in 0..=n + 1 {
            let pc = |b: u32| b.count_ones() as usize;
            total += exhaustive(
                n,
                &|s, x| {
                    encode::at_most_k(s, x, k);
                    None
                },
                &|b| pc(b) <= k,
            );
            total += exhaustive(
                n,
                &|s, x| {
                    encode::at_least_k(s, x, k);
                    None
                },
                &|b| pc(b) >= k,
            );
            total += exhaustive(
                n,
                &|s, x| {
                    encode::exactly_k(s, x, k);
                    None
                },
                &|b| pc(b) == k,
            );
            // Totalizer, both directions, built small and extended on demand.
            total += exhaustive(
                n,
                &|s, x| {
                    let mut t = Totalizer::new(s, x, 1, true);
                    let hi = t.at_most(s, k);
                    let lo = t.at_least(s, k);
                    // Both bounds under one guard: exactly k.
                    let g = s.new_var().pos();
                    for l in [hi, lo].into_iter().flatten() {
                        s.add_clause(&[!g, l]);
                    }
                    Some(g)
                },
                &|b| pc(b) == k,
            );
            // Upward-only totalizer: upper bounds.
            total += exhaustive(
                n,
                &|s, x| {
                    let mut t = Totalizer::new(s, x, 2, false);
                    t.at_most(s, k)
                },
                &|b| pc(b) <= k,
            );
        }
        total += exhaustive(
            n,
            &|s, x| {
                encode::at_most_one(s, x);
                None
            },
            &|b| b.count_ones() <= 1,
        );
        total += exhaustive(
            n,
            &|s, x| {
                encode::exactly_one(s, x);
                None
            },
            &|b| b.count_ones() == 1,
        );
    }
    println!(
        "cardinality: {total} assignments checked (sequential counter, totalizer both ways, at-most-one, n <= 9, every k)"
    );
}

#[test]
fn pseudo_boolean_exhaustive() {
    let mut rng = Rng(0x9b);
    let mut total = 0;
    for case in 0..600 {
        let n = 1 + rng.below(8) as usize;
        let maxw = [1, 3, 10, 1000][case % 4];
        // Weights include 0, repeats, and literals used twice or with both signs.
        let mut terms_idx: Vec<(usize, bool, u64)> = (0..n).map(|i| (i, true, rng.below(maxw + 1))).collect();
        for _ in 0..rng.below(3) {
            terms_idx.push((rng.below(n as u64) as usize, rng.chance(1, 2), rng.below(maxw + 1)));
        }
        let sum: u64 = terms_idx.iter().map(|t| t.2).sum();
        let k = rng.below(sum + 2);
        let value = |bits: u32| -> u64 {
            terms_idx.iter().filter(|&&(i, pos, _)| ((bits >> i) & 1 == 1) == pos).map(|t| t.2).sum()
        };
        let terms =
            |x: &[Lit]| -> Vec<(Lit, u64)> { terms_idx.iter().map(|&(i, pos, w)| (x[i].var().lit(pos), w)).collect() };
        total += exhaustive(
            n,
            &|s, x| {
                encode::pb_at_most(s, &terms(x), k);
                None
            },
            &|b| value(b) <= k,
        );
        total += exhaustive(
            n,
            &|s, x| {
                encode::pb_at_least(s, &terms(x), k);
                None
            },
            &|b| value(b) >= k,
        );
        total += exhaustive(
            n,
            &|s, x| {
                encode::pb_exactly(s, &terms(x), k);
                None
            },
            &|b| value(b) == k,
        );
    }
    println!(
        "pseudo-Boolean: {total} assignments checked (600 random constraints, weights up to 1000, repeated and opposite literals)"
    );
}

#[test]
fn guarded_constraints_only_bind_when_the_guard_holds() {
    for n in 1..=6usize {
        for k in 0..n {
            for guard_on in [false, true] {
                let mut s = Solver::new();
                let x: Vec<Lit> = (0..n).map(|_| s.new_var().pos()).collect();
                let g = s.new_var().pos();
                {
                    let mut gs = Guarded::new(&mut s, g);
                    encode::at_most_k(&mut gs, &x, k);
                }
                for bits in 0..(1u32 << n) {
                    let mut a: Vec<Lit> = (0..n).map(|i| x[i].var().lit((bits >> i) & 1 == 1)).collect();
                    a.push(g.var().lit(guard_on));
                    let expect = !guard_on || bits.count_ones() as usize <= k;
                    assert_eq!(s.solve_with(&a) == Status::Sat, expect);
                }
            }
        }
    }
}

#[test]
fn encoders_write_into_any_sink() {
    // The same constraint into a Cnf, loaded later, behaves like writing into the solver.
    let mut cnf = satkit::Cnf::new();
    let x: Vec<Lit> = (0..6).map(|_| ClauseSink::new_var(&mut cnf).pos()).collect();
    encode::exactly_k(&mut cnf, &x, 2);
    let mut s = Solver::new();
    cnf.load_into(&mut s);
    let mut count = 0;
    let mut block: Vec<Lit>;
    while s.solve() == Status::Sat {
        count += 1;
        block = x.iter().map(|&l| if s.model_value(l) == Some(true) { !l } else { l }).collect();
        s.add_clause(&block);
    }
    assert_eq!(count, 15, "C(6,2) solutions");
    let _ = Var::new(0);
}
