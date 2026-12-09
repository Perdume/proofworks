//! Run-time CPU dispatch. The only module allowed to use `unsafe`, for two things:
//!
//! * calling a `#[target_feature]` function from code compiled without those features,
//!   sound here because each call is guarded by `is_x86_feature_detected!` for exactly
//!   the features the callee enables;
//! * the vector loads and stores in [`mem`], each of which touches exactly the bytes of
//!   the fixed-size array or slice it is given.
#![allow(unsafe_code)]

use crate::filter::Job;
use crate::pixel::Pixel;

#[cfg(all(feature = "std", target_arch = "x86_64"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Level {
    Avx2,
    Avx512,
}

/// Code path the filters will use on this machine: `"avx512bw"`, `"avx2"` or `"portable"`.
/// The environment variable `MEDIANET_ISA` (`portable`, `avx2`, `avx512`) can force a lower
/// level, for benchmarking and for testing every path on one machine.
pub fn selected_isa() -> &'static str {
    #[cfg(all(feature = "std", target_arch = "x86_64"))]
    {
        match detect() {
            Some(Level::Avx512) => return "avx512bw",
            Some(Level::Avx2) => return "avx2",
            None => {}
        }
    }
    "portable"
}

#[cfg(all(feature = "std", target_arch = "x86_64"))]
fn detect() -> Option<Level> {
    let cap = std::env::var("MEDIANET_ISA").ok();
    let allow512 = !matches!(cap.as_deref(), Some("portable") | Some("avx2"));
    let allow2 = !matches!(cap.as_deref(), Some("portable"));
    if allow512 && std::is_x86_feature_detected!("avx512f") && std::is_x86_feature_detected!("avx512bw") {
        Some(Level::Avx512)
    } else if allow2 && std::is_x86_feature_detected!("avx2") {
        Some(Level::Avx2)
    } else {
        None
    }
}

/// Run on an explicitly requested code path (`"portable"`, `"avx2"`, `"avx512"`).
/// Returns false, without running, if this CPU or build cannot run that path.
pub(crate) fn run_on<T: Pixel>(job: &mut Job<'_, T>, isa: &str) -> bool {
    match isa {
        "portable" => {
            T::run_portable(job);
            true
        }
        #[cfg(all(feature = "std", target_arch = "x86_64"))]
        "avx2" if std::is_x86_feature_detected!("avx2") => {
            T::run_x86(job, Level::Avx2);
            true
        }
        #[cfg(all(feature = "std", target_arch = "x86_64"))]
        "avx512" if std::is_x86_feature_detected!("avx512f") && std::is_x86_feature_detected!("avx512bw") => {
            T::run_x86(job, Level::Avx512);
            true
        }
        _ => false,
    }
}

pub(crate) fn run<T: Pixel>(job: &mut Job<'_, T>) {
    #[cfg(all(feature = "std", target_arch = "x86_64"))]
    {
        if let Some(level) = detect() {
            T::run_x86(job, level);
            return;
        }
    }
    T::run_portable(job)
}

#[cfg(all(feature = "std", target_arch = "x86_64"))]
pub(crate) fn run_x86<T: Pixel, const L256: usize, const L512: usize>(job: &mut Job<'_, T>, level: Level) {
    match level {
        // SAFETY: callers pass Avx512 only after checking avx512f and avx512bw
        // (detect() and run_on()).
        Level::Avx512 => unsafe { avx512::<T, L512>(job) },
        // SAFETY: callers pass Avx2 only after checking avx2.
        Level::Avx2 => unsafe { avx2::<T, L256>(job) },
    }
}

#[cfg(all(feature = "std", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
fn avx2<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    if job.is_separable3() {
        crate::x86::median3x3_avx2(T::any_job(job));
        return;
    }
    if job.is_separable5() {
        let v = std::env::var("MEDIANET_X5").unwrap_or_default();
        if v != "generic" && crate::x86::median5x5_avx2(T::any_job(job), &v) {
            return;
        }
    }
    crate::filter::run_inline::<T, L>(job)
}

#[cfg(all(feature = "std", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f,avx512bw")]
fn avx512<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    if job.is_separable3() {
        crate::x86::median3x3_avx512(T::any_job(job));
        return;
    }
    crate::filter::run_inline::<T, L>(job)
}

