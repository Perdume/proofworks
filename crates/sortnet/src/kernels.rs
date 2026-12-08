//! Branchless small-sort, batch-sort and top-k kernels driven by sorting networks.
//!
//! * [`sort_small`]: sort one short slice (`len <= 64`) with a sorting network and branchless
//!   `min`/`max`, so the running time does not depend on the data (no mispredictions, and
//!   data-oblivious for constant-time code).
//! * [`batch_sort`]: sort many fixed-size arrays at once. Arrays are transposed into SIMD
//!   lanes so that each comparator becomes one vector `min` and one vector `max` over several
//!   arrays (AVX2 when the CPU has it, chosen at run time). For 8, 16 and 32 keys of 32 bits the
//!   network is straight-line code over registers ([`fixed`]); other shapes walk the
//!   comparator list over a transposed block in memory.
//! * [`batch_top_k`] / [`top_k_network`]: the same, on a network pruned to the `k` smallest
//!   outputs, which needs far fewer comparators than a full sort.
//!
//! Every kernel is checked against `slice::sort_unstable` in the tests and in `make verify`.

use crate::network::Network;
use std::sync::OnceLock;

pub(crate) mod fixed;

/// Keys the kernels can sort. `min`/`max` must implement a total order consistent with
/// [`Key::key_lt`] and should compile to branch-free code.
pub trait Key: Copy + Default + Send + Sync + 'static {
    /// The smaller of two keys (either one when equal).
    fn kmin(a: Self, b: Self) -> Self;
    /// The larger of two keys (the other one when equal).
    fn kmax(a: Self, b: Self) -> Self;
    /// Strict order used by the reference sort in tests.
    fn key_lt(a: &Self, b: &Self) -> bool;
    /// How the SIMD kernels may treat this key (an implementation detail; the default, `Any`,
    /// always works).
    #[doc(hidden)]
    const LANES: LaneKind = LaneKind::Any;
}

/// Key representations the SIMD kernels handle natively.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LaneKind {
    /// Use the generic `kmin`/`kmax` code.
    Any,
    /// 32-bit unsigned integer.
    U32,
    /// 32-bit signed integer.
    I32,
    /// `f32` under IEEE 754 totalOrder (compared as the signed integer `ord32`).
    F32,
}

macro_rules! int_key {
    ($($t:ty),*) => {$(
        impl Key for $t {
            #[inline(always)]
            fn kmin(a: Self, b: Self) -> Self { if b < a { b } else { a } }
            #[inline(always)]
            fn kmax(a: Self, b: Self) -> Self { if b < a { a } else { b } }
            #[inline(always)]
            fn key_lt(a: &Self, b: &Self) -> bool { a < b }
        }
    )*};
}
int_key!(u8, u16, u64, i8, i16, i64, usize, isize);

impl Key for u32 {
    #[inline(always)]
    fn kmin(a: Self, b: Self) -> Self {
        a.min(b)
    }
    #[inline(always)]
    fn kmax(a: Self, b: Self) -> Self {
        a.max(b)
    }
    #[inline(always)]
    fn key_lt(a: &Self, b: &Self) -> bool {
        a < b
    }
    const LANES: LaneKind = LaneKind::U32;
}
impl Key for i32 {
    #[inline(always)]
    fn kmin(a: Self, b: Self) -> Self {
        a.min(b)
    }
    #[inline(always)]
    fn kmax(a: Self, b: Self) -> Self {
        a.max(b)
    }
    #[inline(always)]
    fn key_lt(a: &Self, b: &Self) -> bool {
        a < b
    }
    const LANES: LaneKind = LaneKind::I32;
}

#[inline(always)]
fn ord32(x: f32) -> i32 {
    // IEEE 754 totalOrder as a signed integer: flip the magnitude bits of negative numbers.
    let b = x.to_bits() as i32;
    b ^ ((((b >> 31) as u32) >> 1) as i32)
}
#[inline(always)]
fn ord64(x: f64) -> i64 {
    let b = x.to_bits() as i64;
    b ^ ((((b >> 63) as u64) >> 1) as i64)
}

// Floats use IEEE 754 totalOrder (the order of `total_cmp`):
// -NaN < -inf < ... < -0.0 < +0.0 < ... < +inf < +NaN.
impl Key for f32 {
    #[inline(always)]
    fn kmin(a: Self, b: Self) -> Self {
        if ord32(b) < ord32(a) { b } else { a }
    }
    #[inline(always)]
    fn kmax(a: Self, b: Self) -> Self {
        if ord32(b) < ord32(a) { a } else { b }
    }
    #[inline(always)]
    fn key_lt(a: &Self, b: &Self) -> bool {
        a.total_cmp(b).is_lt()
    }
    const LANES: LaneKind = LaneKind::F32;
}
impl Key for f64 {
    #[inline(always)]
    fn kmin(a: Self, b: Self) -> Self {
        if ord64(b) < ord64(a) { b } else { a }
    }
    #[inline(always)]
    fn kmax(a: Self, b: Self) -> Self {
        if ord64(b) < ord64(a) { a } else { b }
    }
    #[inline(always)]
    fn key_lt(a: &Self, b: &Self) -> bool {
        a.total_cmp(b).is_lt()
    }
}

