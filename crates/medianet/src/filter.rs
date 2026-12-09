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

/// A job tagged with its pixel type. Hidden: only the dispatch plumbing uses it.
#[doc(hidden)]
#[allow(dead_code)] // matched only by the x86 rows
#[derive(Debug)]
pub enum AnyJob<'s, 'a> {
    U8(&'s mut Job<'a, u8>),
    U16(&'s mut Job<'a, u16>),
    I16(&'s mut Job<'a, i16>),
    U32(&'s mut Job<'a, u32>),
    I32(&'s mut Job<'a, i32>),
    F32(&'s mut Job<'a, f32>),
    F64(&'s mut Job<'a, f64>),
}

impl<'a, T: Pixel> Job<'a, T> {
    /// Output rows this job computes.
    #[allow(dead_code)] // used by the x86 rows only
    pub(crate) fn rows(&self) -> core::ops::Range<usize> {
        self.y_begin..self.y_end
    }

    /// 3x3 window with the separable strategy (what the hand-scheduled x86 rows compute).
    #[allow(dead_code)]
    pub(crate) fn is_separable3(&self) -> bool {
        self.size == KernelSize::K3 && self.method == Method::Separable
    }

    /// 5x5 window with the separable strategy (the x86 5x5 rows).
    #[allow(dead_code)]
    pub(crate) fn is_separable5(&self) -> bool {
        self.size == KernelSize::K5 && self.method == Method::Separable
    }

    /// Source rows `y - 2 ..= y + 2` (clamped to the image), the row after them (`y + 3`,
    /// clamped; prefetched one output row ahead) and output row `y`, each `width` pixels long.
    #[allow(dead_code)]
    pub(crate) fn window5(&mut self, y: usize) -> ([&[T]; 6], &mut [T]) {
        let w = self.width;
        let last = self.height - 1;
        let row = |sy: usize| &self.src[sy * self.src_stride..sy * self.src_stride + w];
        let r = [
            row(y.saturating_sub(2)),
            row(y.saturating_sub(1)),
            row(y),
            row((y + 1).min(last)),
            row((y + 2).min(last)),
            row((y + 3).min(last)),
        ];
        let base = (y - self.y_begin) * self.dst_stride;
        (r, &mut self.dst[base..base + w])
    }

