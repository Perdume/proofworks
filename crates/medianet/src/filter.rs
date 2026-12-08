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
    /// Fastest measured strategy for the window size: direct for 3x3, separable otherwise.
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
    /// Output rows `y_begin..y_end` are computed; `dst` starts at row `y_begin`.
    y_begin: usize,
    y_end: usize,
}

/// Median-filter a `width x height` image with contiguous rows.
pub fn median_filter<T: Pixel>(
    src: &[T],
    dst: &mut [T],
    width: usize,
    height: usize,
    size: KernelSize,
) -> Result<(), Error> {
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
    validate(src.len(), src_stride, dst.len(), dst_stride, width, height)?;
    let method = resolve_method::<T>(method, size)?;
    let mut job = Job { src, src_stride, dst, dst_stride, width, height, size, method, y_begin: 0, y_end: height };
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

fn validate(
    src_len: usize,
    src_stride: usize,
    dst_len: usize,
    dst_stride: usize,
    width: usize,
    height: usize,
) -> Result<(), Error> {
    if width == 0 || height == 0 || src_stride < width || dst_stride < width {
        return Err(Error::BadDimensions);
    }
    let need = |stride: usize| stride.checked_mul(height - 1).and_then(|x| x.checked_add(width));
    if need(src_stride).is_none_or(|n| src_len < n) || need(dst_stride).is_none_or(|n| dst_len < n) {
        return Err(Error::BufferTooSmall);
    }
    Ok(())
}

fn resolve_method<T>(method: Method, size: KernelSize) -> Result<Method, Error> {
    Ok(match (method, size) {
        // measured on AVX-512 and AVX2 (research/medianet/RESULTS.md): for 3x3 with 16- and
        // 32-bit pixels the direct network wins because the separable buffers cost more
        // memory traffic than the 12 ops they save; for 8-bit pixels (64 lanes per vector)
        // the separable path wins by about 10%; from 5x5 up the shared column sorts win
        (Method::Auto, KernelSize::K3) if core::mem::size_of::<T>() > 1 => Method::Direct,
        (Method::Auto, _) => Method::Separable,
        (Method::Direct, KernelSize::K7) => return Err(Error::Unsupported),
        (m, _) => m,
    })
}

/// Multi-threaded [`median_filter_strided`]: output rows are split into `threads` bands
/// computed in parallel with `std::thread::scope` (each band reads the source rows it
/// needs, so results are identical to the single-threaded call). `threads = 0` uses
/// `std::thread::available_parallelism()`.
#[cfg(feature = "std")]
#[allow(clippy::too_many_arguments)]
pub fn median_filter_threads<T: Pixel>(
    src: &[T],
    src_stride: usize,
    dst: &mut [T],
    dst_stride: usize,
    width: usize,
    height: usize,
    size: KernelSize,
    method: Method,
    threads: usize,
) -> Result<(), Error> {
    validate(src.len(), src_stride, dst.len(), dst_stride, width, height)?;
    let method = resolve_method::<T>(method, size)?;
    let threads = if threads == 0 { std::thread::available_parallelism().map_or(1, |n| n.get()) } else { threads };
    let band = height.div_ceil(threads.max(1)).max(8);
    std::thread::scope(|sc| {
        let mut rest: &mut [T] = dst;
        let mut y = 0;
        while y < height {
            let y_end = (y + band).min(height);
            let take = if y_end == height { rest.len() } else { (y_end - y) * dst_stride };
            let (mine, tail) = core::mem::take(&mut rest).split_at_mut(take);
            rest = tail;
            sc.spawn(move || {
                let mut job =
                    Job { src, src_stride, dst: mine, dst_stride, width, height, size, method, y_begin: y, y_end };
                crate::dispatch::run(&mut job);
            });
            y = y_end;
        }
    });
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
        (KernelSize::K3, Method::Direct) => direct::<T, L, 3, 9, W3>(job),
        (KernelSize::K5, Method::Direct) => direct::<T, L, 5, 25, W5>(job),
        (KernelSize::K3, _) => separable::<T, L, 3, 9, W3>(job),
        (KernelSize::K5, _) => separable::<T, L, 5, 25, W5>(job),
        (KernelSize::K7, _) => separable::<T, L, 7, 49, W7>(job),
    }
}

/// Kernels of one window size. Static dispatch through a trait (rather than passing the
/// kernel fn items as `impl Fn`) keeps every kernel inlined into the target-feature
/// wrapper: the `Fn::call` shim of a fn item is not inlined and would run at the baseline
/// ISA.
trait Window<T: Pixel, const L: usize, const K: usize, const KK: usize> {
    fn sort(x: &[[T; L]; K]) -> [[T; L]; K];
    fn select(x: &[[T; L]; KK]) -> [[T; L]; 1];
    fn median(x: &[[T; L]; KK]) -> [[T; L]; 1];
}

