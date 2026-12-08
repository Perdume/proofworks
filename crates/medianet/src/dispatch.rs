//! Run-time CPU dispatch. The only module allowed to use `unsafe`: calling a
//! `#[target_feature]` function is unsafe, and is sound here because each call is guarded
//! by `is_x86_feature_detected!` for exactly the features the callee enables.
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
    crate::filter::run_inline::<T, L>(job)
}

#[cfg(all(feature = "std", target_arch = "x86_64"))]
#[target_feature(enable = "avx512f,avx512bw")]
fn avx512<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    crate::filter::run_inline::<T, L>(job)
}
