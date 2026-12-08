//! Median filters built from the generated kernels.
//!
//! Borders replicate the nearest edge pixel (OpenCV `BORDER_REPLICATE`, which is what
//! `cv::medianBlur` uses). Two evaluation strategies exist:
//!
//! * [`Method::Direct`]: one median network per window (what OpenCV does for 3x3 and 5x5).
//! * [`Method::Separable`]: sort every image column of the window once per output row,
//!   then run a selection kernel that assumes sorted columns (`pre cols k k`). Each
//!   column sort is reused by the `k` horizontally adjacent windows that contain it, as in
//!   classic FPGA median filters (Smith, Xilinx Xcell 23, 1996).
//!
//! Every kernel processes `L` adjacent output pixels at once (`L` lanes of one 512-bit
//! vector), so the work per pixel is (live min/max ops) / `L` vector instructions.

use crate::kernels;
use crate::pixel::Pixel;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// Square window size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KernelSize {
    K3,
    K5,
    K7,
}

impl KernelSize {
    pub fn side(self) -> usize {
        match self {
            KernelSize::K3 => 3,
            KernelSize::K5 => 5,
            KernelSize::K7 => 7,
        }
    }
    pub fn from_side(k: usize) -> Option<KernelSize> {
        match k {
            3 => Some(KernelSize::K3),
            5 => Some(KernelSize::K5),
            7 => Some(KernelSize::K7),
            _ => None,
        }
    }
}

/// Evaluation strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Method {
    /// Fastest known strategy for the window size (currently [`Method::Separable`]).
    Auto,
    /// One median network per window. Available for 3x3 and 5x5.
    Direct,
    /// Column sorts shared between neighbouring windows, then a selection kernel.
    Separable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Width or height is zero, or a stride is smaller than the width.
    BadDimensions,
    /// A buffer is shorter than `stride * (height - 1) + width`.
    BufferTooSmall,
    /// The method is not available for this window size.
    Unsupported,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::BadDimensions => "width/height must be non-zero and strides at least the width",
            Error::BufferTooSmall => "buffer shorter than stride * (height - 1) + width",
            Error::Unsupported => "method not available for this window size",
        })
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// A validated filter request. Hidden: only the dispatch plumbing uses it.
#[doc(hidden)]
#[derive(Debug)]
pub struct Job<'a, T> {
    src: &'a [T],
    src_stride: usize,
    dst: &'a mut [T],
    dst_stride: usize,
    width: usize,
    height: usize,
    size: KernelSize,
    method: Method,
}

/// Median-filter a `width x height` image with contiguous rows.
pub fn median_filter<T: Pixel>(src: &[T], dst: &mut [T], width: usize, height: usize, size: KernelSize) -> Result<(), Error> {
    median_filter_strided(src, width, dst, width, width, height, size, Method::Auto)
}

/// Median-filter with explicit row strides (in elements) and strategy.
#[allow(clippy::too_many_arguments)]
pub fn median_filter_strided<T: Pixel>(
    src: &[T],
    src_stride: usize,
    dst: &mut [T],
    dst_stride: usize,
    width: usize,
    height: usize,
    size: KernelSize,
    method: Method,
) -> Result<(), Error> {
    run_checked(src, src_stride, dst, dst_stride, width, height, size, method, None)
}

/// Like [`median_filter_strided`] on an explicit code path (`"portable"`, `"avx2"`,
/// `"avx512"`); `Err(Unsupported)` if the CPU lacks it. For tests and benchmarks.
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn median_filter_on<T: Pixel>(
    src: &[T],
    src_stride: usize,
    dst: &mut [T],
    dst_stride: usize,
    width: usize,
    height: usize,
    size: KernelSize,
    method: Method,
    isa: &str,
) -> Result<(), Error> {
    run_checked(src, src_stride, dst, dst_stride, width, height, size, method, Some(isa))
}

#[allow(clippy::too_many_arguments)]
fn run_checked<T: Pixel>(
    src: &[T],
    src_stride: usize,
    dst: &mut [T],
    dst_stride: usize,
    width: usize,
    height: usize,
    size: KernelSize,
    method: Method,
    isa: Option<&str>,
) -> Result<(), Error> {
    if width == 0 || height == 0 || src_stride < width || dst_stride < width {
        return Err(Error::BadDimensions);
    }
    let need = |stride: usize| stride.checked_mul(height - 1).and_then(|x| x.checked_add(width));
    if need(src_stride).is_none_or(|n| src.len() < n) || need(dst_stride).is_none_or(|n| dst.len() < n) {
        return Err(Error::BufferTooSmall);
    }
    let method = match (method, size) {
        (Method::Auto, _) => Method::Separable,
        (Method::Direct, KernelSize::K7) => return Err(Error::Unsupported),
        (m, _) => m,
    };
    let mut job = Job { src, src_stride, dst, dst_stride, width, height, size, method };
    match isa {
        None => crate::dispatch::run(&mut job),
        Some(i) => {
            if !crate::dispatch::run_on(&mut job, i) {
                return Err(Error::Unsupported);
            }
        }
    }
    Ok(())
}

/// Portable entry point (no target features beyond the compile-time baseline).
pub(crate) fn run_generic<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    run_inline::<T, L>(job)
}

