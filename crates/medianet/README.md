# medianet

Median filters (3x3, 5x5, 7x7) for `u8`, `u16`, `i16`, `u32`, `i32`, `f32` and `f64`
images, built from min/max kernels that are machine-checked with the 0-1 principle.

- **Zero dependencies.** `cargo tree -e normal -p medianet` prints one line. `no_std` +
  `alloc`; builds for `wasm32-unknown-unknown`.
- **Verified kernels.** Every kernel is a plain-text min/max program in
  [`kernels/*.mm`](kernels). `medianet verify` checks each one on *every* admissible 0-1
  input (2^25 vectors for the 25-input network in 0.09 s), and `build.rs` generates the
  SIMD code from the same files, so the code that runs is the code that was proved.
- **Machine-checked in Lean 4.** [`lean/Medianet`](../../lean/Medianet) proves, with no
  `sorry` and no `native_decide`, that every kernel file returns the median (or sorts) for
  every input of every linearly ordered type, and that the separable 3x3, 5x5 and 7x7
  filters return the median of the whole window (see [Lean proof](#lean-proof)).
- **Fast.** One core of a 4 vCPU Xeon (AVX-512): 3x3 `u8` at 9,772 Mpix/s and 5x5 `u8`
  at 2,063 Mpix/s, 1.7x and 1.9x OpenCV 5.1's `cv::medianBlur` on the same machine;
  7x7 `u8` 26x. Every window and type OpenCV supports is faster, except 5x5 `f32` on
  CPUs without AVX-512 (0.9x); see the tables below.
- **Safe.** `unsafe` is denied crate-wide except in `src/dispatch.rs`, which calls
  `#[target_feature]` functions after `is_x86_feature_detected!` and holds the
  bounds-checked vector loads, stores and prefetch those functions use.

```rust
use medianet::{median_filter, KernelSize};

let (w, h) = (640, 480);
let src = vec![0u8; w * h];
let mut dst = vec![0u8; w * h];
median_filter(&src, &mut dst, w, h, KernelSize::K5)?;
# Ok::<(), medianet::Error>(())
```

Strided images, an explicit strategy, and threads:
`median_filter_strided(src, src_stride, dst, dst_stride, w, h, size, Method::Auto)` and
`median_filter_threads(..., threads)` (`std` feature). Borders replicate the edge pixel,
like `cv::medianBlur` (`BORDER_REPLICATE`); outputs are byte-identical to OpenCV for
`u8` (3, 5, 7) and `u16` (3, 5), checked by `research/medianet/bench/opencv_compare.py`.

## How it works

A min/max program commutes with every monotone map, so it returns the median of all
inputs iff it returns the majority bit on all 0-1 inputs. The verifier enumerates the
admissible 0-1 vectors 64 at a time in the bits of a `u64` (min = AND, max = OR).

Two strategies, chosen by `Method::Auto`:

| window | strategy | kernels | live min/max ops per pixel |
|---|---|---|---:|
| 3x3 | separable: sort each column once, then select from 3 sorted columns | `sort3` + `sel3x3` | 6 + 12 = 18 (both proven minimal) |
| 5x5 | separable | `sort5` + `sel5x5` | 18 + 86 = 104 |
| 7x7 | separable | `sort7` + `sel7x7` | 32 + 240 = 272 |

`Method::Direct` runs one median network per window instead: `median9` (30 ops, OpenCV's
3x3 network) or `median25` (146 ops, OpenCV's 5x5 network); the best known 49-input median
network costs 410. A search for smaller programs that read values more than once (OP-08,
`research/medianet/RESULTS.md` 3.2) found none; the last 10 ops of `median25` are proved
minimal for the values they read. Each column sort is reused by the k windows that contain that column,
the arrangement of classic FPGA median filters (J. L. Smith, *Implementing Median Filters
in XC4000E FPGAs*, Xilinx Xcell 23, 1996).

On AVX-512 and AVX2 the 3x3 filter works one output row at a time and never stores the
sorted columns: it sorts the three columns of one vector of pixels in registers, gets the
left and right neighbour columns by shifting those sorted vectors one pixel against the
previous and next vector (`valignq` + `vpalignr` and friends), runs `sel3x3`, and writes
the row. Each source row is loaded three times (from cache) and each output row stored once; the row two
below is prefetched. The 5x5 filter on AVX-512 and AVX2 sorts the five rows of each column
of a 1 KiB strip into five rank rows that stay in L1, then runs `sel5x5` on unaligned loads
of them, which the CPU folds into the min/max instructions: no spills, no shuffles, and
almost nothing but the 104 min/max ops per vector on the two vector ALU ports (keeping the
5x5 column sorts in registers like 3x3 spills 34 times per vector on AVX2;
`research/medianet/RESULTS.md` 4.3). 7x7 and the portable path sort columns into a row
buffer and select from it.

The 7x7 kernel cannot be checked on all 2^49 inputs. It is verified compositionally:
`sort7` is a sorting network (2^7 vectors) and `sel7x7` returns the median for every input
whose 7 columns are sorted (8^7 = 2,097,152 vectors); `tests/verifier.rs` cross-checks the
same argument by brute force on the flattened 3x3 and 5x5 compositions. The composition step
(sorting the columns permutes the window, so its median is unchanged) is proved in Lean as
`Medianet.separable7x7_eq`, together with the 3x3 and 5x5 cases.

The selection kernels assume sorted columns (`pre cols k k` in the `.mm` header). They are
found by `research/medianet/search/`: sorting the rank-rows as well turns the window into a
Young tableau in which only 13 (5x5) or 29 (7x7) cells can hold the median, a published
median network on those candidates is pruned to the comparators that can still swap
(`tableau.py`), and SAT window resynthesis with observability don't-cares (`resynth.py`)
shrinks the result from 98 to 86 ops (5x5) and from 294 to 250 (7x7); plateau moves in
`resynth2.py` took 7x7 on to 240 (OP-02).

How close to optimal: `sel3x3` (12) and `sort3` (6) are proven minimal by DRAT-checked
exact synthesis (`research/medianet/exact/certs/SEL3x3_lb12.cert`, `SORT3_lb6.cert`), so 18
ops per pixel is the minimum for a 3x3 filter that sorts each column once and selects from
the sorted columns. For 5x5 and 7x7 only weak bounds are proven: `sel5x5` >= 30 and
`sel7x7` >= 61 (`research/medianet/RESULTS.md` section 3.1; uses MAJ_7 >= 19, the median of 7 needs at least 19 min/max ops).

## Throughput

One thread, Mpix/s, 4096x4096, on a 4 vCPU KVM guest of an Intel Xeon (Granite Rapids,
2.3 GHz nominal, 2 MB L2 per core, AVX-512BW), `Method::Auto`, against OpenCV 5.1.0
(`opencv-python-headless`, `cv2.setNumThreads(1)`) in the same process on the same numpy
arrays. This shared VM drifts by 15-30% from minute to minute, so
[`research/medianet/bench/interleaved.py`](../../research/medianet/bench/interleaved.py)
`--rounds 7` alternates the contenders case by case; the table keeps each contender's best
round and gives the per-round ratio's median in parentheses.

OpenCV dispatches `medianBlur` to AVX-512 on this CPU. The AVX-512 columns compare with
OpenCV as installed; the AVX2 columns compare with the same OpenCV restricted to AVX2 by
`OPENCV_CPU_DISABLE=AVX512-SKX,AVX512-CLX` (a separate run, so its OpenCV column differs).
(An earlier version of this table assumed OpenCV had no AVX-512 path and set the AVX2
column against OpenCV's AVX-512 code; `RESULTS.md` 4.3 has the details.)

| window | type | OpenCV AVX-512 | medianet AVX-512 | ratio | OpenCV AVX2 | medianet AVX2 | ratio |
|---|---|---:|---:|---:|---:|---:|---:|
| 3x3 | u8  | 5,711 | 9,685 | 1.70 (1.70) | 3,970 | 12,439 | 3.13 (3.07) |
| 3x3 | u16 | 3,938 | 6,762 | 1.72 (1.26) | 3,877 | 5,950 | 1.53 (1.52) |
| 3x3 | f32 | 1,992 | 2,946 | 1.48 (1.13) | 1,488 | 2,172 | 1.46 (1.38) |
| 5x5 | u8  | 1,117 | 2,208 | 1.98 (2.00) | 1,004 | 2,313 | 2.30 (2.28) |
| 5x5 | u16 |   599 | 1,135 | 1.90 (1.90) |   577 | 1,034 | 1.79 (1.78) |
| 5x5 | f32 |   456 |   692 | 1.52 (1.50) |   263 |   504 | 1.91 (1.90) |
| 7x7 | u8  |  30.5 |   849 | 27.8 (27.0) |  30.9 |   761 | 24.6 (24.7) |
| 7x7 | u16 | n/a (8-bit only) | 383 | | n/a | 356 | |
| 7x7 | f32 | n/a | 234 | | n/a | 160 | |

Measured 2026-12-09 13:12-13:17 UTC. The medianet AVX2 path is also ahead of OpenCV's
AVX-512 code in every cell (same run as the AVX-512 columns, median per-round ratio): 3x3
u8 1.59, u16 1.23, f32 1.14; 5x5 u8 2.01, u16 1.89, f32 1.19; 7x7 u8 25.2.

All 7x7 cells were measured with the 250-op `sel7x7` (`u16`/`f32` by `medianet bench 4096
4096`); the 240-op kernel of OP-02 was A/B-timed against it in one process (`research/medianet/bench/ab_kernels.py`,
2048x2048, 7 rounds, median per-round ratio, AVX-512 / AVX2): `u8` 1.026 / 1.058, `u16`
1.031 / 1.029, `f32` 1.028 / 1.016. Smaller images fit in L2
and the 3x3 ratios grow; larger ones are bound by memory bandwidth that other tenants of
this VM share, so their ratios move between sessions (1080p `u8` ranged from 0.9x to 1.6x
before the prefetch was added). 3x3, AVX-512, median per-round ratio, 7 rounds:

| image | u8 | u16 | f32 |
|---|---:|---:|---:|
| 640x480   | 1.87 | 1.71 | 1.53 |
| 1920x1080 | 1.34 | 1.34 | 1.27 |
| 3840x2160 | 1.53 | 1.42 | 1.22 |
| 4096x4096 | 1.74 | 1.26 | 1.07 |

Outputs are byte-identical to OpenCV for every `u8` and `u16` cell above (checked by the
same script before timing). All four cores (`median_filter_threads`, AVX-512, `u8`):
3x3 20,975, 5x5 6,751 (5,349 before the strip rows), 7x7 2,412 Mpix/s.

Rust alternatives for comparison: `imageproc::filter::median_filter` uses a sliding
histogram (Huang, O(r) per pixel); the phase-0 probe measured that family at 36-44 Mpix/s
for 5x5 `u8` on this machine.

## Lean proof

[`lean/Medianet`](../../lean/Medianet) (core Lean 4, no Mathlib; `make lean` at the
repository root, run in CI by `.github/workflows/lean.yml`):

| theorem | statement |
|---|---|
| `Medianet.Kernels.<kernel>_correct` | for each of the 12 `kernels/*.mm`: on every input allowed by its `pre` line, output `i` is element `rank_i` of the sorted input (`Program.Correct`) |
| `median9_eq`, `median25_eq` (`Method::Direct`) | `run median9 xs = [(sort xs)[4]]`, `run median25 xs = [(sort xs)[12]]` |
| `sel3x3_eq`, `sel5x5_eq`, `sel7x7_eq` | on sorted columns: `[(sort xs)[4]]`, `[(sort xs)[12]]`, `[(sort xs)[24]]` |
| `separable3x3_eq`, `separable5x5_eq`, `separable7x7_eq` (`Method::Auto`) | sort every column of the window, then select: `[(sort window)[k*k/2]]`, for every window |

`sort` is core Lean's `List.mergeSort`. The statements hold for every type with a lawful
linear order (core's `Std.IsLinearOrder`, `Std.LawfulOrderMin`, `Std.LawfulOrderMax`):
`UInt8`, `UInt16`, `Int16`, `UInt32`, `Int32` (checked in `Medianet/Audit.lean`), `Nat`,
`Int`. They do not cover `f32`/`f64` (NaN and signed zero, see below), and they are about
the `.mm` programs, not the SIMD code `build.rs` generates from them.

How: a min/max program commutes with every monotone map, so it returns rank `r` on every
input iff it does on every 0-1 input (proved, `Medianet.rank_of_bool`). The 0-1 inputs are
checked exhaustively by a bit-packed evaluator whose soundness is proved
(`Medianet.check_sound`) and which the Lean kernel runs with `decide +kernel` (GMP-backed
`Nat` `&&&`/`|||` over 2^21-bit numbers for `sel7x7`). All 12 checks take about 20 s and
3.8 GB on one core. Every headline theorem depends only on `propext`, `Classical.choice`
and `Quot.sound`, pinned with `#guard_msgs` in `Medianet/Audit.lean`. Mutation test: every
one of 1,018 single-instruction mutants of the 12 kernels (instruction dropped, min/max
swapped, output moved) fails the check
(`research/medianet/lean/mutants.lean`).

The Lean copy of the kernels, `lean/Medianet/Kernels.lean`, is generated from
`kernels/*.mm` by `lean/Medianet/gen_kernels.py`; `make verify` here fails if it is stale.

## Gates

`make verify` (from this directory, or `make verify.medianet` at the repository root):
unsafe audit, `no_std` and `wasm32` builds, exhaustive verification of every kernel with
its live-op header rechecked, and the differential tests against the sort-based reference:
every type x size x method x ISA path, every 3x3 width from 1 to 200 (each vector-tail
case) and widths up to 5,000 (strip boundaries), every 5x5 width from 1 to 300 (`f32` with
ties, signed zeros and infinities, and `u8`), 5x5 rows across the 1 KiB strips of the x86
rows for all seven types, threaded against single-threaded, plus 1,000 random images, and
the generated Lean copy of the kernels in sync with `kernels/*.mm`. `make verify-full` adds
the throughput floor (5x5 `u8` >= 396 Mpix/s) and re-proves the DRAT lower-bound
certificates of `research/medianet/exact/certs/`.

## Patent note (not legal advice)

A. Adams, *Fast Median Filters using Separable Sorting Networks* (SIGGRAPH 2021) is
covered by US 11,756,175 B2 (Adobe, active). Its method sorts a core shared by a tile of
output pixels and merges the remaining rows and columns in stages. medianet does not do
that: it sorts single image columns and runs a fixed per-window selection network, the
1990s FPGA arrangement cited above.

**Claims read for OP-02 (2026-12-09).** The independent claims are 1 (medium), 9 (system)
and 17 (method). Claims 1 and 9 need all of: (a) selecting a subset (core) of pixels of an
input tile; (b) combining groups of extra columns with that subset into column-modified
subsets; (c) selecting a middle number of pixels from each; (d) combining groups of extra
rows with each into row-column-modified subsets; (e) generating an output tile by sorting
those with a diagonal sorting network that discards hyperbolic slices. Claim 17 inflates a
template median filter by a factor chosen from the processor type and runs it with a
sorting-network interpreter. medianet has no input tile, no core shared by several output
pixels and no column- or row-modified subsets, and no runtime-inflated template. Two notes
for anyone changing the filters:

- *Horizontal sharing* (two neighbouring 3x3 outputs reuse a partial result of the two
  columns they share, such as `max(lo[x], lo[x+1])`) would be a tile of output pixels with
  a shared core and one extra column per output, i.e. (a)-(c) almost word for word. We
  cannot tell whether the missing extra-row step keeps it outside the claims, so it is not
  in the crate (OP-02 item 4 stops at this reading).
- The tableau construction used offline to *derive* `sel5x5`/`sel7x7` (sort the rank rows
  of the window, keep the cells whose rank bounds allow the median) is the per-window form
  of element (e). The shipped kernels are fixed min/max programs on one window's sorted
  columns; elements (a)-(d) do not occur.

This is a reading of the claims, not legal advice.

## Floating point

`f32`/`f64` compare with IEEE `<`: `-0.0 == +0.0`, so the sign of a zero median can differ
from a `total_cmp` sort; NaN inputs give unspecified (non-panicking) output.