struct W3;
struct W5;
struct W7;

impl<T: Pixel, const L: usize> Window<T, L, 3, 9> for W3 {
    #[inline(always)]
    fn sort(x: &[[T; L]; 3]) -> [[T; L]; 3] {
        kernels::sort3(x)
    }
    #[inline(always)]
    fn select(x: &[[T; L]; 9]) -> [[T; L]; 1] {
        kernels::sel3x3(x)
    }
    #[inline(always)]
    fn median(x: &[[T; L]; 9]) -> [[T; L]; 1] {
        kernels::median9(x)
    }
}

impl<T: Pixel, const L: usize> Window<T, L, 5, 25> for W5 {
    #[inline(always)]
    fn sort(x: &[[T; L]; 5]) -> [[T; L]; 5] {
        kernels::sort5(x)
    }
    #[inline(always)]
    fn select(x: &[[T; L]; 25]) -> [[T; L]; 1] {
        kernels::sel5x5(x)
    }
    #[inline(always)]
    fn median(x: &[[T; L]; 25]) -> [[T; L]; 1] {
        kernels::median25(x)
    }
}

impl<T: Pixel, const L: usize> Window<T, L, 7, 49> for W7 {
    #[inline(always)]
    fn sort(x: &[[T; L]; 7]) -> [[T; L]; 7] {
        kernels::sort7(x)
    }
    #[inline(always)]
    fn select(x: &[[T; L]; 49]) -> [[T; L]; 1] {
        kernels::sel7x7(x)
    }
    #[inline(always)]
    fn median(_: &[[T; L]; 49]) -> [[T; L]; 1] {
        unreachable!("no verified direct 49-input kernel; Method::Direct is rejected for 7x7")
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
    let base = (y - job.y_begin) * job.dst_stride + x;
    if x + L <= job.width {
        // full vector: fixed-size copy, compiles to one vector store
        job.dst[base..base + L].copy_from_slice(v);
    } else {
        let n = job.width - x;
        job.dst[base..base + n].copy_from_slice(&v[..n]);
    }
}

fn buffer_len(width: usize, r: usize, lanes: usize) -> usize {
    let padded = width + 2 * r;
    padded.div_ceil(lanes) * lanes + lanes
}

#[inline(always)]
fn direct<T: Pixel, const L: usize, const K: usize, const KK: usize, W: Window<T, L, K, KK>>(job: &mut Job<'_, T>) {
    debug_assert_eq!(K * K, KK);
    let len = buffer_len(job.width, K / 2, L);
    let mut rows = Rows::<T, K>::new(len);
    for y in job.y_begin..job.y_end {
        let slots = rows.window(job, y);
        let mut x = 0;
        while x < job.width {
            let mut v = [[T::default(); L]; KK];
            for dy in 0..K {
                // one bounds check per row; the K constant-offset loads below are then
                // provably in range
                let win = &rows.buf[slots[dy]][x..x + L + K - 1];
                for dx in 0..K {
                    v[dy * K + dx] = load::<T, L>(win, dx);
                }
            }
            let o = W::median(&v);
            store_row(job, y, x, &o[0]);
            x += L;
        }
    }
}

#[inline(always)]
fn separable<T: Pixel, const L: usize, const K: usize, const KK: usize, W: Window<T, L, K, KK>>(job: &mut Job<'_, T>) {
    debug_assert_eq!(K * K, KK);
    let r = K / 2;
    let len = buffer_len(job.width, r, L);
    let padded = job.width + 2 * r;
    let mut rows = Rows::<T, K>::new(len);
    // sorted[j][x] = rank-j value of padded column x
    let mut sorted: Vec<Vec<T>> = vec![vec![T::default(); len]; K];
    for y in job.y_begin..job.y_end {
        let slots = rows.window(job, y);
        let mut x = 0;
        while x < padded {
            let mut v = [[T::default(); L]; K];
            for d in 0..K {
                v[d] = load::<T, L>(&rows.buf[slots[d]][x..x + L], 0);
            }
            let s = W::sort(&v);
            for (j, col) in sorted.iter_mut().enumerate() {
                col[x..x + L].copy_from_slice(&s[j]);
            }
            x += L;
        }
        let mut x = 0;
        while x < job.width {
            let mut v = [[T::default(); L]; KK];
            for j in 0..K {
                let win = &sorted[j][x..x + L + K - 1];
                for c in 0..K {
                    v[c * K + j] = load::<T, L>(win, c);
                }
            }
            let o = W::select(&v);
            store_row(job, y, x, &o[0]);
            x += L;
        }
    }
}