/// The whole filter, force-inlined so that each dispatch wrapper compiles it with its own
/// target features.
#[inline(always)]
pub(crate) fn run_inline<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    match (job.size, job.method) {
        (KernelSize::K3, Method::Direct) => direct::<T, L, 3, 9>(job, kernels::median9::<T, L>),
        (KernelSize::K5, Method::Direct) => direct::<T, L, 5, 25>(job, kernels::median25::<T, L>),
        (KernelSize::K3, _) => separable::<T, L, 3, 9>(job, kernels::sort3::<T, L>, kernels::sel3x3::<T, L>),
        (KernelSize::K5, _) => separable::<T, L, 5, 25>(job, kernels::sort5::<T, L>, kernels::sel5x5::<T, L>),
        (KernelSize::K7, _) => separable::<T, L, 7, 49>(job, kernels::sort7::<T, L>, kernels::sel7x7::<T, L>),
    }
}

/// Padded copies of the `K` source rows around the current output row, kept in a ring
/// keyed by source row so each source row is padded once.
struct Rows<T, const K: usize> {
    buf: Vec<Vec<T>>,
    row_of: [usize; K],
}

impl<T: Pixel, const K: usize> Rows<T, K> {
    fn new(len: usize) -> Self {
        Rows { buf: vec![vec![T::default(); len]; K], row_of: [usize::MAX; K] }
    }

    /// Make the window rows of output row `y` available; returns the slot of each window row.
    #[inline(always)]
    fn window(&mut self, job: &Job<'_, T>, y: usize) -> [usize; K] {
        let r = K / 2;
        let mut slots = [0usize; K];
        for (d, slot) in slots.iter_mut().enumerate() {
            let sy = (y + d).saturating_sub(r).min(job.height - 1);
            let s = sy % K;
            if self.row_of[s] != sy {
                let row = &job.src[sy * job.src_stride..sy * job.src_stride + job.width];
                let b = &mut self.buf[s];
                let first = row[0];
                let last = row[job.width - 1];
                b[..r].fill(first);
                b[r..r + job.width].copy_from_slice(row);
                b[r + job.width..r + job.width + r].fill(last);
                self.row_of[s] = sy;
            }
            *slot = s;
        }
        slots
    }
}

#[inline(always)]
fn load<T: Pixel, const L: usize>(s: &[T], x: usize) -> [T; L] {
    let mut v = [T::default(); L];
    v.copy_from_slice(&s[x..x + L]);
    v
}

#[inline(always)]
fn store_row<T: Pixel, const L: usize>(job: &mut Job<'_, T>, y: usize, x: usize, v: &[T; L]) {
    let n = L.min(job.width - x);
    let base = y * job.dst_stride + x;
    job.dst[base..base + n].copy_from_slice(&v[..n]);
}

fn buffer_len(width: usize, r: usize, lanes: usize) -> usize {
    let padded = width + 2 * r;
    padded.div_ceil(lanes) * lanes + lanes
}

#[inline(always)]
fn direct<T: Pixel, const L: usize, const K: usize, const KK: usize>(
    job: &mut Job<'_, T>,
    med: impl Fn(&[[T; L]; KK]) -> [[T; L]; 1],
) {
    debug_assert_eq!(K * K, KK);
    let len = buffer_len(job.width, K / 2, L);
    let mut rows = Rows::<T, K>::new(len);
    for y in 0..job.height {
        let slots = rows.window(job, y);
        let mut x = 0;
        while x < job.width {
            let mut v = [[T::default(); L]; KK];
            for dy in 0..K {
                let row = &rows.buf[slots[dy]];
                for dx in 0..K {
                    v[dy * K + dx] = load::<T, L>(row, x + dx);
                }
            }
            let o = med(&v);
            store_row(job, y, x, &o[0]);
            x += L;
        }
    }
}

#[inline(always)]
fn separable<T: Pixel, const L: usize, const K: usize, const KK: usize>(
    job: &mut Job<'_, T>,
    sort: impl Fn(&[[T; L]; K]) -> [[T; L]; K],
    sel: impl Fn(&[[T; L]; KK]) -> [[T; L]; 1],
) {
    debug_assert_eq!(K * K, KK);
    let r = K / 2;
    let len = buffer_len(job.width, r, L);
    let padded = job.width + 2 * r;
    let mut rows = Rows::<T, K>::new(len);
    // sorted[j][x] = rank-j value of padded column x
    let mut sorted: Vec<Vec<T>> = vec![vec![T::default(); len]; K];
    for y in 0..job.height {
        let slots = rows.window(job, y);
        let mut x = 0;
        while x < padded {
            let mut v = [[T::default(); L]; K];
            for d in 0..K {
                v[d] = load::<T, L>(&rows.buf[slots[d]], x);
            }
            let s = sort(&v);
            for (j, col) in sorted.iter_mut().enumerate() {
                col[x..x + L].copy_from_slice(&s[j]);
            }
            x += L;
        }
        let mut x = 0;
        while x < job.width {
            let mut v = [[T::default(); L]; KK];
            for c in 0..K {
                for j in 0..K {
                    v[c * K + j] = load::<T, L>(&sorted[j], x + c);
                }
            }
            let o = sel(&v);
            store_row(job, y, x, &o[0]);
            x += L;
        }
    }
}
