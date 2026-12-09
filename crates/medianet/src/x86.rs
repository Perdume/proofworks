//! Hand-scheduled 3x3 median rows on x86-64 (AVX-512 and AVX2), for every pixel type.
//!
//! The portable separable path (`filter.rs`) sorts every column into a buffer and then
//! reads three neighbouring sorted columns back with unaligned loads. Here the column
//! sorts of one vector of output pixels stay in registers instead: the left and right
//! neighbour columns are the same sorted vectors shifted by one pixel across the vector
//! boundary, so a vector of output pixels costs three source loads, one store, `6 + 12`
//! min/max ops and six one-pixel shifts, with no buffer traffic.
//!
//! The min/max programs are expanded by `build.rs` from `kernels/sort3.mm` and
//! `kernels/sel3x3.mm`, the files `make verify` proves. This module is safe code: the
//! intrinsics are safe to call inside `#[target_feature]` functions, and the only memory
//! accesses are the bounds-checked helpers in `dispatch::mem`.

use crate::dispatch::mem;
use crate::filter::{AnyJob, Job};
use crate::pixel::Pixel;
use core::arch::x86_64::*;

include!(concat!(env!("OUT_DIR"), "/kernels_regs_gen.rs"));

/// Run the 3x3 separable filter of `job` with AVX-512 (F + BW) rows.
#[target_feature(enable = "avx512f,avx512bw")]
pub(crate) fn median3x3_avx512(job: AnyJob<'_, '_>) {
    match job {
        AnyJob::U8(j) => rows(j, row_u8_512),
        AnyJob::U16(j) => rows(j, row_u16_512),
        AnyJob::I16(j) => rows(j, row_i16_512),
        AnyJob::U32(j) => rows(j, row_u32_512),
        AnyJob::I32(j) => rows(j, row_i32_512),
        AnyJob::F32(j) => rows(j, row_f32_512),
        AnyJob::F64(j) => rows(j, row_f64_512),
    }
}

/// Run the 3x3 separable filter of `job` with AVX2 rows.
#[target_feature(enable = "avx2")]
pub(crate) fn median3x3_avx2(job: AnyJob<'_, '_>) {
    match job {
        AnyJob::U8(j) => rows(j, row_u8_256),
        AnyJob::U16(j) => rows(j, row_u16_256),
        AnyJob::I16(j) => rows(j, row_i16_256),
        AnyJob::U32(j) => rows(j, row_u32_256),
        AnyJob::I32(j) => rows(j, row_i32_256),
        AnyJob::F32(j) => rows(j, row_f32_256),
        AnyJob::F64(j) => rows(j, row_f64_256),
    }
}

/// Run the 5x5 separable filter of `job` with AVX2 rows if this pixel type has one;
/// returns false (without running) otherwise.
#[target_feature(enable = "avx2")]
pub(crate) fn median5x5_avx2(job: AnyJob<'_, '_>, v: &str) -> bool {
    match (job, v) {
        (AnyJob::F32(j), "strip") => rows5(j, row5s_f32_256),
        (AnyJob::F32(j), "t0near") => rows5(j, row5a_f32_256),
        (AnyJob::F32(j), "t1ahead") => rows5(j, row5b_f32_256),
        (AnyJob::F32(j), "t0ahead") => rows5(j, row5c_f32_256),
        (AnyJob::F32(j), "t1near") => rows5(j, row5d_f32_256),
        (AnyJob::F32(j), _) => rows5(j, row5_f32_256),
        _ => return false,
    }
    true
}

/// [`rows`] for the 5x5 rows.
#[inline(always)]
fn rows5<T: Pixel>(job: &mut Job<'_, T>, row: fn([&[T]; 6], &mut [T])) {
    for y in job.rows() {
        let (r, out) = job.window5(y);
        row(r, out);
    }
}

/// Calls `row` (a `#[target_feature]` fn item, so the call runs at that fn's ISA) for each
/// output row. `row` is passed as a function pointer type the caller already proved it
/// may call: only the `#[target_feature]` functions above pass them, and a safe
/// `#[target_feature]` fn coerces to a plain `fn` pointer only where its features are
/// enabled.
#[inline(always)]
fn rows<T: Pixel>(job: &mut Job<'_, T>, row: fn([&[T]; 4], &mut [T])) {
    for y in job.rows() {
        let (r, out) = job.window3(y);
        row(r, out);
    }
}