/// Vector loads and stores for `src/x86.rs`, on slices of pixels. Each touches exactly
/// the bytes of the slice it is given: whole-register accesses assert that the slice is
/// exactly one register long, partial ones mask off the lanes past its end.
///
/// Reinterpreting register bytes as pixels is sound because every [`Pixel`] type (`u8`,
/// `u16`, `i16`, `u32`, `i32`, `f32`, `f64`; the trait is sealed) is plain data for which
/// every bit pattern is a valid value.
#[cfg(all(feature = "std", target_arch = "x86_64"))]
pub(crate) mod mem {
    use crate::pixel::Pixel;
    use core::arch::x86_64::*;

    /// Lane mask covering the first `n` bytes (`n <= 64`).
    fn byte_mask(n: usize) -> u64 {
        if n >= 64 { !0 } else { (1u64 << n) - 1 }
    }

    #[target_feature(enable = "avx512f,avx512bw")]
    #[inline]
    pub(crate) fn load_512<T: Pixel>(s: &[T]) -> __m512i {
        assert_eq!(size_of_val(s), 64);
        // SAFETY: reads the 64 bytes of `s`; unaligned loads are allowed.
        unsafe { _mm512_loadu_si512(s.as_ptr().cast()) }
    }

    /// The bytes of `s` (at most 64) in the low lanes; the other lanes come from `fill`.
    #[target_feature(enable = "avx512f,avx512bw")]
    #[inline]
    pub(crate) fn load_512_partial<T: Pixel>(s: &[T], fill: __m512i) -> __m512i {
        let k = byte_mask(size_of_val(s));
        // SAFETY: the mask enables only the lanes holding bytes of `s`; masked-off lanes are
        // neither read nor faulted on (AVX-512 memory fault suppression).
        unsafe { _mm512_mask_loadu_epi8(fill, k, s.as_ptr().cast()) }
    }

    #[target_feature(enable = "avx512f,avx512bw")]
    #[inline]
    pub(crate) fn store_512<T: Pixel>(d: &mut [T], v: __m512i) {
        assert_eq!(size_of_val(d), 64);
        // SAFETY: writes the 64 bytes of `d` (any bit pattern is a valid pixel).
        unsafe { _mm512_storeu_si512(d.as_mut_ptr().cast(), v) }
    }

    /// Writes the low lanes of `v` over the bytes of `d` (at most 64).
    #[target_feature(enable = "avx512f,avx512bw")]
    #[inline]
    pub(crate) fn store_512_partial<T: Pixel>(d: &mut [T], v: __m512i) {
        let k = byte_mask(size_of_val(d));
        // SAFETY: the mask enables only the lanes holding bytes of `d`; masked-off lanes are
        // not written (any bit pattern is a valid pixel).
        unsafe { _mm512_mask_storeu_epi8(d.as_mut_ptr().cast(), k, v) }
    }

    /// Hint the cache line holding `s[at]` into L1 (no-op if `at` is out of bounds).
    #[inline]
    pub(crate) fn prefetch<T: Pixel>(s: &[T], at: usize) {
        if let Some(p) = s.get(at) {
            // SAFETY: PREFETCHT0 (SSE, part of the x86-64 baseline) never faults and has no
            // architectural effect; the address comes from a valid reference.
            unsafe { _mm_prefetch::<_MM_HINT_T0>((p as *const T).cast()) }
        }
    }

    /// Hint the cache line holding `s[at]` into L2 (no-op if `at` is out of bounds).
    #[inline]
    pub(crate) fn prefetch_l2<T: Pixel>(s: &[T], at: usize) {
        if let Some(p) = s.get(at) {
            // SAFETY: as for `prefetch` (PREFETCHT1 never faults).
            unsafe { _mm_prefetch::<_MM_HINT_T1>((p as *const T).cast()) }
        }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    pub(crate) fn load_256<T: Pixel>(s: &[T]) -> __m256i {
        assert_eq!(size_of_val(s), 32);
        // SAFETY: reads the 32 bytes of `s`; unaligned loads are allowed.
        unsafe { _mm256_loadu_si256(s.as_ptr().cast()) }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    pub(crate) fn store_256<T: Pixel>(d: &mut [T], v: __m256i) {
        assert_eq!(size_of_val(d), 32);
        // SAFETY: writes the 32 bytes of `d` (any bit pattern is a valid pixel).
        unsafe { _mm256_storeu_si256(d.as_mut_ptr().cast(), v) }
    }
}
