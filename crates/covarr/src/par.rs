//! Multi-threaded, wall-clock-bounded generation (requires `std`).
//!
//! Workers run independent reducers from the same starting array in
//! epochs. After each epoch every worker that is behind adopts the smallest
//! array found so far (ties go to the lowest worker index), so the workers
//! share progress. With a move budget and no time limit the result is
//! deterministic for a given seed and thread count.

use std::time::{Duration, Instant};
use std::vec::Vec;

use crate::anneal::{Reducer, State, Stop};
use crate::array::Array;
use crate::constraint::UNSET;
use crate::engine::{Error, Options, Outcome, Problem};
use crate::rng::Rng;

/// Wall-clock stop.
#[derive(Clone, Copy, Debug)]
pub struct Deadline(pub Option<Instant>);

impl Stop for Deadline {
    fn expired(&mut self) -> bool {
        self.0.is_some_and(|d| Instant::now() >= d)
    }
}

/// Parallel generation knobs on top of [`Options`].
#[derive(Clone, Debug)]
pub struct ParOptions {
    /// Number of worker threads (>= 1).
    pub threads: usize,
    /// Wall-clock limit for the reduction phase (None = move budget only).
    pub time_limit: Option<Duration>,
    /// Moves per worker per epoch.
    pub epoch_moves: u64,
}

impl Default for ParOptions {
    fn default() -> Self {
        ParOptions { threads: 1, time_limit: None, epoch_moves: 2_000_000 }
    }
}

/// Progress callback payload.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    pub rows: usize,
    pub moves: u64,
    pub elapsed: Duration,
}

/// A start array and how it was found, if a stage found one.
type Found = Option<(Array, String)>;

fn threads_for(po: &ParOptions) -> usize {
    po.threads.max(1)
}

