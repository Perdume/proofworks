//! Gate 5: identical inputs, seed and move budget give identical arrays,
//! single- and multi-threaded.
#![allow(clippy::needless_range_loop)]
use covarr::anneal::NoStop;
use covarr::engine::{Options, Problem, generate};
use covarr::par::{ParOptions, generate_parallel};

#[test]
fn same_seed_same_array() {
    let p = Problem::uniform(3, 12, 3);
    let o = Options { seed: 42, max_moves: 600_000, constructions: false, ..Default::default() };
    let a = generate(&p, &o, &mut NoStop).unwrap().array;
    let b = generate(&p, &o, &mut NoStop).unwrap().array;
    assert_eq!(a, b);
    let o2 = Options { seed: 43, ..o.clone() };
    let c = generate(&p, &o2, &mut NoStop).unwrap().array;
    assert_ne!(a, c, "different seeds should explore differently");
    for threads in [1, 3] {
        let po = ParOptions { threads, time_limit: None, epoch_moves: 200_000 };
        let x = generate_parallel(&p, &o, &po, &mut |_| {}).unwrap().array;
        let y = generate_parallel(&p, &o, &po, &mut |_| {}).unwrap().array;
        assert_eq!(x, y, "threads={threads}");
    }
}

#[test]
fn symbol_group_phase_is_deterministic() {
    let p = Problem::uniform(3, 10, 3);
    let o = Options { seed: 7, max_moves: 200_000, structured_moves: 400_000, ..Default::default() };
    for threads in [1, 3] {
        let po = ParOptions { threads, time_limit: None, epoch_moves: 100_000 };
        let x = generate_parallel(&p, &o, &po, &mut |_| {}).unwrap();
        let y = generate_parallel(&p, &o, &po, &mut |_| {}).unwrap();
        assert_eq!(x.array, y.array, "threads={threads}");
        assert!(x.start_how.contains("symbol-group") || x.start_rows <= 45, "{}", x.start_how);
    }
}
