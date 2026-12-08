//! Differential self-test of the kernels against `slice::sort_unstable_by(total order)`.
//!
//! 1. Every 0-1 input for `n <= 16` through [`sort_small`] and [`batch_sort`].
//! 2. `count` random arrays spread over key types (u32, i32, f32 with NaN/±0/±inf, u64) and
//!    lengths (8, 16, 32 batched; 0..=64 one at a time), plus [`batch_top_k`] prefixes.

use crate::kernels::{Key, batch_sort, batch_top_k, sort_small};

fn lcg(s: &mut u64) -> u64 {
    *s = s
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *s >> 11
}

fn reference<T: Key>(v: &mut [T]) {
    v.sort_unstable_by(|a, b| {
        if T::key_lt(a, b) {
            std::cmp::Ordering::Less
        } else if T::key_lt(b, a) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

trait Bits {
    fn bits(&self) -> u64;
}
macro_rules! bits_int { ($($t:ty),*) => {$( impl Bits for $t { fn bits(&self) -> u64 { *self as u64 } } )*}; }
bits_int!(u8, u32, i32, u64);
impl Bits for f32 {
    fn bits(&self) -> u64 {
        self.to_bits() as u64
    }
}

fn same<T: Bits>(a: &[T], b: &[T]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.bits() == y.bits())
}

fn zero_one<const N: usize>() -> bool {
    let mut arrays: Vec<[u8; N]> = Vec::with_capacity(1 << N);
    for x in 0u32..1 << N {
        let a: [u8; N] = std::array::from_fn(|c| ((x >> c) & 1) as u8);
        let mut b = a;
        sort_small(&mut b);
        let w = x.count_ones() as usize;
        if b.iter().enumerate().any(|(c, &v)| v != (c >= N - w) as u8) {
            println!("  sort_small n={N} fails on 0-1 input {x:#b}");
            return false;
        }
        arrays.push(a);
    }
    batch_sort(&mut arrays);
    for (x, a) in arrays.iter().enumerate() {
        let w = (x as u32).count_ones() as usize;
        if a.iter().enumerate().any(|(c, &v)| v != (c >= N - w) as u8) {
            println!("  batch_sort n={N} fails on 0-1 input {x:#b}");
            return false;
        }
    }
    true
}

fn random_batch<T: Key + Bits, const N: usize>(
    count: usize,
    seed: u64,
    make: impl Fn(&mut u64) -> T,
) -> bool {
    let mut s = seed;
    let mut arrays: Vec<[T; N]> = (0..count)
        .map(|_| std::array::from_fn(|_| make(&mut s)))
        .collect();
    let mut expect = arrays.clone();
    for a in expect.iter_mut() {
        reference(a);
    }
    let mut topk = arrays.clone();
    batch_sort(&mut arrays);
    let k = (N / 4).max(1);
    batch_top_k(&mut topk, k);
    for i in 0..count {
        if !same(&arrays[i], &expect[i]) {
            println!(
                "  batch_sort {} x{N} mismatch at array {i}",
                std::any::type_name::<T>()
            );
            return false;
        }
        if !same(&topk[i][..k], &expect[i][..k]) {
            println!(
                "  batch_top_k {} x{N} k={k} mismatch at array {i}",
                std::any::type_name::<T>()
            );
            return false;
        }
    }
    true
}

fn special_f32(s: &mut u64) -> f32 {
    const SPECIAL: [f32; 8] = [
        0.0,
        -0.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        1.0,
        -1.0,
        f32::MIN_POSITIVE,
    ];
    let r = lcg(s);
    if r % 8 == 0 {
        let x = SPECIAL[(r >> 3) as usize % 8];
        if (r >> 6) & 1 == 1 { -x } else { x }
    } else {
        f32::from_bits((r >> 7) as u32)
    }
}

/// Run the self-test with about `count` random arrays in total. Prints a summary.
pub fn run(count: usize) -> bool {
    let t = std::time::Instant::now();
    let mut ok = true;
    macro_rules! zo { ($($n:literal),*) => {$( ok &= zero_one::<$n>(); )*}; }
    zo!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);
    println!(
        "selftest: all 0-1 inputs for n=1..16 (sort_small + batch_sort): {}",
        if ok { "ok" } else { "FAIL" }
    );
    let per = (count / 8).max(1);
    let mut r = true;
    r &= random_batch::<u32, 32>(per, 1, |s| (lcg(s) % 1000) as u32);
    r &= random_batch::<u32, 16>(per, 2, |s| lcg(s) as u32);
    r &= random_batch::<u32, 8>(per, 3, |s| lcg(s) as u32);
    r &= random_batch::<i32, 32>(per, 4, |s| lcg(s) as i32);
    r &= random_batch::<f32, 32>(per, 5, special_f32);
    r &= random_batch::<f32, 16>(per, 6, special_f32);
    r &= random_batch::<u64, 32>(per, 7, |s| lcg(s).rotate_left(23));
    // one-at-a-time, every length 0..=64
    let mut s = 8u64;
    for i in 0..per {
        let n = i % 65;
        let mut a: Vec<u32> = (0..n).map(|_| (lcg(&mut s) % 50) as u32).collect();
        let mut b = a.clone();
        b.sort_unstable();
        sort_small(&mut a);
        if a != b {
            println!("  sort_small len={n} mismatch");
            r = false;
            break;
        }
    }
    println!(
        "selftest: {} random arrays (u32/i32/f32 totalOrder/u64; batch 8/16/32, top-k, sort_small 0..=64): {}",
        per * 8,
        if r { "ok" } else { "FAIL" }
    );
    println!("selftest: {:.2}s", t.elapsed().as_secs_f64());
    ok && r
}
