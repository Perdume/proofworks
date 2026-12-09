//! Gate 6: on small random constrained models, the exclusion mask must match
//! brute-force enumeration of all valid rows, and generated arrays must have
//! no invalid row and cover every coverable tuple.
#![allow(clippy::needless_range_loop)]

use covarr::anneal::NoStop;
use covarr::array::{Array, Sym};
use covarr::constraint::{Formula, Tri};
use covarr::engine::{Options, Problem, generate};
use covarr::model::Model;
use covarr::rng::Rng;
use covarr::verify::verify_space;

fn random_formula(levels: &[u16], rng: &mut Rng) -> Formula {
    let k = levels.len();
    let unary = |rng: &mut Rng| {
        let c = rng.below(k);
        let allowed: Vec<bool> = (0..levels[c]).map(|_| rng.below(3) > 0).collect();
        Formula::Unary { col: c, allowed }
    };
    match rng.below(4) {
        // forbidden pair / triple
        0 | 1 => {
            let m = 2 + rng.below(2);
            let mut cols: Vec<usize> = (0..k).collect();
            rng.shuffle(&mut cols);
            Formula::negate(Formula::And(
                cols[..m]
                    .iter()
                    .map(|&c| {
                        let x = rng.below(levels[c] as usize);
                        Formula::Unary { col: c, allowed: (0..levels[c] as usize).map(|y| y == x).collect() }
                    })
                    .collect(),
            ))
        }
        // implication between unary predicates
        2 => Formula::implies(unary(rng), unary(rng)),
        // binary relation between two columns
        _ => {
            let a = rng.below(k);
            let mut b = rng.below(k);
            if b == a {
                b = (a + 1) % k;
            }
            let w = levels[b] as usize;
            let table = (0..levels[a] as usize * w).map(|_| rng.below(5) > 0).collect();
            Formula::Binary { a, b, width: w, table }
        }
    }
}

fn rows_of(levels: &[u16]) -> Vec<Vec<Sym>> {
    let mut out = vec![vec![]];
    for &v in levels {
        let mut next = Vec::new();
        for r in &out {
            for x in 0..v {
                let mut r2 = r.clone();
                r2.push(x);
                next.push(r2);
            }
        }
        out = next;
    }
    out
}

fn two_valued(f: &Formula, row: &[Sym]) -> bool {
    // Full rows never evaluate to Unknown.
    match f.eval(row) {
        Tri::True => true,
        Tri::False => false,
        Tri::Unknown => panic!("unknown on a full row"),
    }
}

#[test]
fn exclusion_mask_and_generation_match_brute_force() {
    let mut rng = Rng::new(2026);
    let mut checked = 0;
    for case in 0..60 {
        let k = 4 + rng.below(4);
        let levels: Vec<u16> = (0..k).map(|_| 2 + rng.below(3) as u16).collect();
        let t = 2 + (case % 3 == 0) as usize;
        let nf = 1 + rng.below(5);
        let formulas: Vec<Formula> = (0..nf).map(|_| random_formula(&levels, &mut rng)).collect();
        let p = Problem { levels: levels.clone(), strength: t, constraints: formulas.clone(), ..Default::default() };
        let all = rows_of(&levels);
        let valid: Vec<&Vec<Sym>> = all.iter().filter(|r| formulas.iter().all(|f| two_valued(f, r))).collect();
        let prep = match p.prepare() {
            Ok(pr) => pr,
            Err(covarr::engine::Error::Unsatisfiable) => {
                assert!(valid.is_empty(), "case {case}: solver says unsatisfiable but {} valid rows exist", valid.len());
                continue;
            }
            Err(e) => panic!("case {case}: {e:?}"),
        };
        assert!(!valid.is_empty());
        // Brute-force coverable tuples.
        let mut coverable = vec![false; prep.space.total()];
        for r in &valid {
            for s in 0..prep.space.num_sets() {
                coverable[prep.space.index_of(s, r) as usize] = true;
            }
        }
        for g in 0..prep.space.total() {
            assert_eq!(!coverable[g], prep.excluded.get(g).copied().unwrap_or(false), "case {case}: tuple {g} exclusion mismatch");
        }
        let o = Options { seed: case as u64, max_moves: 300_000, patience: 50_000, ..Default::default() };
        let out = generate(&p, &o, &mut NoStop).unwrap();
        for r in 0..out.array.rows() {
            assert!(formulas.iter().all(|f| two_valued(f, out.array.row(r))), "case {case}: invalid row");
        }
        let rep = verify_space(&out.array, &prep.space, |g| coverable[g as usize]);
        assert!(rep.ok(), "case {case}: {} coverable tuples missing", rep.missing);
        assert!(out.array.rows() >= out.lower_bound);
        checked += 1;
    }
    assert!(checked >= 40, "only {checked} satisfiable cases");
}

