//! Worker threads and wall-clock budgets (`std` only).

use std::time::Instant;

use crate::anneal::{GenOptions, Generated, generate};
use crate::array::Spec;

/// Runs `threads` independent [`generate`] calls (seeds `seed + i`) and returns the
/// smallest array (ties: lowest thread). Deterministic for a fixed thread count
/// unless `deadline` cuts a run short.
pub fn generate_parallel(levels: &[u8], spec: &Spec, opt: &GenOptions, threads: usize, deadline: Option<Instant>) -> Option<Generated> {
    let threads = threads.max(1);
    let results: Vec<Option<Generated>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..threads)
            .map(|i| {
                let mut o = opt.clone();
                o.params.seed = opt.params.seed.wrapping_add(i as u64);
                sc.spawn(move || {
                    let mut stop = || deadline.is_some_and(|d| Instant::now() >= d);
                    generate(levels, spec, &o, &mut stop)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().expect("worker panicked")).collect()
    });
    results.into_iter().flatten().min_by_key(|g| g.array.rows)
}
