//! Gate: generated suites always pass the verifier and keep every constraint,
//! on 10,000 random problems (events, strength, constraints, kept tests), and
//! the feasibility rule matches brute force over all linear extensions.
use seqcov::{generate, verify, Options, Rng, Spec};

fn random_dag(v: usize, rng: &mut Rng) -> Vec<(u16, u16)> {
    // edges only from lower to higher rank of a random order: always acyclic
    let mut order: Vec<u16> = (0..v as u16).collect();
    for i in (1..v).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let m = rng.below(v + 1);
    (0..m)
        .filter_map(|_| {
            let (i, j) = (rng.below(v), rng.below(v));
            (i < j).then(|| (order[i], order[j]))
        })
        .collect()
}

fn random_valid_row(spec: &Spec, rng: &mut Rng) -> Vec<u16> {
    // repeated random insertion of events in an order compatible with the constraints
    let v = spec.events();
    let mut left: Vec<u16> = (0..v as u16).collect();
    let mut row = Vec::new();
    while !left.is_empty() {
        let ready: Vec<usize> = (0..left.len())
            .filter(|&i| left.iter().all(|&o| !spec.must_precede(o as usize, left[i] as usize)))
            .collect();
        let k = ready[rng.below(ready.len())];
        row.push(left.remove(k));
    }
    row
}

#[test]
fn ten_thousand_random_problems() {
    let mut rng = Rng::new(2026);
    let mut total_rows = 0usize;
    for case in 0..10_000u64 {
        let v = 2 + rng.below(6); // 2..7 events
        let t = 1 + rng.below(v.min(4)); // 1..min(v,4)
        let before = random_dag(v, &mut rng);
        let spec = Spec::new(v, t, &before).expect("acyclic by construction");
        let kept: Vec<Vec<u16>> = (0..rng.below(3)).map(|_| random_valid_row(&spec, &mut rng)).collect();
        let opts = Options { seed: case, candidates: 1 + rng.below(4), moves: rng.below(3000) as u64 };
        let rows = generate(&spec, &kept, &opts).expect("generate");
        assert_eq!(&rows[..kept.len()], &kept[..], "case {case}: kept tests changed");
        let rep = verify(&spec, &rows).expect("rows keep the constraints");
        assert!(rep.ok(), "case {case}: v={v} t={t} before={before:?}: {} uncovered", rep.uncovered);
        for r in &rows {
            for &(a, b) in &before {
                let pa = r.iter().position(|&e| e == a).unwrap();
                let pb = r.iter().position(|&e| e == b).unwrap();
                assert!(pa < pb, "case {case}: constraint {a}<{b} broken");
            }
        }
        total_rows += rows.len();
    }
    assert!(total_rows > 0);
}

/// All permutations of 0..v (Heap's algorithm).
fn perms(v: usize) -> Vec<Vec<u16>> {
    let mut a: Vec<u16> = (0..v as u16).collect();
    let mut out = vec![a.clone()];
    let mut c = vec![0usize; v];
    let mut i = 0;
    while i < v {
        if c[i] < i {
            if i % 2 == 0 { a.swap(0, i) } else { a.swap(c[i], i) }
            out.push(a.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}

#[test]
fn feasibility_matches_linear_extensions() {
    let mut rng = Rng::new(7);
    for _ in 0..300 {
        let v = 2 + rng.below(5); // up to 6 events
        let t = 1 + rng.below(v.min(3));
        let before = random_dag(v, &mut rng);
        let spec = Spec::new(v, t, &before).unwrap();
        // every linear extension, by brute force
        let exts: Vec<Vec<u16>> = perms(v)
            .into_iter()
            .filter(|p| before.iter().all(|&(a, b)| p.iter().position(|&e| e == a) < p.iter().position(|&e| e == b)))
            .collect();
        let mut brute = 0u64;
        for tup in perms(v).into_iter().map(|p| p[..t].to_vec()).collect::<std::collections::BTreeSet<_>>() {
            let inside = exts.iter().any(|row| {
                let pos: Vec<usize> = tup.iter().map(|&e| row.iter().position(|&x| x == e).unwrap()).collect();
                pos.windows(2).all(|w| w[0] < w[1])
            });
            assert_eq!(inside, spec.feasible(&tup), "v={v} t={t} before={before:?} tuple={tup:?}");
            brute += inside as u64;
        }
        assert_eq!(brute, spec.feasible_tuples());
    }
}

#[test]
fn deterministic_for_a_seed() {
    let spec = Spec::new(9, 3, &[(0, 4), (2, 7)]).unwrap();
    let o = Options { seed: 42, candidates: 4, moves: 50_000 };
    assert_eq!(generate(&spec, &[], &o).unwrap(), generate(&spec, &[], &o).unwrap());
}

#[test]
fn catalog_arrays_verify() {
    for (t, v, n, _) in seqcov::catalog_sizes() {
        let rows = seqcov::best(t, v).unwrap();
        assert_eq!(rows.len(), n, "t={t} v={v}");
        let spec = Spec::new(v, t, &[]).unwrap();
        assert!(verify(&spec, &rows).unwrap().ok(), "catalog t={t} v={v} fails");
    }
}