#[test]
fn pict_model_constraints_brute_force() {
    let src = "OS: Win, Mac, Linux\nBrowser: Edge, Safari, Firefox, Chrome\nArch: x86, arm\nRAM: 4, 8, 16\n\
               IF [OS] = \"Mac\" THEN [Browser] <> \"Edge\";\n\
               IF [Browser] = \"Safari\" THEN [OS] = \"Mac\";\n\
               IF [OS] IN {\"Win\", \"Linux\"} AND [Arch] = \"arm\" THEN [RAM] >= 8 ELSE [RAM] <> 16;\n\
               [OS] <> \"Linux\" OR [Browser] LIKE \"F*\" OR [Browser] = \"Chrome\";\n";
    let m = Model::parse(src, ',', false).unwrap();
    let p = m.problem(2);
    let prep = p.prepare().unwrap();
    let all = rows_of(&m.levels());
    let valid: Vec<&Vec<Sym>> = all.iter().filter(|r| m.constraints.iter().all(|f| two_valued(f, r))).collect();
    // Spot-check semantics against a hand-written oracle.
    for r in &all {
        let (os, br, arch, ram) = (r[0], r[1], r[2], r[3]);
        let ok = !(os == 1 && br == 0)
            && !(br == 1 && os != 1)
            && (if (os == 0 || os == 2) && arch == 1 { ram >= 1 } else { ram != 2 })
            && (os != 2 || br == 2 || br == 3);
        assert_eq!(ok, valid.contains(&r), "row {r:?}");
    }
    let o = Options { max_moves: 500_000, ..Default::default() };
    let out = generate(&p, &o, &mut NoStop).unwrap();
    let mut a = Array::new(m.levels());
    for r in 0..out.array.rows() {
        assert!(valid.contains(&&out.array.row(r).to_vec()));
        a.push_row(out.array.row(r));
    }
    assert!(verify_space(&a, &prep.space, |g| !prep.excluded[g as usize]).ok());
}

#[test]
fn seed_rows_are_kept() {
    use covarr::constraint::UNSET;
    let src = "A: a1, a2, a3\nB: b1, b2, b3\nC: c1, c2\nD: d1, d2, d3, d4\nIF [A] = \"a1\" THEN [D] <> \"d4\";\n";
    let m = Model::parse(src, ',', false).unwrap();
    let mut p = m.problem(2);
    p.seeds = m.parse_rows("A\tB\tD\na2\tb3\td4\n\tb1\t\na3\t\td1\n").unwrap();
    assert_eq!(p.seeds[0], vec![1, 2, UNSET, 3]);
    let o = Options { max_moves: 400_000, ..Default::default() };
    let out = generate(&p, &o, &mut NoStop).unwrap();
    let prep = p.prepare().unwrap();
    for (i, s) in p.seeds.iter().enumerate() {
        let row = out.array.row(i);
        for (c, &x) in s.iter().enumerate() {
            if x != UNSET {
                assert_eq!(row[c], x, "seed {i} column {c}");
            }
        }
    }
    for r in 0..out.array.rows() {
        assert!(prep.cons.valid(out.array.row(r)));
    }
    assert!(verify_space(&out.array, &prep.space, |g| !prep.excluded[g as usize]).ok());
}