    /// Source rows `y - 1`, `y`, `y + 1` (clamped to the image, i.e. replicated borders),
    /// the row after them (`y + 2`, clamped; the next output row's new input, for
    /// prefetching) and output row `y`, each `width` pixels long.
    #[allow(dead_code)]
    pub(crate) fn window3(&mut self, y: usize) -> ([&[T]; 4], &mut [T]) {
        let w = self.width;
        let last = self.height - 1;
        let row = |sy: usize| &self.src[sy * self.src_stride..sy * self.src_stride + w];
        let r = [row(y.saturating_sub(1)), row(y), row((y + 1).min(last)), row((y + 2).min(last))];
        let base = (y - self.y_begin) * self.dst_stride;
        (r, &mut self.dst[base..base + w])
    }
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
    let method = resolve_method(method, size)?;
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

fn resolve_method(method: Method, size: KernelSize) -> Result<Method, Error> {
    Ok(match (method, size) {
        // measured on AVX-512, AVX2 and the portable path (research/medianet/RESULTS.md):
        // the separable rows (column sorts kept in registers on x86, an L1 strip buffer
        // elsewhere) beat the direct network for every window size and pixel type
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
    let method = resolve_method(method, size)?;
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
    if K == 3 {
        separable_rows::<T, L>(job);
        return;
    }
    separable_blocks::<T, L, K, KK, W>(job)
}

/// `l/m/h[x]` = sorted `(a[x], b[x], c[x])` for every `x < l.len()`. A separate function
/// (inlined) so that its slice arguments carry `noalias` and the loop vectorizes without
/// run-time overlap checks.
#[inline(always)]
fn sort_cols<T: Pixel>(a: &[T], b: &[T], c: &[T], l: &mut [T], m: &mut [T], h: &mut [T]) {
    let n = l.len();
    let (a, b, c, m, h) = (&a[..n], &b[..n], &c[..n], &mut m[..n], &mut h[..n]);
    for x in 0..n {
        let s = kernels::sort3::<T, 1>(&[[a[x]], [b[x]], [c[x]]]);
        l[x] = s[0][0];
        m[x] = s[1][0];
        h[x] = s[2][0];
    }
}

/// `out[x]` = median of the 3x3 window whose sorted columns are `x, x + 1, x + 2` of
/// `lo/mid/hi`, for every `x < out.len()`.
#[inline(always)]
fn select_cols<T: Pixel>(lo: &[T], mid: &[T], hi: &[T], out: &mut [T]) {
    let n = out.len();
    let (l0, l1, l2) = (&lo[0..n], &lo[1..n + 1], &lo[2..n + 2]);
    let (m0, m1, m2) = (&mid[0..n], &mid[1..n + 1], &mid[2..n + 2]);
    let (h0, h1, h2) = (&hi[0..n], &hi[1..n + 1], &hi[2..n + 2]);
    for x in 0..n {
        // sel3x3 inputs are column-major: column c, rank j at c * 3 + j
        let o =
            kernels::sel3x3::<T, 1>(&[[l0[x]], [m0[x]], [h0[x]], [l1[x]], [m1[x]], [h1[x]], [l2[x]], [m2[x]], [h2[x]]]);
        out[x] = o[0][0];
    }
}

/// Strip width for the 3x3 separable path, in bytes of pixel data. A row is filtered in
/// strips of about this width so that the three rank buffers of a strip stay in L1 for
/// any image width.
const STRIP_BYTES: usize = 2048;

/// 3x3 separable filter written as plain loops over the pixels of a row, one scalar
/// kernel call per pixel, so that LLVM's loop vectorizer picks the vector width and keeps
/// every value in registers (the block path below moves lane arrays through the stack).
/// Source rows are read in place, without a padded copy. Each row is cut into strips; a
/// strip first sorts its columns into `lo/mid/hi`, then selects from three adjacent
/// sorted columns.
#[inline(always)]
fn separable_rows<T: Pixel, const L: usize>(job: &mut Job<'_, T>) {
    let w = job.width;
    let strip = (STRIP_BYTES / core::mem::size_of::<T>()).max(L) / L * L;
    // lo/mid/hi[i] = sorted column x0 - 1 + i of the current strip [x0, x1); the column
    // left or right of the image replicates the edge column
    let cap = w.min(strip + L) + 2;
    let mut lo: Vec<T> = vec![T::default(); cap];
    let mut mid: Vec<T> = vec![T::default(); cap];
    let mut hi: Vec<T> = vec![T::default(); cap];
    for y in job.y_begin..job.y_end {
        let row = |sy: usize| &job.src[sy * job.src_stride..sy * job.src_stride + w];
        let (a, b, c) = (row(y.saturating_sub(1)), row(y), row((y + 1).min(job.height - 1)));
        let dst_row = (y - job.y_begin) * job.dst_stride;
        let mut x0 = 0;
        while x0 < w {
            // the last strip absorbs a remainder shorter than one vector
            let x1 = if w - x0 < strip + L { w } else { x0 + strip };
            let n = x1 - x0;
            // the two columns just outside the strip (clamped to the image) first: these
            // narrow stores then retire long before the selection loop reads them back
            // inside a vector load
            for (i, cx) in [(0, x0.saturating_sub(1)), (n + 1, x1.min(w - 1))] {
                let s = kernels::sort3::<T, 1>(&[[a[cx]], [b[cx]], [c[cx]]]);
                lo[i] = s[0][0];
                mid[i] = s[1][0];
                hi[i] = s[2][0];
            }
            let (sa, sb, sc) = (&a[x0..x1], &b[x0..x1], &c[x0..x1]);
            let (l, m, h) = (&mut lo[1..n + 1], &mut mid[1..n + 1], &mut hi[1..n + 1]);
            let out = &mut job.dst[dst_row + x0..dst_row + x1];
            if n < L {
                sort_cols(sa, sb, sc, l, m, h);
                select_cols(&lo, &mid, &hi, out);
            } else {
                // whole vectors, then one vector that overlaps the previous one instead of
                // a scalar epilogue (overlapping outputs are recomputed from the same
                // inputs, so they do not change)
                let full = n / L * L;
                sort_cols(&sa[..full], &sb[..full], &sc[..full], &mut l[..full], &mut m[..full], &mut h[..full]);
                if full < n {
                    let t = n - L;
                    sort_cols(&sa[t..], &sb[t..], &sc[t..], &mut l[t..], &mut m[t..], &mut h[t..]);
                }
                select_cols(&lo, &mid, &hi, &mut out[..full]);
                if full < n {
                    let t = n - L;
                    select_cols(&lo[t..], &mid[t..], &hi[t..], &mut out[t..]);
                }
            }
            x0 = x1;
        }
    }
}

#[inline(always)]
fn separable_blocks<T: Pixel, const L: usize, const K: usize, const KK: usize, W: Window<T, L, K, KK>>(
    job: &mut Job<'_, T>,
) {
    debug_assert_eq!(K * K, KK);
    let r = K / 2;
    let w = job.width;
    // sorted[j * stride + OFF + x] = rank-j value of image column x (window rows of the
    // current output row), with `r` replicated columns on either side. Rows are read
    // straight from the source: no padded copy of the image rows.
    let off = r.div_ceil(L) * L;
    let stride = off + w.div_ceil(L) * L + off;
    let mut store: Vec<T> = vec![T::default(); K * stride + L];
    // start the rank rows on a 64-byte boundary when the allocator allows it
    let base = match store.as_ptr().align_offset(64) {
        a if a < L => a,
        _ => 0,
    };
    let sorted = &mut store[base..base + K * stride];
    for y in job.y_begin..job.y_end {
        let mut rows: [&[T]; K] = [&[]; K];
        for (d, row) in rows.iter_mut().enumerate() {
            let sy = (y + d).saturating_sub(r).min(job.height - 1);
            *row = &job.src[sy * job.src_stride..sy * job.src_stride + w];
        }
        let mut x = 0;
        while x < w {
            let mut v = [[T::default(); L]; K];
            if x + L <= w {
                for d in 0..K {
                    v[d] = load::<T, L>(rows[d], x);
                }
            } else {
                // last partial block: lanes past the edge repeat the edge pixel, so their
                // sorted columns already equal the replicated border column
                let n = w - x;
                for d in 0..K {
                    v[d] = [rows[d][w - 1]; L];
                    v[d][..n].copy_from_slice(&rows[d][x..w]);
                }
            }
            let s = W::sort(&v);
            for (j, sj) in s.iter().enumerate() {
                sorted[j * stride + off + x..j * stride + off + x + L].copy_from_slice(sj);
            }
            if x == 0 {
                // left border, written early so the stores retire before the selection
                // pass reads them back with an overlapping vector load
                for j in 0..K {
                    let first = sorted[j * stride + off];
                    sorted[j * stride + off - r..j * stride + off].fill(first);
                }
            }
            x += L;
        }
        for j in 0..K {
            let last = sorted[j * stride + off + w - 1];
            sorted[j * stride + off + w..j * stride + off + w + r].fill(last);
        }
        let mut x = 0;
        while x < w {
            let mut v = [[T::default(); L]; KK];
            for j in 0..K {
                let at = j * stride + off + x - r;
                let win = &sorted[at..at + L + K - 1];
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