/// One output row, generic over the register ops of one pixel type and ISA:
///
/// * `$pre(a, b)`: what the shift of the boundary between vectors `a` and `b` needs; it is
///   computed once per boundary and passed to both `$left` (for `b`) and `$right` (for `a`).
/// * `$left(s, c)`: each lane of `c` replaced by the pixel to its left, `s = $pre(p, c)`.
/// * `$right(c, s)`: each lane of `c` replaced by the pixel to its right, `s = $pre(c, n)`.
macro_rules! row_fn {
    ($name:ident, $feat:literal, $t:ty, $lanes:expr, $splat:ident, $load:ident, $load_full:ident, $store:ident,
     $store_full:ident, $min:ident, $max:ident, $pre:ident, $left:ident, $right:ident) => {
        #[target_feature(enable = $feat)]
        fn $name(r: [&[$t]; 4], out: &mut [$t]) {
            const N: usize = $lanes;
            let w = out.len();
            // equal lengths let the compiler drop the bounds checks in the main loop
            let ahead = &r[3][..w];
            let r = [&r[0][..w], &r[1][..w], &r[2][..w]];
            let last = [r[0][w - 1], r[1][w - 1], r[2][w - 1]];
            // sorted columns of the previous, current and next N pixels; before the image
            // every column is a copy of column 0, after it a copy of column w - 1
            let prev = sort3_regs!($min, $max, [$splat(r[0][0]), $splat(r[1][0]), $splat(r[2][0])]);
            let mut cur =
                sort3_regs!($min, $max, [$load(r[0], 0, last[0]), $load(r[1], 0, last[1]), $load(r[2], 0, last[2])]);
            let mut sl = [$pre(prev[0], cur[0]), $pre(prev[1], cur[1]), $pre(prev[2], cur[2])];
            let mut x = 0;
            // one vector of output: `next` holds the sorted columns x + N .. x + 2N
            macro_rules! step {
                ($next:expr, $put:expr) => {{
                    let next = $next;
                    let sr = [$pre(cur[0], next[0]), $pre(cur[1], next[1]), $pre(cur[2], next[2])];
                    // sel3x3 inputs are column-major: column c (left, centre, right), rank j at 3c + j
                    let o = sel3x3_regs!(
                        $min,
                        $max,
                        [
                            $left(sl[0], cur[0]),
                            $left(sl[1], cur[1]),
                            $left(sl[2], cur[2]),
                            cur[0],
                            cur[1],
                            cur[2],
                            $right(cur[0], sr[0]),
                            $right(cur[1], sr[1]),
                            $right(cur[2], sr[2]),
                        ]
                    );
                    $put(o[0]);
                    cur = next;
                    sl = sr;
                    x += N;
                }};
            }
            // whole vectors while the next vector lies inside the row
            while x + 2 * N <= w {
                let nx = x + N;
                // the row the next output row adds, one row ahead of its use: the hardware
                // prefetchers alone leave this stream short of the memory bandwidth
                // (+15-20% at 1920x1080 on the development VM)
                mem::prefetch(ahead, x);
                step!(
                    sort3_regs!(
                        $min,
                        $max,
                        [$load_full(&r[0][nx..nx + N]), $load_full(&r[1][nx..nx + N]), $load_full(&r[2][nx..nx + N])]
                    ),
                    |o| $store_full(&mut out[x..x + N], o)
                );
            }
            // the last one or two vectors: partial loads and stores, replicated right edge
            while x < w {
                let nx = x + N;
                step!(
                    sort3_regs!(
                        $min,
                        $max,
                        [$load(r[0], nx, last[0]), $load(r[1], nx, last[1]), $load(r[2], nx, last[2])]
                    ),
                    |o| $store(&mut out[x..], o)
                );
            }
        }
    };
}