#[test]
fn bad_seed_names_its_row() {
    use covarr::engine::Error;
    let src = "A: a1, a2, a3\nB: b1, b2, b3\nD: d1, d2, d3, d4\nIF [A] = \"a1\" THEN [D] <> \"d4\";\n";
    let m = Model::parse(src, ',', false).unwrap();
    let mut p = m.problem(2);
    // The third seed row breaks the constraint; the first two are fine.
    p.seeds = m.parse_rows("A\tB\tD\na2\tb3\td4\n\tb1\t\na1\t\td4\n").unwrap();
    let o = Options { max_moves: 10_000, ..Default::default() };
    match generate(&p, &o, &mut NoStop) {
        Err(Error::BadSeed(i)) => assert_eq!(i, 2),
        other => panic!("expected BadSeed(2), got {:?}", other.map(|o| o.array.rows())),
    }
}

/// Seeded cells stay fixed when the annealer forces a tuple into a seed row
/// under constraints (a move that would overwrite a fixed cell of a
/// constrained column is rejected). Before the fix the fourth seed row below
/// lost `P2 = v0` within 1,000 moves.
#[test]
fn constrained_moves_keep_seeded_cells() {
    use covarr::constraint::UNSET;
    let src = "P0: v0, v1, v2, v3\nP1: v0, v1, v2, v3\nP2: v0, v1, v2, v3\nP3: v0, v1\nP4: v0, v1, v2, v3\nNOT ([P1] = \"v2\" AND [P2] = \"v0\");\n";
    let m = Model::parse(src, ',', false).unwrap();
    let seeds = "P0\tP1\tP2\tP3\tP4\nv0\tv1\tv1\t\tv1\nv1\tv0\tv1\tv0\tv3\nv1\tv3\tv1\tv1\tv0\nv1\t\tv0\tv1\tv2\nv1\tv3\tv0\tv0\tv3\n";
    let mut rng = Rng::new(99);
    let mut cases = vec![(m, seeds.to_string())];
    // Random constrained models with random partial seed rows.
    for _ in 0..60 {
        let k = 3 + rng.below(4);
        let mut text = String::new();
        let levels: Vec<usize> = (0..k).map(|_| 2 + rng.below(3)).collect();
        for (i, &v) in levels.iter().enumerate() {
            text.push_str(&format!("P{i}: {}\n", (0..v).map(|j| format!("v{j}")).collect::<Vec<_>>().join(", ")));
        }
        for _ in 0..1 + rng.below(3) {
            let (a, b) = (rng.below(k), rng.below(k));
            if a != b {
                text.push_str(&format!("NOT ([P{a}] = \"v{}\" AND [P{b}] = \"v{}\");\n", rng.below(levels[a]), rng.below(levels[b])));
            }
        }
        let mut tsv = (0..k).map(|i| format!("P{i}")).collect::<Vec<_>>().join("\t") + "\n";
        for _ in 0..1 + rng.below(6) {
            let cells: Vec<String> = levels.iter().map(|&v| if rng.below(3) == 0 { String::new() } else { format!("v{}", rng.below(v)) }).collect();
            tsv.push_str(&cells.join("\t"));
            tsv.push('\n');
        }
        cases.push((Model::parse(&text, ',', false).unwrap(), tsv));
    }
    let mut kept = 0;
    for (i, (m, seeds)) in cases.iter().enumerate() {
        let mut p = m.problem(2);
        p.seeds = m.parse_rows(seeds).unwrap();
        let o = Options { max_moves: 100_000, ..Default::default() };
        let Ok(out) = generate(&p, &o, &mut NoStop) else {
            continue; // a random seed row that no valid row extends
        };
        let prep = p.prepare().unwrap();
        for (s, seed) in p.seeds.iter().enumerate() {
            for (c, &x) in seed.iter().enumerate() {
                assert!(x == UNSET || out.array.get(s, c) == x, "case {i}: seed {s} column {c}\n{seeds}");
            }
        }
        for r in 0..out.array.rows() {
            assert!(prep.cons.valid(out.array.row(r)), "case {i}: row {r} invalid");
        }
        assert!(verify_space(&out.array, &prep.space, |g| prep.excluded.is_empty() || !prep.excluded[g as usize]).ok(), "case {i}");
        kept += 1;
    }
    assert!(kept >= 40, "only {kept} cases generated");
}
