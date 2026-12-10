//! `locate` against the definition: 10,000 planted faults on generated arrays.
//!
//! For each of 100 random factor lists (2..=8 factors, 2..=5 values, strength 2 or 3)
//! `generate` builds a (1bar,t)-locating array; then 100 random causes (one random
//! interaction, or none) are planted, the pass/fail column is simulated, and
//! `locate` must return exactly the planted cause. A brute-force scan of the
//! definition (row sets recomputed cell by cell) must agree on every answer.
use locarr::anneal::{GenOptions, Params, generate};
use locarr::array::{Array, Spec};
use locarr::interact::{Interaction, Tuples};
use locarr::locate::{locate, simulate};
use locarr::rng::Rng;
use locarr::verify::check;

fn brute(a: &Array, t: usize, fail: &[bool]) -> Vec<Vec<Interaction>> {
    let tu = Tuples::new(&a.levels, t);
    let mut out = Vec::new();
    if !fail.iter().any(|&x| x) {
        out.push(Vec::new());
    }
    for id in 0..tu.interactions() {
        let it = tu.decode(id);
        let rows: Vec<bool> = (0..a.rows).map(|r| it.iter().all(|&(c, s)| a.get(r, c) == s)).collect();
        if rows.iter().any(|&x| x) && rows == fail {
            out.push(vec![it]);
        }
    }
    out
}

#[test]
fn ten_thousand_planted_faults() {
    let mut rng = Rng::new(2026);
    let mut cases = 0;
    for arr_i in 0..100 {
        let t = if arr_i % 5 == 4 { 3 } else { 2 };
        let k = t + 1 + rng.below(if t == 2 { 6 } else { 3 });
        let levels: Vec<u8> = (0..k).map(|_| 2 + rng.below(if t == 2 { 4 } else { 2 }) as u8).collect();
        let spec = Spec { d: 1, t, bar: true };
        let opt = GenOptions { params: Params { seed: arr_i as u64 + 1, moves: 150_000, ..Params::default() }, tries: 1, ..Default::default() };
        let g = generate(&levels, &spec, &opt, &mut || false).expect("generate");
        let a = g.array;
        assert!(check(&a, &spec).is_ok(), "generated array is not locating: {levels:?}");
        let tu = Tuples::new(&levels, t);
        for c in 0..100 {
            let cause: Vec<Interaction> = if c % 10 == 0 { vec![] } else { vec![tu.decode(rng.below(tu.interactions()))] };
            let fail = simulate(&a, &cause);
            let dg = locate(&a, t, 1, &fail);
            assert_eq!(dg.explanations, vec![cause.clone()], "levels {levels:?} cause {cause:?}");
            assert_eq!(dg.explanations, brute(&a, t, &fail));
            cases += 1;
        }
    }
    assert_eq!(cases, 10_000);
}

#[test]
fn two_faults_are_reported_not_hidden() {
    // two simultaneous faults on a (1bar,2) array: locate with d = 2 finds the pair among
    // its explanations whenever the pair's rows are not shared by another pair
    let levels = vec![2u8; 8];
    let spec = Spec::PAIRWISE;
    let g = generate(&levels, &spec, &GenOptions::default(), &mut || false).unwrap();
    let a = g.array;
    let tu = Tuples::new(&levels, 2);
    let mut rng = Rng::new(5);
    for _ in 0..500 {
        let x = tu.decode(rng.below(tu.interactions()));
        let y = tu.decode(rng.below(tu.interactions()));
        if x == y {
            continue;
        }
        let fail = simulate(&a, &[x.clone(), y.clone()]);
        let dg = locate(&a, 2, 2, &fail);
        let (p, q) = if x < y { (x, y) } else { (y, x) };
        let hit = dg.explanations.iter().any(|e| e.len() == 2 && ((e[0] == p && e[1] == q) || (e[0] == q && e[1] == p)));
        let single = dg.explanations.iter().any(|e| e.len() == 1);
        // either the pair is listed, or one interaction alone covers both row sets
        assert!(hit || single, "pair lost: {p:?} {q:?}");
        for s in &dg.suspects {
            let rows: Vec<bool> = (0..a.rows).map(|r| s.iter().all(|&(c, v)| a.get(r, c) == v)).collect();
            assert!(rows.iter().zip(&fail).all(|(&r, &f)| !r || f), "a suspect appears in a passing test");
        }
    }
}
