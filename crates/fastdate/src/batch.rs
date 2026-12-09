//! Slice APIs. `format_rfc3339_utc` picks a SIMD kernel at run time when the CPU has
//! one; every kernel is checked against the scalar formatter in the tests and on
//! its whole input domain by `fastdate simd-proof`.

use crate::rfc3339::{self, MAX_SECS, MIN_SECS, OutOfRange};

/// Bytes per value written by [`format_rfc3339_utc`].
pub const RFC3339_UTC_LEN: usize = 20;

/// Batch errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchError {
    /// `out` is shorter than `20 * secs.len()`.
    OutputTooSmall,
    /// `secs[index]` is outside 0000..=9999; nothing after it was written.
    OutOfRange { index: usize },
}

impl core::fmt::Display for BatchError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            BatchError::OutputTooSmall => f.write_str("output buffer too small"),
            BatchError::OutOfRange { index } => write!(f, "timestamp {index} outside years 0000..=9999"),
        }
    }
}
#[cfg(feature = "std")]
impl std::error::Error for BatchError {}

impl From<(usize, OutOfRange)> for BatchError {
    fn from(e: (usize, OutOfRange)) -> Self {
        BatchError::OutOfRange { index: e.0 }
    }
}

/// Scalar reference: `YYYY-MM-DDTHH:MM:SSZ` for each second count, back to back.
pub fn format_rfc3339_utc_scalar(secs: &[i64], out: &mut [u8]) -> Result<(), BatchError> {
    if out.len() < secs.len() * RFC3339_UTC_LEN {
        return Err(BatchError::OutputTooSmall);
    }
    for (i, (&s, o)) in secs.iter().zip(out.chunks_exact_mut(RFC3339_UTC_LEN)).enumerate() {
        let o: &mut [u8; 20] = o.try_into().unwrap_or_else(|_| unreachable!());
        rfc3339::format_utc_secs(s, o).map_err(|e| BatchError::from((i, e)))?;
    }
    Ok(())
}

/// `YYYY-MM-DDTHH:MM:SSZ` for each second count, back to back (20 bytes each).
pub fn format_rfc3339_utc(secs: &[i64], out: &mut [u8]) -> Result<(), BatchError> {
    if out.len() < secs.len() * RFC3339_UTC_LEN {
        return Err(BatchError::OutputTooSmall);
    }
    let done = crate::simd::format_rfc3339_utc(secs, out);
    // the SIMD kernel stops at the first block with an out-of-range value
    format_rfc3339_utc_scalar(&secs[done..], &mut out[done * RFC3339_UTC_LEN..]).map_err(|e| match e {
        BatchError::OutOfRange { index } => BatchError::OutOfRange { index: index + done },
        e => e,
    })
}

/// `true` if [`format_rfc3339_utc`] uses a SIMD kernel on this CPU.
pub fn simd_available() -> bool {
    crate::simd::available()
}

/// Name of the kernel [`format_rfc3339_utc`] uses on this CPU.
pub fn kernel_name() -> &'static str {
    crate::simd::kernel_name()
}

/// Days since 1970-01-01 to civil dates.
pub fn civil_from_days(days: &[i64], out: &mut [(i64, u8, u8)]) {
    for (d, o) in days.iter().zip(out.iter_mut()) {
        *o = crate::civil::civil_from_days(*d);
    }
}

/// `true` when every value can be formatted (years 0000..=9999).
#[inline]
pub fn all_in_rfc3339_range(secs: &[i64]) -> bool {
    secs.iter().all(|&s| (MIN_SECS..=MAX_SECS).contains(&s))
}
