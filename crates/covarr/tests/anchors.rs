//! Gate 4: known exact covering array numbers are reproduced.
#![allow(clippy::needless_range_loop)]
use covarr::anneal::NoStop;
use covarr::array::Array;
use covarr::coset::{self, Knobs};
use covarr::cyclic::{Group, Spec, search};
use covarr::engine::{Options, Problem, generate};
use covarr::rng::Rng;
use covarr::seeds::Constructor;
use covarr::verify::verify_uniform;

#[test]
fn can_2_13_3_is_15_by_search() {
    // No construction gives 15 here: the annealer must find it from the greedy start.
    let o = Options { seed: 1, max_moves: 4_000_000, constructions: false, ..Default::default() };
    let out = generate(&Problem::uniform(2, 13, 3), &o, &mut NoStop).unwrap();
    assert!(verify_uniform(&out.array, 2).ok());
    assert_eq!(out.array.rows(), 15);
}

#[test]
fn can_3_20_2_is_18_by_construction() {
    // Roux doubling of the 12-run Plackett-Burman design and Kleitman-Spencer CA(6;2,10,2).
    let b = Constructor::new().best(3, 20, 2).unwrap();
    assert_eq!(b.array.rows(), 18, "{}", b.how);
    assert!(verify_uniform(&b.array, 3).ok());
    let out = generate(&Problem::uniform(3, 20, 2), &Options { max_moves: 100_000, structured_moves: 0, ..Default::default() }, &mut NoStop).unwrap();
    assert_eq!(out.array.rows(), 18);
}

#[test]
fn ca_45_3_14_3_by_affine_symbol_group() {
    // Best known size (arXiv:2510.17596 lists CAN(3,14,3) = 45): a 7-row base
    // array developed under AGL(1,3) plus the 3 constant rows, 6*7 + 3 = 45.
    let spec = Spec { group: Group::Affine, constant_rows: true, cyclic_cols: false };
    let mut rng = Rng::new(1);
    let a = search(3, 14, 3, spec, 9, 7, 20_000_000, 500_000, &mut rng, &mut NoStop).unwrap();
    assert_eq!(a.rows(), 45);
    assert!(verify_uniform(&a, 3).ok());
}

#[test]
fn ca_363_4_30_3_by_affine_group_and_column_rotations() {
    // arXiv:1509.03547 (2015) gives 363 for CAN(4,30,3) (previously 393) from
    // two starter rows developed under PGL(2,2) on the symbols and the 30
    // cyclic column shifts, plus constant rows. Same structure here:
    // AGL(1,3) (= S_3) x Z_30, 2 base rows: 6 * 2 * 30 + 3 = 363.
    let spec = Spec { group: Group::Affine, constant_rows: true, cyclic_cols: true };
    let mut rng = Rng::new(1);
    let a = search(4, 30, 3, spec, 3, 2, 6_000_000, 500_000, &mut rng, &mut NoStop).unwrap();
    assert_eq!(a.rows(), 363);
    assert!(verify_uniform(&a, 4).ok());
}

#[test]
fn can_4_13_2_is_32_certificate() {
    // CAN(4,13,2) = 32 (arXiv:1711.10040). The certificate is a union of 8
    // cosets of the binary [13,2] code spanned by 0111011100101 and
    // 1011110010011 (research/covarr/anchors/flip_sat.py, CaDiCaL, 1.7 s).
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/anchors/CA_32_4_13_2.ca");
    let text = std::fs::read_to_string(path).expect("anchor certificate CA_32_4_13_2.ca");
    let text = text.as_str();
    let (a, t) = Array::parse_certificate(text).unwrap();
    assert_eq!((a.rows(), t, a.cols(), a.uniform_level()), (32, 4, 13, Some(2)));
    assert!(verify_uniform(&a, 4).ok());
}

#[test]
fn ca_32_4_13_2_by_coset_union() {
    // The same structure found by covarr's own annealer over the generator
    // and the 8 coset leaders. Time to success depends strongly on the seed
    // (from under a second to minutes), so this test pins one fast seed.
    let kn = Knobs { gen_every: 2, ..Default::default() };
    let mut rng = Rng::new(3);
    let a = coset::search_with(4, 13, 2, 2, 8, 20_000_000, 100_000, kn, &mut rng, &mut NoStop).unwrap();
    assert_eq!(a.rows(), 32);
    assert!(verify_uniform(&a, 4).ok());
}

#[test]
fn ca_32_4_13_2_by_leader_tabu_every_seed() {
    // With the generator fixed to a balanced [13,2] code (one zero column,
    // each nonzero column type 4 times) the quotient tabu search over the 7
    // free coset leaders finds CA(32;4,13,2) from every seed tried (200 of
    // 200 in research/covarr/coset32), each in a few thousand steps.
    let gens = coset::balanced_generator(13, 2, 2, 1);
    for seed in 1..=20 {
        let r = coset::leaders_tabu_run(4, 13, 2, &gens, 8, u64::MAX, 100_000_000, 8, &mut Rng::new(seed), &mut NoStop);
        let a = r.array.unwrap_or_else(|| panic!("seed {seed}: {} classes left", r.best_uncovered));
        assert_eq!(a.rows(), 32);
        assert!(verify_uniform(&a, 4).ok(), "seed {seed}");
    }
}

#[test]
fn ca_pipeline_reaches_32_for_4_13_2() {
    // Gate: the plain `ca` pipeline reaches CAN(4,13,2) = 32 through its
    // coset-union stage, for several seeds, with deterministic budgets.
    for seed in [1, 2, 7] {
        let o = Options { seed, max_moves: 20_000, structured_moves: 0, coset_work: 200_000_000, ..Default::default() };
        let out = generate(&Problem::uniform(4, 13, 2), &o, &mut NoStop).unwrap();
        assert!(verify_uniform(&out.array, 4).ok());
        assert_eq!(out.array.rows(), 32, "seed {seed}: {}", out.start_how);
        assert!(out.start_how.starts_with("coset union"), "{}", out.start_how);
    }
}

#[test]
fn ca_pipeline_starts_from_a_cphf_when_it_is_smaller() {
    // CA(159; 4, 10, 3) from a CPHF(2; 10, 3, 4) in Sherwood's affine form
    // (2 * (81 - 3) + 3 rows), against 195 for the Bush-based construction.
    let o = Options { max_moves: 1, structured_moves: 0, coset_work: 0, ..Default::default() };
    let out = generate(&Problem::uniform(4, 10, 3), &o, &mut NoStop).unwrap();
    assert!(verify_uniform(&out.array, 4).ok());
    assert!(out.start_how.starts_with("covering perfect hash family"), "{}", out.start_how);
    assert!(out.array.rows() <= 159, "{} rows: {}", out.array.rows(), out.start_how);
    // With the stage off the start is the algebraic construction again.
    let o = Options { cphf_work: 0, ..o };
    let out = generate(&Problem::uniform(4, 10, 3), &o, &mut NoStop).unwrap();
    assert!(!out.start_how.contains("perfect hash"), "{}", out.start_how);
}
