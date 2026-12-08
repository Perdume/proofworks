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
    ($t:ty, $lanes:expr) => {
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
                run_generic::<Self, { $lanes }>(job)
            }
            #[cfg(all(feature = "std", target_arch = "x86_64"))]
            fn run_x86(job: &mut Job<'_, Self>, level: crate::dispatch::Level) {
                crate::dispatch::run_x86::<Self, { $lanes }>(job, level)
            }
        }
    };
}

macro_rules! float_pixel {
    ($t:ty, $lanes:expr) => {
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
                run_generic::<Self, { $lanes }>(job)
            }
            #[cfg(all(feature = "std", target_arch = "x86_64"))]
            fn run_x86(job: &mut Job<'_, Self>, level: crate::dispatch::Level) {
                crate::dispatch::run_x86::<Self, { $lanes }>(job, level)
            }
        }
    };
}

// Lane counts: one 512-bit vector per lane array.
int_pixel!(u8, 64);
int_pixel!(u16, 32);
int_pixel!(i16, 32);
int_pixel!(u32, 16);
int_pixel!(i32, 16);
float_pixel!(f32, 16);
float_pixel!(f64, 8);
