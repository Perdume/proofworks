//! Pixel types and their lane widths.

use crate::filter::{run_generic, Job};

mod sealed {
    pub trait Sealed {}
}

/// A pixel type the filters support: `u8`, `u16`, `i16`, `u32`, `i32`, `f32`, `f64`.
///
/// For floats, `min2`/`max2` compile to the hardware min/max instructions and compare
/// with IEEE `<`: `-0.0` and `+0.0` are equal, so the sign of a zero median may differ
/// from a `total_cmp` sort. A NaN input gives an unspecified (but deterministic,
/// non-panicking) output. On NaN-free images the result equals the reference filter's
/// under `==`.
pub trait Pixel: Copy + Default + PartialOrd + Send + Sync + core::fmt::Debug + 'static + sealed::Sealed {
    fn min2(a: Self, b: Self) -> Self;
    fn max2(a: Self, b: Self) -> Self;
    /// Total order used by the reference filter.
    fn total_cmp(a: &Self, b: &Self) -> core::cmp::Ordering;
    #[doc(hidden)]
    fn run_portable(job: &mut Job<'_, Self>);
    #[doc(hidden)]
    #[cfg(all(feature = "std", target_arch = "x86_64"))]
    fn run_x86(job: &mut Job<'_, Self>, level: crate::dispatch::Level);
}

macro_rules! int_pixel {
    ($t:ty, $l128:expr, $l256:expr, $l512:expr) => {
        impl sealed::Sealed for $t {}
        impl Pixel for $t {
            #[inline(always)]
            fn min2(a: Self, b: Self) -> Self {
                if b < a { b } else { a }
            }
            #[inline(always)]
            fn max2(a: Self, b: Self) -> Self {
                if a < b { b } else { a }
            }
            fn total_cmp(a: &Self, b: &Self) -> core::cmp::Ordering {
                a.cmp(b)
            }
            fn run_portable(job: &mut Job<'_, Self>) {
                run_generic::<Self, { $l128 }>(job)
            }
            #[cfg(all(feature = "std", target_arch = "x86_64"))]
            fn run_x86(job: &mut Job<'_, Self>, level: crate::dispatch::Level) {
                crate::dispatch::run_x86::<Self, { $l256 }, { $l512 }>(job, level)
            }
        }
    };
}

macro_rules! float_pixel {
    ($t:ty, $l128:expr, $l256:expr, $l512:expr) => {
        impl sealed::Sealed for $t {}
        impl Pixel for $t {
            #[inline(always)]
            fn min2(a: Self, b: Self) -> Self {
                if b < a { b } else { a }
            }
            #[inline(always)]
            fn max2(a: Self, b: Self) -> Self {
                if a < b { b } else { a }
            }
            fn total_cmp(a: &Self, b: &Self) -> core::cmp::Ordering {
                a.total_cmp(b)
            }
            fn run_portable(job: &mut Job<'_, Self>) {
                run_generic::<Self, { $l128 }>(job)
            }
            #[cfg(all(feature = "std", target_arch = "x86_64"))]
            fn run_x86(job: &mut Job<'_, Self>, level: crate::dispatch::Level) {
                crate::dispatch::run_x86::<Self, { $l256 }, { $l512 }>(job, level)
            }
        }
    };
}

// Lanes per kernel invocation: one 128-bit vector on the portable path (SSE2, NEON,
// wasm simd128 register width), one 256-bit vector for AVX2, one 512-bit for AVX-512.
// Matching the register width keeps the ~25-50 live values of a kernel in registers.
int_pixel!(u8, 16, 32, 64);
int_pixel!(u16, 8, 16, 32);
int_pixel!(i16, 8, 16, 32);
int_pixel!(u32, 4, 8, 16);
int_pixel!(i32, 4, 8, 16);
float_pixel!(f32, 4, 8, 16);
float_pixel!(f64, 2, 4, 8);