/// One output row of the 5x5 filter, the 5x5 analogue of `row_fn!`: the five column sorts
/// (`sort5`) of one vector of pixels stay in registers and the four neighbour columns
/// (two to the left, two to the right) are one- and two-pixel shifts of them across the
/// vector boundaries. Per vector: five source loads, `18 + 86` min/max ops, one store, and
/// 5 boundary permutes + 20 in-lane shifts; no column buffer.
macro_rules! row5_fn {
    ($name:ident, $feat:literal, $t:ty, $lanes:expr, $splat:ident, $load:ident, $load_full:ident, $store:ident,
     $store_full:ident, $min:ident, $max:ident, $pre:ident, $left1:ident, $left2:ident, $right1:ident,
     $right2:ident, $pf:ident) => {
        #[target_feature(enable = $feat)]
        fn $name(r: [&[$t]; 6], out: &mut [$t]) {
            const N: usize = $lanes;
            let w = out.len();
            let ahead = &r[5][..w];
            let r = [&r[0][..w], &r[1][..w], &r[2][..w], &r[3][..w], &r[4][..w]];
            let last = [r[0][w - 1], r[1][w - 1], r[2][w - 1], r[3][w - 1], r[4][w - 1]];
            // sorted columns of the previous, current and next N pixels; before the image
            // every column is a copy of column 0, after it a copy of column w - 1
            let prev = sort5_regs!(
                $min,
                $max,
                [$splat(r[0][0]), $splat(r[1][0]), $splat(r[2][0]), $splat(r[3][0]), $splat(r[4][0])]
            );
            let mut cur = sort5_regs!(
                $min,
                $max,
                [
                    $load(r[0], 0, last[0]),
                    $load(r[1], 0, last[1]),
                    $load(r[2], 0, last[2]),
                    $load(r[3], 0, last[3]),
                    $load(r[4], 0, last[4]),
                ]
            );
            let mut sl = [
                $pre(prev[0], cur[0]),
                $pre(prev[1], cur[1]),
                $pre(prev[2], cur[2]),
                $pre(prev[3], cur[3]),
                $pre(prev[4], cur[4]),
            ];
            let mut x = 0;
            macro_rules! step {
                ($next:expr, $put:expr) => {{
                    let next = $next;
                    let sr = [
                        $pre(cur[0], next[0]),
                        $pre(cur[1], next[1]),
                        $pre(cur[2], next[2]),
                        $pre(cur[3], next[3]),
                        $pre(cur[4], next[4]),
                    ];
                    // sel5x5 inputs are column-major: column c (x - 2 ..= x + 2), rank j at 5c + j
                    let o = sel5x5_regs!(
                        $min,
                        $max,
                        [
                            $left2(sl[0], cur[0]),
                            $left2(sl[1], cur[1]),
                            $left2(sl[2], cur[2]),
                            $left2(sl[3], cur[3]),
                            $left2(sl[4], cur[4]),
                            $left1(sl[0], cur[0]),
                            $left1(sl[1], cur[1]),
                            $left1(sl[2], cur[2]),
                            $left1(sl[3], cur[3]),
                            $left1(sl[4], cur[4]),
                            cur[0],
                            cur[1],
                            cur[2],
                            cur[3],
                            cur[4],
                            $right1(cur[0], sr[0]),
                            $right1(cur[1], sr[1]),
                            $right1(cur[2], sr[2]),
                            $right1(cur[3], sr[3]),
                            $right1(cur[4], sr[4]),
                            $right2(cur[0], sr[0]),
                            $right2(cur[1], sr[1]),
                            $right2(cur[2], sr[2]),
                            $right2(cur[3], sr[3]),
                            $right2(cur[4], sr[4]),
                        ]
                    );
                    $put(o[0]);
                    cur = next;
                    sl = sr;
                    x += N;
                }};
            }
            while x + 2 * N <= w {
                let nx = x + N;
                $pf(ahead, r[4], x);
                step!(
                    sort5_regs!(
                        $min,
                        $max,
                        [
                            $load_full(&r[0][nx..nx + N]),
                            $load_full(&r[1][nx..nx + N]),
                            $load_full(&r[2][nx..nx + N]),
                            $load_full(&r[3][nx..nx + N]),
                            $load_full(&r[4][nx..nx + N]),
                        ]
                    ),
                    |o| $store_full(&mut out[x..x + N], o)
                );
            }
            while x < w {
                let nx = x + N;
                step!(
                    sort5_regs!(
                        $min,
                        $max,
                        [
                            $load(r[0], nx, last[0]),
                            $load(r[1], nx, last[1]),
                            $load(r[2], nx, last[2]),
                            $load(r[3], nx, last[3]),
                            $load(r[4], nx, last[4]),
                        ]
                    ),
                    |o| $store(&mut out[x..], o)
                );
            }
        }
    };
}