/// Largest slice length handled by the built-in network table.
pub const MAX_SMALL: usize = 64;

fn table() -> &'static [Vec<(u8, u8)>] {
    static T: OnceLock<Vec<Vec<(u8, u8)>>> = OnceLock::new();
    T.get_or_init(|| {
        (0..=MAX_SMALL)
            .map(|n| crate::networks::best_size(n).comparators().collect())
            .collect()
    })
}

/// Apply a comparator list with branchless min/max.
#[inline(always)]
pub fn apply_branchless<T: Key>(net: &[(u8, u8)], keys: &mut [T]) {
    for &(i, j) in net {
        let (a, b) = (keys[i as usize], keys[j as usize]);
        keys[i as usize] = T::kmin(a, b);
        keys[j as usize] = T::kmax(a, b);
    }
}

/// Sort a short slice with a sorting network (`len <= 64`); longer slices fall back to
/// `sort_unstable_by`.
pub fn sort_small<T: Key>(keys: &mut [T]) {
    let n = keys.len();
    if n <= MAX_SMALL {
        apply_branchless(&table()[n], keys);
    } else {
        keys.sort_unstable_by(|a, b| {
            if T::key_lt(a, b) {
                std::cmp::Ordering::Less
            } else if T::key_lt(b, a) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
    }
}

/// Arrays per transposed group in [`batch_sort`].
pub const GROUP: usize = 32;

/// Sort every array in `arrays` (each of length `N <= 64`) using the built-in network for `N`.
pub fn batch_sort<T: Key, const N: usize>(arrays: &mut [[T; N]]) {
    assert!(N <= MAX_SMALL);
    crate::arch::batch::<T, N>(&table()[N], arrays);
}

/// Like [`batch_sort`] with a caller-supplied network (e.g. a pruned top-k network). The network
/// must have `N` channels.
pub fn batch_apply<T: Key, const N: usize>(net: &Network, arrays: &mut [[T; N]]) {
    assert_eq!(
        net.channels(),
        N,
        "network has {} channels, arrays have {N}",
        net.channels()
    );
    let comps: Vec<(u8, u8)> = net.comparators().collect();
    crate::arch::batch::<T, N>(&comps, arrays);
}

/// Apply a comparator list to `GROUP` transposed arrays (`soa[channel][array]`).
#[inline(always)]
pub(crate) fn network_soa<T: Key, const N: usize>(net: &[(u8, u8)], soa: &mut [[T; GROUP]; N]) {
    for &(i, j) in net {
        let (i, j) = (i as usize, j as usize);
        if i >= N || j >= N || i == j {
            continue;
        }
        // two disjoint rows, updated in place: rows[lo] gets min, rows[hi] gets max
        let (a, b) = if i < j {
            let (top, bot) = soa.split_at_mut(j);
            (&mut top[i], &mut bot[0])
        } else {
            let (top, bot) = soa.split_at_mut(i);
            (&mut bot[0], &mut top[j])
        };
        for l in 0..GROUP {
            let (x, y) = (a[l], b[l]);
            a[l] = T::kmin(x, y);
            b[l] = T::kmax(x, y);
        }
    }
}

/// The batch kernel body (inlined into the per-ISA wrappers in `arch`): scalar transposes,
/// vectorizable comparator loop. This is also the reference the AVX2 transposes are tested
/// against.
#[inline(always)]
pub(crate) fn batch_generic<T: Key, const N: usize>(net: &[(u8, u8)], arrays: &mut [[T; N]]) {
    let mut chunks = arrays.chunks_exact_mut(GROUP);
    let mut soa = [[T::default(); GROUP]; N];
    for chunk in &mut chunks {
        for (l, arr) in chunk.iter().enumerate() {
            for c in 0..N {
                soa[c][l] = arr[c];
            }
        }
        network_soa(net, &mut soa);
        for (l, arr) in chunk.iter_mut().enumerate() {
            for c in 0..N {
                arr[c] = soa[c][l];
            }
        }
    }
    for arr in chunks.into_remainder() {
        apply_branchless(net, arr);
    }
}

/// Prune a sorting network to the comparators that can affect output channels `0..k`
/// (the `k` smallest keys, in order). Comparators are walked backwards; one is kept when either
/// of its channels is still needed, and then both of its inputs become needed.
pub fn top_k_network(net: &Network, k: usize) -> Network {
    let n = net.channels();
    let mut need = vec![false; n];
    for c in need.iter_mut().take(k.min(n)) {
        *c = true;
    }
    let mut layers: Vec<Vec<(u8, u8)>> = vec![Vec::new(); net.depth()];
    for (l, layer) in net.layers().iter().enumerate().rev() {
        let mut add = Vec::new();
        for &(i, j) in layer {
            if need[i as usize] || need[j as usize] {
                layers[l].push((i, j));
                add.push((i, j));
            }
        }
        for (i, j) in add {
            need[i as usize] = true;
            need[j as usize] = true;
        }
    }
    Network::from_layers(n, layers)
        .expect("pruned network is valid")
        .compact()
}

/// Put the `k` smallest keys of every array into positions `0..k`, in ascending order.
/// Positions `k..N` hold the remaining keys in unspecified order.
pub fn batch_top_k<T: Key, const N: usize>(arrays: &mut [[T; N]], k: usize) {
    assert!(N <= MAX_SMALL);
    let net = top_k_network(&crate::networks::best_size(N), k);
    batch_apply(&net, arrays);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(s: &mut u64) -> u64 {
        *s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *s >> 17
    }

    #[test]
    fn sort_small_all_lengths() {
        let mut s = 7;
        for n in 0..=MAX_SMALL {
            for _ in 0..50 {
                let mut v: Vec<u32> = (0..n).map(|_| (lcg(&mut s) % 37) as u32).collect();
                let mut r = v.clone();
                r.sort_unstable();
                sort_small(&mut v);
                assert_eq!(v, r, "n={n}");
            }
        }
    }

    #[test]
    fn floats_total_order() {
        let mut v = [
            3.5f32,
            -0.0,
            0.0,
            f32::NAN,
            -f32::INFINITY,
            1e-30,
            -2.0,
            f32::INFINITY,
            -f32::NAN,
        ];
        let mut r = v;
        r.sort_unstable_by(|a, b| a.total_cmp(b));
        sort_small(&mut v);
        assert_eq!(v.map(f32::to_bits), r.map(f32::to_bits));
    }

    #[test]
    fn batch_matches_reference() {
        let mut s = 99;
        let mut arrs: Vec<[i64; 32]> = (0..203)
            .map(|_| std::array::from_fn(|_| (lcg(&mut s) as i64 % 1000) - 500))
            .collect();
        let mut r = arrs.clone();
        for a in r.iter_mut() {
            a.sort_unstable();
        }
        batch_sort(&mut arrs);
        assert_eq!(arrs, r);
    }

    #[test]
    fn simd_transpose_matches_scalar_path() {
        let mut s = 31;
        let net: Vec<(u8, u8)> = crate::networks::best_size(32).comparators().collect();
        let base: Vec<[f32; 32]> = (0..77)
            .map(|_| std::array::from_fn(|_| f32::from_bits(lcg(&mut s) as u32)))
            .collect();
        let mut a = base.clone();
        let mut b = base.clone();
        batch_generic::<f32, 32>(&net, &mut a);
        crate::arch::batch::<f32, 32>(&net, &mut b);
        assert!(
            a.iter()
                .flatten()
                .zip(b.iter().flatten())
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        let base: Vec<[u64; 16]> = (0..77)
            .map(|_| std::array::from_fn(|_| lcg(&mut s)))
            .collect();
        let net16: Vec<(u8, u8)> = crate::networks::best_size(16).comparators().collect();
        let mut a = base.clone();
        let mut b = base.clone();
        batch_generic::<u64, 16>(&net16, &mut a);
        crate::arch::batch::<u64, 16>(&net16, &mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn top_k_is_prefix_of_sort() {
        let mut s = 5;
        for k in [1usize, 2, 4, 8, 16] {
            let net = top_k_network(&crate::networks::best_size(32), k);
            assert!(net.size() < crate::networks::best_size(32).size());
            let mut arrs: Vec<[u32; 32]> = (0..100)
                .map(|_| std::array::from_fn(|_| lcg(&mut s) as u32))
                .collect();
            let r: Vec<[u32; 32]> = arrs
                .iter()
                .map(|a| {
                    let mut b = *a;
                    b.sort_unstable();
                    b
                })
                .collect();
            batch_top_k(&mut arrs, k);
            for (a, b) in arrs.iter().zip(&r) {
                assert_eq!(a[..k], b[..k]);
            }
        }
    }
}
