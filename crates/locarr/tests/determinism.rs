//! Same seed and move budget give the same array, for 1 and several threads.
use locarr::anneal::{GenOptions, Params};
use locarr::array::Spec;
use locarr::par::generate_parallel;

#[test]
fn generate_is_deterministic() {
    let levels = vec![3u8, 3, 2, 2, 2, 4];
    let spec = Spec::PAIRWISE;
    let opt = GenOptions { params: Params { seed: 42, moves: 400_000, ..Params::default() }, ..Default::default() };
    for threads in [1, 3] {
        let a = generate_parallel(&levels, &spec, &opt, threads, None).unwrap();
        let b = generate_parallel(&levels, &spec, &opt, threads, None).unwrap();
        assert_eq!(a.array, b.array);
        assert!(locarr::verify::check(&a.array, &spec).is_ok());
    }
}