/// One output row of the 5x5 filter through a small sorted-column strip in L1: for each
/// strip of `S` columns, sort the five window rows of every column (`sort5`) into five
/// rank rows, then run `sel5x5` on five unaligned loads from each rank row per vector.
macro_rules! row5s_fn {
    ($name:ident, $feat:literal, $t:ty, $lanes:expr, $splat:ident, $load:ident, $load_full:ident, $store:ident,
     $store_full:ident, $min:ident, $max:ident) => {
        #[target_feature(enable = $feat)]
        fn $name(r: [&[$t]; 6], out: &mut [$t]) {
            const N: usize = $lanes;
            const S: usize = 2048 / size_of::<$t>();
            const B: usize = S + 2 * N;
            let w = out.len();
            let r = [&r[0][..w], &r[1][..w], &r[2][..w], &r[3][..w], &r[4][..w]];
            let last = [r[0][w - 1], r[1][w - 1], r[2][w - 1], r[3][w - 1], r[4][w - 1]];
            // buf[j][N + i] = rank j of column x0 + i; buf[j][..N] holds the vector before the
            // strip, buf[j][N + S..] the vector after it (only its first two columns are read)
            let mut buf = [[<$t>::default(); B]; 5];
            macro_rules! put {
                ($q:expr, $v:expr) => {{
                    let v = $v;
                    let q = $q;
                    $store_full(&mut buf[0][q..q + N], v[0]);
                    $store_full(&mut buf[1][q..q + N], v[1]);
                    $store_full(&mut buf[2][q..q + N], v[2]);
                    $store_full(&mut buf[3][q..q + N], v[3]);
                    $store_full(&mut buf[4][q..q + N], v[4]);
                }};
            }
            macro_rules! sorted_at {
                ($x:expr) => {{
                    let x: usize = $x;
                    if x + N <= w {
                        sort5_regs!(
                            $min,
                            $max,
                            [
                                $load_full(&r[0][x..x + N]),
                                $load_full(&r[1][x..x + N]),
                                $load_full(&r[2][x..x + N]),
                                $load_full(&r[3][x..x + N]),
                                $load_full(&r[4][x..x + N]),
                            ]
                        )
                    } else {
                        sort5_regs!(
                            $min,
                            $max,
                            [
                                $load(r[0], x, last[0]),
                                $load(r[1], x, last[1]),
                                $load(r[2], x, last[2]),
                                $load(r[3], x, last[3]),
                                $load(r[4], x, last[4]),
                            ]
                        )
                    }
                }};
            }
            // column -1, -2: copies of column 0
            put!(
                0,
                sort5_regs!(
                    $min,
                    $max,
                    [$splat(r[0][0]), $splat(r[1][0]), $splat(r[2][0]), $splat(r[3][0]), $splat(r[4][0])]
                )
            );
            put!(N, sorted_at!(0));
            let mut x0 = 0;
            while x0 < w {
                let n = (w - x0).min(S);
                let nv = n.div_ceil(N);
                // sort vectors 1 ..= nv of the strip (vector 0 is carried over)
                let mut i = 1;
                while i <= nv && i <= S / N {
                    put!(N + i * N, sorted_at!(x0 + i * N));
                    i += 1;
                }
                // select
                let mut i = 0;
                while i < nv && i < S / N {
                    let p = N + i * N - 2;
                    let a = &buf[0][p..p + N + 4];
                    let b = &buf[1][p..p + N + 4];
                    let c = &buf[2][p..p + N + 4];
                    let d = &buf[3][p..p + N + 4];
                    let e = &buf[4][p..p + N + 4];
                    macro_rules! col {
                        ($k:expr) => {
                            [
                                $load_full(&a[$k..$k + N]),
                                $load_full(&b[$k..$k + N]),
                                $load_full(&c[$k..$k + N]),
                                $load_full(&d[$k..$k + N]),
                                $load_full(&e[$k..$k + N]),
                            ]
                        };
                    }
                    let (c0, c1, c2, c3, c4) = (col!(0), col!(1), col!(2), col!(3), col!(4));
                    let o = sel5x5_regs!(
                        $min,
                        $max,
                        [
                            c0[0], c0[1], c0[2], c0[3], c0[4], c1[0], c1[1], c1[2], c1[3], c1[4], c2[0], c2[1],
                            c2[2], c2[3], c2[4], c3[0], c3[1], c3[2], c3[3], c3[4], c4[0], c4[1], c4[2], c4[3],
                            c4[4]
                        ]
                    );
                    let x = x0 + i * N;
                    if x + N <= w {
                        $store_full(&mut out[x..x + N], o[0]);
                    } else {
                        $store(&mut out[x..], o[0]);
                    }
                    i += 1;
                }
                // carry the last vector and the one after the strip to the front
                for j in 0..5 {
                    buf[j].copy_within(S..S + 2 * N, 0);
                }
                x0 += S;
            }
        }
    };
}

