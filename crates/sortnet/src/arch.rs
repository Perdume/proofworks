//! The only module allowed to use `unsafe`: runtime CPU-feature dispatch.
//!
//! Every hot loop in this crate is written once as plain safe Rust over fixed-size arrays and
//! marked `#[inline(always)]`. Here we instantiate it a second time inside a function compiled
//! with `#[target_feature(enable = "avx2")]`, so LLVM emits 256-bit instructions for it, and pick
//! the variant at run time. The `unsafe` is (a) the call into a `target_feature` function, made
//! after `is_x86_feature_detected!` confirmed the CPU supports it, and (b) the AVX2 8x8 / 4x4
//! transposes that move keys between arrays and SIMD lanes in the batch kernel, reading and
//! writing only 32-byte windows of in-bounds slices. The scalar build of the same code is the
//! reference that tests compare against.
#![allow(unsafe_code)]

use crate::verify::{Plan, W};

#[cfg(target_arch = "x86_64")]
fn has_avx2() -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static CACHE: AtomicU8 = AtomicU8::new(0);
    match CACHE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let yes = std::is_x86_feature_detected!("avx2") && std::env::var_os("SORTNET_NO_SIMD").is_none();
            CACHE.store(if yes { 2 } else { 1 }, Ordering::Relaxed);
            yes
        }
    }
}

