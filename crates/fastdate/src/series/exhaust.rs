//! Parallel exhaustive scan of an integer interval.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::vec::Vec;

/// What an exhaustive scan found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scan {
    /// Largest interval around `x0` on which every input is correct.
    pub lo: i128,
    pub hi: i128,
    pub fail_below: Option<i128>,
    pub fail_above: Option<i128>,
    /// Number of wrong inputs in the whole domain.
    pub bad: u64,
    /// Number of inputs evaluated.
    pub n: u64,
}

const CHUNK: i128 = 1 << 22;

/// Evaluates `good(x)` for every `x` in `dom_lo..=dom_hi` (at most 2^40 values) with
/// `threads` threads. `x0` splits the domain so that no chunk straddles it.
pub fn scan<F: Fn(i64) -> bool + Sync>(dom_lo: i64, dom_hi: i64, x0: i64, threads: usize, good: F) -> Scan {
    scan_chunks(dom_lo, dom_hi, x0, threads, |a, b| {
        let (mut first, mut last, mut cnt) = (None, None, 0u64);
        let mut x = a;
        loop {
            if !good(x) {
                if first.is_none() {
                    first = Some(x);
                }
                last = Some(x);
                cnt += 1;
            }
            if x == b {
                break;
            }
            x += 1;
        }
        (first, last, cnt)
    })
}

/// [`scan`] with a chunk evaluator: `chunk(a, b)` returns the first and last wrong
/// input of `a..=b` and the number of wrong inputs (so it can keep state across `x`).
pub fn scan_chunks<F: Fn(i64, i64) -> (Option<i64>, Option<i64>, u64) + Sync>(dom_lo: i64, dom_hi: i64, x0: i64, threads: usize, chunk: F) -> Scan {
    assert!(dom_lo <= x0 && x0 <= dom_hi);
    // chunks: [start, end] inclusive, none straddling x0
    let mut chunks: Vec<(i64, i64)> = Vec::new();
    for (a, b) in [(dom_lo as i128, x0 as i128 - 1), (x0 as i128, dom_hi as i128)] {
        let mut s = a;
        while s <= b {
            let e = (s + CHUNK - 1).min(b);
            chunks.push((s as i64, e as i64));
            s = e + 1;
        }
    }
    let next = AtomicU64::new(0);
    // per chunk: (chunk index, first bad, last bad, count)
    type ChunkResult = (usize, Option<i64>, Option<i64>, u64);
    let results: Mutex<Vec<ChunkResult>> = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                    if i >= chunks.len() {
                        break;
                    }
                    let (a, b) = chunks[i];
                    let (first, last, cnt) = chunk(a, b);
                    local.push((i, first, last, cnt));
                }
                results.lock().unwrap().extend(local);
            });
        }
    });
    let results = results.into_inner().unwrap();
    let mut s = Scan { lo: dom_lo as i128, hi: dom_hi as i128, fail_below: None, fail_above: None, bad: 0, n: 0 };
    s.n = (dom_hi as i128 - dom_lo as i128 + 1) as u64;
    for (i, first, last, cnt) in results {
        s.bad += cnt;
        let (a, _) = chunks[i];
        if a >= x0 {
            if let Some(f) = first {
                let f = f as i128;
                if s.fail_above.is_none_or(|g| f < g) {
                    s.fail_above = Some(f);
                    s.hi = f - 1;
                }
            }
        } else if let Some(l) = last {
            let l = l as i128;
            if s.fail_below.is_none_or(|g| l > g) {
                s.fail_below = Some(l);
                s.lo = l + 1;
            }
        }
    }
    s
}