// ---------------------------------------------------------------- AVX-512 (F + BW)

/// Lanes `at..` of `s` (as many as fit in 64 bytes); lanes past the end of `s` are `fill`.
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn load_512<T: Pixel>(s: &[T], at: usize, fill: T) -> __m512i {
    let n = 64 / size_of::<T>();
    match s.get(at..at + n) {
        Some(v) => mem::load_512(v),
        None if at < s.len() => mem::load_512_partial(&s[at..], splat_512(fill)),
        None => splat_512(fill),
    }
}

#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn load_512_full<T: Pixel>(s: &[T]) -> __m512i {
    mem::load_512(s)
}

#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn store_512_full<T: Pixel>(d: &mut [T], v: __m512i) {
    mem::store_512(d, v)
}

/// Writes as many lanes of `v` as `d` has, up to a whole register.
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn store_512<T: Pixel>(d: &mut [T], v: __m512i) {
    let n = 64 / size_of::<T>();
    match d.get_mut(..n) {
        Some(d) => mem::store_512(d, v),
        None => mem::store_512_partial(d, v),
    }
}

#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn splat_512<T: Pixel>(v: T) -> __m512i {
    match v.to_bits64() {
        (1, b) => _mm512_set1_epi8(b as u8 as i8),
        (2, b) => _mm512_set1_epi16(b as u16 as i16),
        (4, b) => _mm512_set1_epi32(b as u32 as i32),
        (_, b) => _mm512_set1_epi64(b as i64),
    }
}

macro_rules! splat_fn {
    ($name:ident, $feat:literal, $t:ty, $reg:ty, $generic:ident) => {
        #[target_feature(enable = $feat)]
        #[inline]
        fn $name(v: $t) -> $reg {
            $generic(v)
        }
    };
}