/// Whether the AVX2 variants are in use (for reports and benchmarks).
pub fn simd_level() -> &'static str {
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2() {
            return "avx2";
        }
    }
    "portable"
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use super::*;

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn verify_blocks(
        plan: &Plan,
        start: u64,
        end: u64,
        swapped: &mut [W],
        track: bool,
    ) -> Option<(u64, u64)> {
        crate::verify::blocks(plan, start, end, swapped, track)
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn batch<T: crate::kernels::Key, const N: usize>(
        net: &[(u8, u8)],
        arrays: &mut [[T; N]],
    ) {
        let sz = std::mem::size_of::<T>();
        if (sz == 4 && N % 8 == 0) || (sz == 8 && N % 4 == 0) {
            // SAFETY: AVX2 is enabled for this function; see `batch_transposed`.
            unsafe { batch_transposed::<T, N>(net, arrays) }
        } else {
            crate::kernels::batch_generic::<T, N>(net, arrays)
        }
    }

    use std::arch::x86_64::*;

    /// 8x8 transpose of 32-bit lanes held in eight 256-bit rows.
    #[inline(always)]
    unsafe fn transpose8x32(r: &mut [__m256i; 8]) {
        unsafe {
            let t0 = _mm256_unpacklo_epi32(r[0], r[1]);
            let t1 = _mm256_unpackhi_epi32(r[0], r[1]);
            let t2 = _mm256_unpacklo_epi32(r[2], r[3]);
            let t3 = _mm256_unpackhi_epi32(r[2], r[3]);
            let t4 = _mm256_unpacklo_epi32(r[4], r[5]);
            let t5 = _mm256_unpackhi_epi32(r[4], r[5]);
            let t6 = _mm256_unpacklo_epi32(r[6], r[7]);
            let t7 = _mm256_unpackhi_epi32(r[6], r[7]);
            let u0 = _mm256_unpacklo_epi64(t0, t2);
            let u1 = _mm256_unpackhi_epi64(t0, t2);
            let u2 = _mm256_unpacklo_epi64(t1, t3);
            let u3 = _mm256_unpackhi_epi64(t1, t3);
            let u4 = _mm256_unpacklo_epi64(t4, t6);
            let u5 = _mm256_unpackhi_epi64(t4, t6);
            let u6 = _mm256_unpacklo_epi64(t5, t7);
            let u7 = _mm256_unpackhi_epi64(t5, t7);
            r[0] = _mm256_permute2x128_si256(u0, u4, 0x20);
            r[1] = _mm256_permute2x128_si256(u1, u5, 0x20);
            r[2] = _mm256_permute2x128_si256(u2, u6, 0x20);
            r[3] = _mm256_permute2x128_si256(u3, u7, 0x20);
            r[4] = _mm256_permute2x128_si256(u0, u4, 0x31);
            r[5] = _mm256_permute2x128_si256(u1, u5, 0x31);
            r[6] = _mm256_permute2x128_si256(u2, u6, 0x31);
            r[7] = _mm256_permute2x128_si256(u3, u7, 0x31);
        }
    }

    /// 4x4 transpose of 64-bit lanes held in four 256-bit rows.
    #[inline(always)]
    unsafe fn transpose4x64(r: &mut [__m256i; 4]) {
        unsafe {
            let t0 = _mm256_unpacklo_epi64(r[0], r[1]);
            let t1 = _mm256_unpackhi_epi64(r[0], r[1]);
            let t2 = _mm256_unpacklo_epi64(r[2], r[3]);
            let t3 = _mm256_unpackhi_epi64(r[2], r[3]);
            r[0] = _mm256_permute2x128_si256(t0, t2, 0x20);
            r[1] = _mm256_permute2x128_si256(t1, t3, 0x20);
            r[2] = _mm256_permute2x128_si256(t0, t2, 0x31);
            r[3] = _mm256_permute2x128_si256(t1, t3, 0x31);
        }
    }

    /// Same result as `kernels::batch_generic`, but the array <-> lane transposes use AVX2
    /// shuffles instead of scalar moves. Only plain 4- or 8-byte keys (u32/i32/f32,
    /// u64/i64/f64) reach here; every load and store stays inside the slices it was derived from.
    #[target_feature(enable = "avx2")]
    unsafe fn batch_transposed<T: crate::kernels::Key, const N: usize>(net: &[(u8, u8)], arrays: &mut [[T; N]]) {
        use crate::kernels::GROUP;
        let sz = std::mem::size_of::<T>();
        let per = 32 / sz; // keys per 256-bit row: 8 (32-bit) or 4 (64-bit)
        let mut soa = [[T::default(); GROUP]; N];
        let mut chunks = arrays.chunks_exact_mut(GROUP);
        for chunk in &mut chunks {
            for g in 0..GROUP / per {
                for b in 0..N / per {
                    if per == 8 {
                        let mut r = [_mm256_setzero_si256(); 8];
                        for (i, row) in r.iter_mut().enumerate() {
                            // SAFETY: chunk[g*8+i][b*8..b*8+8] is 32 in-bounds bytes.
                            *row = unsafe { _mm256_loadu_si256(chunk[g * 8 + i][b * 8..b * 8 + 8].as_ptr() as *const __m256i) };
                        }
                        unsafe { transpose8x32(&mut r) };
                        for (i, row) in r.iter().enumerate() {
                            // SAFETY: soa[b*8+i][g*8..g*8+8] is 32 in-bounds bytes.
                            unsafe { _mm256_storeu_si256(soa[b * 8 + i][g * 8..g * 8 + 8].as_mut_ptr() as *mut __m256i, *row) };
                        }
                    } else {
                        let mut r = [_mm256_setzero_si256(); 4];
                        for (i, row) in r.iter_mut().enumerate() {
                            // SAFETY: chunk[g*4+i][b*4..b*4+4] is 32 in-bounds bytes.
                            *row = unsafe { _mm256_loadu_si256(chunk[g * 4 + i][b * 4..b * 4 + 4].as_ptr() as *const __m256i) };
                        }
                        unsafe { transpose4x64(&mut r) };
                        for (i, row) in r.iter().enumerate() {
                            // SAFETY: soa[b*4+i][g*4..g*4+4] is 32 in-bounds bytes.
                            unsafe { _mm256_storeu_si256(soa[b * 4 + i][g * 4..g * 4 + 4].as_mut_ptr() as *mut __m256i, *row) };
                        }
                    }
                }
            }
            crate::kernels::network_soa(net, &mut soa);
            for g in 0..GROUP / per {
                for b in 0..N / per {
                    if per == 8 {
                        let mut r = [_mm256_setzero_si256(); 8];
                        for (i, row) in r.iter_mut().enumerate() {
                            // SAFETY: in-bounds 32-byte reads of soa.
                            *row = unsafe { _mm256_loadu_si256(soa[b * 8 + i][g * 8..g * 8 + 8].as_ptr() as *const __m256i) };
                        }
                        unsafe { transpose8x32(&mut r) };
                        for (i, row) in r.iter().enumerate() {
                            // SAFETY: in-bounds 32-byte writes into the caller's arrays.
                            unsafe { _mm256_storeu_si256(chunk[g * 8 + i][b * 8..b * 8 + 8].as_mut_ptr() as *mut __m256i, *row) };
                        }
                    } else {
                        let mut r = [_mm256_setzero_si256(); 4];
                        for (i, row) in r.iter_mut().enumerate() {
                            // SAFETY: in-bounds 32-byte reads of soa.
                            *row = unsafe { _mm256_loadu_si256(soa[b * 4 + i][g * 4..g * 4 + 4].as_ptr() as *const __m256i) };
                        }
                        unsafe { transpose4x64(&mut r) };
                        for (i, row) in r.iter().enumerate() {
                            // SAFETY: in-bounds 32-byte writes into the caller's arrays.
                            unsafe { _mm256_storeu_si256(chunk[g * 4 + i][b * 4..b * 4 + 4].as_mut_ptr() as *mut __m256i, *row) };
                        }
                    }
                }
            }
        }
        for arr in chunks.into_remainder() {
            crate::kernels::apply_branchless(net, arr);
        }
    }
}

pub(crate) fn verify_blocks(
    plan: &Plan,
    start: u64,
    end: u64,
    swapped: &mut [W],
    track: bool,
) -> Option<(u64, u64)> {
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2() {
            // SAFETY: the CPU supports AVX2 (checked at run time above).
            return unsafe { avx2::verify_blocks(plan, start, end, swapped, track) };
        }
    }
    crate::verify::blocks(plan, start, end, swapped, track)
}

pub(crate) fn batch<T: crate::kernels::Key, const N: usize>(net: &[(u8, u8)], arrays: &mut [[T; N]]) {
    #[cfg(target_arch = "x86_64")]
    {
        if has_avx2() {
            // SAFETY: the CPU supports AVX2 (checked at run time above).
            return unsafe { avx2::batch::<T, N>(net, arrays) };
        }
    }
    crate::kernels::batch_generic::<T, N>(net, arrays)
}