/// Generates with `po.threads` workers. `o.max_moves` is the budget per
/// worker. `progress` is called whenever the global best improves.
pub fn generate_parallel(p: &Problem, o: &Options, po: &ParOptions, progress: &mut dyn FnMut(Progress)) -> Result<Outcome, Error> {
    let t0 = Instant::now();
    let deadline = Deadline(po.time_limit.map(|d| t0 + d));
    let prep = p.prepare()?;
    let mut rng = Rng::new(o.seed);
    let (mut start, mut how) = prep.start_basic(p, o, &mut rng)?;
    {
        let mut dl = Deadline(po.time_limit.map(|d| t0 + d.mul_f64(0.10)));
        if let Some((a, h)) = prep.cphf_start(p, o, start.rows(), &mut dl) {
            start = a;
            how = h;
        }
    }
    // Coset-union jobs, spread over the threads; each job has its own random
    // stream and work budget, so the result does not depend on the thread
    // count. With a time limit the stage ends at 15% of it.
    if let Some((t, k, v)) = prep.coset_target(p, o) {
        let jobs = crate::coset::portfolio(t, k, v, start.rows());
        let n = threads_for(po).min(jobs.len()).max(1);
        let cdl = Deadline(po.time_limit.map(|d| t0 + d.mul_f64(0.15)));
        let known = start.rows();
        let mut crng = crate::engine::coset_rng(o.seed);
        let rngs: Vec<Rng> = (0..jobs.len()).map(|j| crng.fork(j as u64)).collect();
        let mut results: Vec<Found> = (0..jobs.len()).map(|_| None).collect();
        std::thread::scope(|s| {
            let mut slots: Vec<Vec<(usize, &mut Found)>> = (0..n).map(|_| Vec::new()).collect();
            for (j, slot) in results.iter_mut().enumerate() {
                slots[j % n].push((j, slot));
            }
            for mine in slots {
                let (prep, jobs, rngs) = (&prep, &jobs, &rngs);
                let mut dl = cdl;
                s.spawn(move || {
                    for (j, slot) in mine {
                        let mut r = rngs[j].clone();
                        *slot = prep.coset_job(p, t, k, v, jobs[j], known, o.coset_work, &mut r, &mut dl);
                    }
                });
            }
        });
        for (a, h) in results.into_iter().flatten() {
            if a.rows() < start.rows() {
                start = a;
                how = h;
            }
        }
        progress(Progress { rows: start.rows(), moves: 0, elapsed: t0.elapsed() });
    }
    // Symbol-group searches, one structure per thread, within 40% of the time.
    if let Some((t, k, v)) = prep.structured_target(p, o) {
        let specs = crate::cyclic::specs(v, t, k);
        let n = threads_for(po);
        let sdl = Deadline(po.time_limit.map(|d| t0 + d.mul_f64(0.4)));
        let known = start.rows();
        let mut results: Vec<Option<(Array, String)>> = (0..n).map(|_| None).collect();
        let rngs: Vec<Rng> = (0..n).map(|i| rng.fork(1000 + i as u64)).collect();
        std::thread::scope(|s| {
            for (i, (slot, mut r)) in results.iter_mut().zip(rngs).enumerate() {
                let spec = specs[i % specs.len()];
                let prep = &prep;
                let mut dl = sdl;
                s.spawn(move || *slot = prep.structured(p, t, k, v, spec, known, o.structured_moves, o.patience / 4, &mut r, &mut dl));
            }
        });
        for (a, h) in results.into_iter().flatten() {
            if a.rows() < start.rows() {
                start = a;
                how = h;
            }
        }
        progress(Progress { rows: start.rows(), moves: 0, elapsed: t0.elapsed() });
    }
    let cons = (!prep.cons.is_empty()).then_some(&prep.cons);
    let threads = po.threads.max(1);
    let mut fixed = Vec::new();
    for (r, s) in p.seeds.iter().enumerate() {
        for (c, &x) in s.iter().enumerate() {
            if x != UNSET {
                fixed.push((r, c));
            }
        }
    }
    let mut workers: Vec<(Reducer<'_>, Rng)> = (0..threads)
        .map(|i| {
            let mut st = State::new(&prep.space, cons, &start, &prep.excluded);
            if !p.seeds.is_empty() {
                st.pin(p.seeds.len(), &fixed);
            }
            // Portfolio: workers differ in how many candidate rows a move compares.
            let mut params = o.params.clone();
            if i > 0 {
                params.sample = [4, 16, 8, 2][i % 4];
            }
            (Reducer::new(st, params, o.patience), rng.fork(i as u64))
        })
        .collect();
    let mut best: Array = start.clone();
    progress(Progress { rows: best.rows(), moves: 0, elapsed: t0.elapsed() });
    let mut spent = 0u64;
    while spent < o.max_moves && best.rows() > prep.lower_bound {
        if deadline.0.is_some_and(|d| Instant::now() >= d) {
            break;
        }
        let epoch = po.epoch_moves.min(o.max_moves - spent);
        let lb = prep.lower_bound;
        if threads == 1 {
            let (red, r) = &mut workers[0];
            let mut dl = deadline;
            red.run(r, epoch, lb, &mut dl, &mut |_| {});
        } else {
            std::thread::scope(|s| {
                for (red, r) in workers.iter_mut() {
                    let mut dl = deadline;
                    s.spawn(move || red.run(r, epoch, lb, &mut dl, &mut |_| {}));
                }
            });
        }
        spent += epoch;
        // Global best (lowest index wins ties).
        let (bi, brows) = workers.iter().enumerate().map(|(i, w)| (i, w.0.best.rows())).min_by_key(|&(i, r)| (r, i)).unwrap();
        if brows < best.rows() {
            best = workers[bi].0.best.clone();
            let moves = workers.iter().map(|w| w.0.state.moves).sum();
            progress(Progress { rows: best.rows(), moves, elapsed: t0.elapsed() });
        }
        for (i, w) in workers.iter_mut().enumerate() {
            if i != bi && w.0.best.rows() > best.rows() {
                w.0.adopt(&best);
            }
        }
    }
    let moves = workers.iter().map(|w| w.0.state.moves).sum();
    Ok(Outcome {
        array: best,
        start_rows: start.rows(),
        start_how: how,
        moves,
        lower_bound: prep.lower_bound,
        required: prep.space.total() - prep.excluded_count(),
        excluded: prep.excluded_count(),
    })
}