// One-pixel shifts across the boundary between two vectors. AVX-512 computes nothing
// shared per boundary, so `pre` just keeps both vectors: `left(s, c)` uses `s.0` (the
// vector before `c`) and `right(c, s)` uses `s.1` (the vector after `c`).
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn pre_512(a: __m512i, b: __m512i) -> (__m512i, __m512i) {
    (a, b)
}
// 8- and 16-bit lanes: bring the neighbouring 128-bit lane in with valignq, then shift
// bytes within each 128-bit lane
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn left8_512((p, _): (__m512i, __m512i), c: __m512i) -> __m512i {
    _mm512_alignr_epi8::<15>(c, _mm512_alignr_epi64::<6>(c, p))
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn right8_512(c: __m512i, (_, n): (__m512i, __m512i)) -> __m512i {
    _mm512_alignr_epi8::<1>(_mm512_alignr_epi64::<2>(n, c), c)
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn left16_512((p, _): (__m512i, __m512i), c: __m512i) -> __m512i {
    _mm512_alignr_epi8::<14>(c, _mm512_alignr_epi64::<6>(c, p))
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn right16_512(c: __m512i, (_, n): (__m512i, __m512i)) -> __m512i {
    _mm512_alignr_epi8::<2>(_mm512_alignr_epi64::<2>(n, c), c)
}
// 32- and 64-bit lanes: valignd / valignq shift across the whole register in one op
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn left32_512((p, _): (__m512i, __m512i), c: __m512i) -> __m512i {
    _mm512_alignr_epi32::<15>(c, p)
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn right32_512(c: __m512i, (_, n): (__m512i, __m512i)) -> __m512i {
    _mm512_alignr_epi32::<1>(n, c)
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn left64_512((p, _): (__m512i, __m512i), c: __m512i) -> __m512i {
    _mm512_alignr_epi64::<7>(c, p)
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn right64_512(c: __m512i, (_, n): (__m512i, __m512i)) -> __m512i {
    _mm512_alignr_epi64::<1>(n, c)
}

macro_rules! minmax_512 {
    ($min:ident, $max:ident, $imin:ident, $imax:ident) => {
        #[target_feature(enable = "avx512f,avx512bw")]
        #[inline]
        fn $min(a: __m512i, b: __m512i) -> __m512i {
            $imin(a, b)
        }
        #[target_feature(enable = "avx512f,avx512bw")]
        #[inline]
        fn $max(a: __m512i, b: __m512i) -> __m512i {
            $imax(a, b)
        }
    };
}
minmax_512!(min_u8_512, max_u8_512, _mm512_min_epu8, _mm512_max_epu8);
minmax_512!(min_u16_512, max_u16_512, _mm512_min_epu16, _mm512_max_epu16);
minmax_512!(min_i16_512, max_i16_512, _mm512_min_epi16, _mm512_max_epi16);
minmax_512!(min_u32_512, max_u32_512, _mm512_min_epu32, _mm512_max_epu32);
minmax_512!(min_i32_512, max_i32_512, _mm512_min_epi32, _mm512_max_epi32);

// Floats: `Pixel::min2(a, b)` is `if b < a { b } else { a }` and `max2(a, b)` is
// `if a < b { b } else { a }`. MINPS/MAXPS return their second operand unless the first
// compares strictly less/greater, so the operands go in as (b, a): the same result as the
// portable code for signed zeros and NaNs.
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn min_f32_512(a: __m512i, b: __m512i) -> __m512i {
    _mm512_castps_si512(_mm512_min_ps(_mm512_castsi512_ps(b), _mm512_castsi512_ps(a)))
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn max_f32_512(a: __m512i, b: __m512i) -> __m512i {
    _mm512_castps_si512(_mm512_max_ps(_mm512_castsi512_ps(b), _mm512_castsi512_ps(a)))
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn min_f64_512(a: __m512i, b: __m512i) -> __m512i {
    _mm512_castpd_si512(_mm512_min_pd(_mm512_castsi512_pd(b), _mm512_castsi512_pd(a)))
}
#[target_feature(enable = "avx512f,avx512bw")]
#[inline]
fn max_f64_512(a: __m512i, b: __m512i) -> __m512i {
    _mm512_castpd_si512(_mm512_max_pd(_mm512_castsi512_pd(b), _mm512_castsi512_pd(a)))
}

splat_fn!(splat_u8_512, "avx512f,avx512bw", u8, __m512i, splat_512);
splat_fn!(splat_u16_512, "avx512f,avx512bw", u16, __m512i, splat_512);
splat_fn!(splat_i16_512, "avx512f,avx512bw", i16, __m512i, splat_512);
splat_fn!(splat_u32_512, "avx512f,avx512bw", u32, __m512i, splat_512);
splat_fn!(splat_i32_512, "avx512f,avx512bw", i32, __m512i, splat_512);
splat_fn!(splat_f32_512, "avx512f,avx512bw", f32, __m512i, splat_512);
splat_fn!(splat_f64_512, "avx512f,avx512bw", f64, __m512i, splat_512);

row_fn!(
    row_u8_512,
    "avx512f,avx512bw",
    u8,
    64,
    splat_u8_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_u8_512,
    max_u8_512,
    pre_512,
    left8_512,
    right8_512
);
row_fn!(
    row_u16_512,
    "avx512f,avx512bw",
    u16,
    32,
    splat_u16_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_u16_512,
    max_u16_512,
    pre_512,
    left16_512,
    right16_512
);
row_fn!(
    row_i16_512,
    "avx512f,avx512bw",
    i16,
    32,
    splat_i16_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_i16_512,
    max_i16_512,
    pre_512,
    left16_512,
    right16_512
);
row_fn!(
    row_u32_512,
    "avx512f,avx512bw",
    u32,
    16,
    splat_u32_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_u32_512,
    max_u32_512,
    pre_512,
    left32_512,
    right32_512
);
row_fn!(
    row_i32_512,
    "avx512f,avx512bw",
    i32,
    16,
    splat_i32_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_i32_512,
    max_i32_512,
    pre_512,
    left32_512,
    right32_512
);
row_fn!(
    row_f32_512,
    "avx512f,avx512bw",
    f32,
    16,
    splat_f32_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_f32_512,
    max_f32_512,
    pre_512,
    left32_512,
    right32_512
);
row_fn!(
    row_f64_512,
    "avx512f,avx512bw",
    f64,
    8,
    splat_f64_512,
    load_512,
    load_512_full,
    store_512,
    store_512_full,
    min_f64_512,
    max_f64_512,
    pre_512,
    left64_512,
    right64_512
);

// ---------------------------------------------------------------- AVX2

/// Lanes `at..` of `s` (as many as fit in 32 bytes); lanes past the end of `s` are `fill`.
#[target_feature(enable = "avx2")]
#[inline]
fn load_256<T: Pixel>(s: &[T], at: usize, fill: T) -> __m256i {
    let n = 32 / size_of::<T>();
    match s.get(at..at + n) {
        Some(v) => mem::load_256(v),
        None => {
            // AVX2 has no byte-masked load: go through a padded copy (once per row)
            let mut t = [fill; 32];
            if at < s.len() {
                t[..s.len() - at].copy_from_slice(&s[at..]);
            }
            mem::load_256(&t[..n])
        }
    }
}

#[target_feature(enable = "avx2")]
#[inline]
fn load_256_full<T: Pixel>(s: &[T]) -> __m256i {
    mem::load_256(s)
}

#[target_feature(enable = "avx2")]
#[inline]
fn store_256_full<T: Pixel>(d: &mut [T], v: __m256i) {
    mem::store_256(d, v)
}

/// Writes as many lanes of `v` as `d` has, up to a whole register.
#[target_feature(enable = "avx2")]
#[inline]
fn store_256<T: Pixel>(d: &mut [T], v: __m256i) {
    let n = 32 / size_of::<T>();
    match d.get_mut(..n) {
        Some(d) => mem::store_256(d, v),
        None => {
            let mut t = [T::default(); 32];
            mem::store_256(&mut t[..n], v);
            let k = d.len();
            d.copy_from_slice(&t[..k]);
        }
    }
}

#[target_feature(enable = "avx2")]
#[inline]
fn splat_256<T: Pixel>(v: T) -> __m256i {
    match v.to_bits64() {
        (1, b) => _mm256_set1_epi8(b as u8 as i8),
        (2, b) => _mm256_set1_epi16(b as u16 as i16),
        (4, b) => _mm256_set1_epi32(b as u32 as i32),
        (_, b) => _mm256_set1_epi64x(b as i64),
    }
}

// The 128-bit halves `[a.hi, b.lo]`: shared by the right shift of `a` and the left shift
// of `b`, so each boundary costs one cross-lane permute.
#[target_feature(enable = "avx2")]
#[inline]
fn pre_256(a: __m256i, b: __m256i) -> __m256i {
    _mm256_permute2x128_si256::<0x21>(a, b)
}
macro_rules! shifts_256 {
    ($left:ident, $right:ident, $bytes:literal, $rest:literal) => {
        #[target_feature(enable = "avx2")]
        #[inline]
        fn $left(s: __m256i, c: __m256i) -> __m256i {
            _mm256_alignr_epi8::<$rest>(c, s)
        }
        #[target_feature(enable = "avx2")]
        #[inline]
        fn $right(c: __m256i, s: __m256i) -> __m256i {
            _mm256_alignr_epi8::<$bytes>(s, c)
        }
    };
}
shifts_256!(left8_256, right8_256, 1, 15);
shifts_256!(left16_256, right16_256, 2, 14);
shifts_256!(left32_256, right32_256, 4, 12);
shifts_256!(left64_256, right64_256, 8, 8);
// two-pixel shifts, for the 5x5 rows
shifts_256!(left2x32_256, right2x32_256, 8, 8);

macro_rules! minmax_256 {
    ($min:ident, $max:ident, $imin:ident, $imax:ident) => {
        #[target_feature(enable = "avx2")]
        #[inline]
        fn $min(a: __m256i, b: __m256i) -> __m256i {
            $imin(a, b)
        }
        #[target_feature(enable = "avx2")]
        #[inline]
        fn $max(a: __m256i, b: __m256i) -> __m256i {
            $imax(a, b)
        }
    };
}
minmax_256!(min_u8_256, max_u8_256, _mm256_min_epu8, _mm256_max_epu8);
minmax_256!(min_u16_256, max_u16_256, _mm256_min_epu16, _mm256_max_epu16);
minmax_256!(min_i16_256, max_i16_256, _mm256_min_epi16, _mm256_max_epi16);
minmax_256!(min_u32_256, max_u32_256, _mm256_min_epu32, _mm256_max_epu32);
minmax_256!(min_i32_256, max_i32_256, _mm256_min_epi32, _mm256_max_epi32);

// operand order as for AVX-512 above
#[target_feature(enable = "avx2")]
#[inline]
fn min_f32_256(a: __m256i, b: __m256i) -> __m256i {
    _mm256_castps_si256(_mm256_min_ps(_mm256_castsi256_ps(b), _mm256_castsi256_ps(a)))
}
#[target_feature(enable = "avx2")]
#[inline]
fn max_f32_256(a: __m256i, b: __m256i) -> __m256i {
    _mm256_castps_si256(_mm256_max_ps(_mm256_castsi256_ps(b), _mm256_castsi256_ps(a)))
}
#[target_feature(enable = "avx2")]
#[inline]
fn min_f64_256(a: __m256i, b: __m256i) -> __m256i {
    _mm256_castpd_si256(_mm256_min_pd(_mm256_castsi256_pd(b), _mm256_castsi256_pd(a)))
}
#[target_feature(enable = "avx2")]
#[inline]
fn max_f64_256(a: __m256i, b: __m256i) -> __m256i {
    _mm256_castpd_si256(_mm256_max_pd(_mm256_castsi256_pd(b), _mm256_castsi256_pd(a)))
}

splat_fn!(splat_u8_256, "avx2", u8, __m256i, splat_256);
splat_fn!(splat_u16_256, "avx2", u16, __m256i, splat_256);
splat_fn!(splat_i16_256, "avx2", i16, __m256i, splat_256);
splat_fn!(splat_u32_256, "avx2", u32, __m256i, splat_256);
splat_fn!(splat_i32_256, "avx2", i32, __m256i, splat_256);
splat_fn!(splat_f32_256, "avx2", f32, __m256i, splat_256);
splat_fn!(splat_f64_256, "avx2", f64, __m256i, splat_256);

row_fn!(
    row_u8_256,
    "avx2",
    u8,
    32,
    splat_u8_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_u8_256,
    max_u8_256,
    pre_256,
    left8_256,
    right8_256
);
row_fn!(
    row_u16_256,
    "avx2",
    u16,
    16,
    splat_u16_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_u16_256,
    max_u16_256,
    pre_256,
    left16_256,
    right16_256
);
row_fn!(
    row_i16_256,
    "avx2",
    i16,
    16,
    splat_i16_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_i16_256,
    max_i16_256,
    pre_256,
    left16_256,
    right16_256
);
row_fn!(
    row_u32_256,
    "avx2",
    u32,
    8,
    splat_u32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_u32_256,
    max_u32_256,
    pre_256,
    left32_256,
    right32_256
);
row_fn!(
    row_i32_256,
    "avx2",
    i32,
    8,
    splat_i32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_i32_256,
    max_i32_256,
    pre_256,
    left32_256,
    right32_256
);
row_fn!(
    row_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    right32_256
);
row_fn!(
    row_f64_256,
    "avx2",
    f64,
    4,
    splat_f64_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f64_256,
    max_f64_256,
    pre_256,
    left64_256,
    right64_256
);

row5_fn!(
    row5_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    left2x32_256,
    right32_256,
    right2x32_256,
    pf_none
);


row5_fn!(
    row5a_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    left2x32_256,
    right32_256,
    right2x32_256,
    pf_t0_near
);


row5_fn!(
    row5b_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    left2x32_256,
    right32_256,
    right2x32_256,
    pf_t1_ahead
);


row5_fn!(
    row5c_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    left2x32_256,
    right32_256,
    right2x32_256,
    pf_t0_ahead
);


row5_fn!(
    row5d_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256,
    pre_256,
    left32_256,
    left2x32_256,
    right32_256,
    right2x32_256,
    pf_t1_near
);


#[inline(always)]
fn pf_none<T: Pixel>(_ahead: &[T], _r4: &[T], _x: usize) {}
#[inline(always)]
fn pf_t0_near<T: Pixel>(_ahead: &[T], r4: &[T], x: usize) {
    mem::prefetch(r4, x + 1024 / size_of::<T>())
}
#[inline(always)]
fn pf_t1_near<T: Pixel>(_ahead: &[T], r4: &[T], x: usize) {
    mem::prefetch_l2(r4, x + 2048 / size_of::<T>())
}
#[inline(always)]
fn pf_t0_ahead<T: Pixel>(ahead: &[T], _r4: &[T], x: usize) {
    mem::prefetch(ahead, x)
}
#[inline(always)]
fn pf_t1_ahead<T: Pixel>(ahead: &[T], _r4: &[T], x: usize) {
    mem::prefetch_l2(ahead, x)
}

row5s_fn!(
    row5s_f32_256,
    "avx2",
    f32,
    8,
    splat_f32_256,
    load_256,
    load_256_full,
    store_256,
    store_256_full,
    min_f32_256,
    max_f32_256
);
