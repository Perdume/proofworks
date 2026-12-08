//! Throughput benchmark of the kernels against `slice::sort_unstable` (used by `sortnet bench`
//! and by the performance gate in `make verify`).

use crate::kernels::{Key, batch_sort, batch_top_k, sort_small};
use std::time::Instant;

fn lcg(s: &mut u64) -> u64 {
    *s = s
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *s >> 11
}

fn time<F: FnMut()>(mut f: F, reps: usize) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..reps {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed().as_secs_f64());
    }
    best
}

/// One benchmark row.
#[derive(Debug, Clone)]
pub struct Row {
    /// What was measured.
    pub name: String,
    /// Nanoseconds per array, network kernel.
    pub ns_kernel: f64,
    /// Nanoseconds per array, `sort_unstable`.
    pub ns_std: f64,
}

impl Row {
    /// Speedup of the kernel over `sort_unstable`.
    pub fn speedup(&self) -> f64 {
        self.ns_std / self.ns_kernel
    }
}

fn batch_row<T: Key + Ord, const N: usize>(
    name: &str,
    count: usize,
    make: impl Fn(&mut u64) -> T,
) -> Row {
    let mut s = 0x9e3779b97f4a7c15;
    let base: Vec<[T; N]> = (0..count)
        .map(|_| std::array::from_fn(|_| make(&mut s)))
        .collect();
    let mut a = base.clone();
    let mut b = base.clone();
    let tk = time(
        || {
            a.copy_from_slice(&base);
            batch_sort(&mut a);
        },
        3,
    );
    let ts = time(
        || {
            b.copy_from_slice(&base);
            for x in b.iter_mut() {
                x.sort_unstable();
            }
        },
        3,
    );
    assert!(a == b, "{name}: batch_sort disagrees with sort_unstable");
    Row {
        name: name.to_string(),
        ns_kernel: tk * 1e9 / count as f64,
        ns_std: ts * 1e9 / count as f64,
    }
}

fn small_row<const N: usize>(count: usize) -> Row {
    let mut s = 12345;
    let base: Vec<[u32; N]> = (0..count)
        .map(|_| std::array::from_fn(|_| lcg(&mut s) as u32))
        .collect();
    let mut a = base.clone();
    let mut b = base.clone();
    let tk = time(
        || {
            a.copy_from_slice(&base);
            for x in a.iter_mut() {
                sort_small(x);
            }
        },
        3,
    );
    let ts = time(
        || {
            b.copy_from_slice(&base);
            for x in b.iter_mut() {
                x.sort_unstable();
            }
        },
        3,
    );
    assert!(a == b);
    Row {
        name: format!("sort_small u32 x{N} (one array at a time)"),
        ns_kernel: tk * 1e9 / count as f64,
        ns_std: ts * 1e9 / count as f64,
    }
}

fn topk_row<const N: usize>(k: usize, count: usize) -> Row {
    let mut s = 777;
    let base: Vec<[u32; N]> = (0..count)
        .map(|_| std::array::from_fn(|_| lcg(&mut s) as u32))
        .collect();
    let mut a = base.clone();
    let mut b = base.clone();
    let tk = time(
        || {
            a.copy_from_slice(&base);
            batch_top_k(&mut a, k);
        },
        3,
    );
    let ts = time(
        || {
            b.copy_from_slice(&base);
            for x in b.iter_mut() {
                x.select_nth_unstable(k - 1);
                x[..k].sort_unstable();
            }
        },
        3,
    );
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x[..k], y[..k]);
    }
    Row {
        name: format!("batch_top_k u32 x{N}, k={k} (vs select_nth + sort)"),
        ns_kernel: tk * 1e9 / count as f64,
        ns_std: ts * 1e9 / count as f64,
    }
}

/// Run the benchmark table. Returns the rows; the first row is the 32-key u32 batch sort that
/// the performance gate checks.
pub fn rows(quick: bool) -> Vec<Row> {
    let count = if quick { 1 << 16 } else { 1 << 20 };
    vec![
        batch_row::<u32, 32>("batch_sort u32 x32", count, |s| lcg(s) as u32),
        batch_row::<u32, 16>("batch_sort u32 x16", count, |s| lcg(s) as u32),
        batch_row::<u32, 8>("batch_sort u32 x8", count, |s| lcg(s) as u32),
        batch_row::<i32, 32>("batch_sort i32 x32", count, |s| lcg(s) as i32),
        batch_row::<u64, 32>("batch_sort u64 x32", count / 2, lcg),
        batch_row::<u8, 32>("batch_sort u8 x32", count, |s| lcg(s) as u8),
        small_row::<16>(count),
        small_row::<32>(count),
        topk_row::<32>(4, count),
    ]
}

/// Print the table; returns whether the 32-key u32 batch sort is at least `min_speedup` times
/// faster than `sort_unstable`. The gate applies to the quick run (2^16 arrays, 8 MiB for the
/// 32-key rows, cache-resident). The full run (2^20 arrays, 128 MiB) is limited by memory
/// bandwidth, since every timed pass also refills the arrays from a copy, and is printed for
/// information only.
pub fn run(quick: bool, min_speedup: f64) -> bool {
    println!(
        "kernel benchmark ({}; {} arrays per row)",
        crate::simd_level(),
        if quick { "2^16" } else { "2^20" }
    );
    let rows = rows(quick);
    for r in &rows {
        println!(
            "  {:<50} {:>8.1} ns/array   sort_unstable {:>8.1} ns   {:>5.2}x",
            r.name,
            r.ns_kernel,
            r.ns_std,
            r.speedup()
        );
    }
    let g = rows[0].speedup();
    if !quick {
        println!(
            "info: batch_sort u32 x32 speedup {g:.2}x at 2^20 arrays (memory-bound; the gate is `bench --quick`)"
        );
        return true;
    }
    let ok = g >= min_speedup;
    println!(
        "gate: batch_sort u32 x32 speedup {g:.2}x (required >= {min_speedup}x) -> {}",
        if ok { "PASS" } else { "FAIL" }
    );
    ok
}
