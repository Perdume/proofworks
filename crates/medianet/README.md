# medianet

Median filters (3x3, 5x5, 7x7) for `u8`, `u16`, `i16`, `u32`, `i32`, `f32` and `f64`
images, built from min/max kernels that are machine-checked with the 0-1 principle.

- **Zero dependencies.** `cargo tree -e normal -p medianet` prints one line. `no_std` +
  `alloc`; builds for `wasm32-unknown-unknown`.
- **Verified kernels.** Every kernel is a plain-text min/max program in
  [`kernels/*.mm`](kernels). `medianet verify` checks each one on *every* admissible 0-1
  input (2^25 vectors for the 25-input network in 0.09 s), and `build.rs` generates the
  SIMD code from the same files, so the code that runs is the code that was proved.
- **Fast.** One core of a 4 vCPU Xeon (AVX-512): 5x5 `u8` at 1,535 Mpix/s, 1.77x
  OpenCV 5.1's `cv::medianBlur` on the same machine; 7x7 `u8` 20x; see the table below.
- **Safe.** `unsafe` is denied crate-wide except in `src/dispatch.rs`, which only calls
  `#[target_feature]` functions after `is_x86_feature_detected!`.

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
| 3x3 | direct: one median network per window | `median9` | 30 |
| 5x5 | separable: sort each column once, then select from 5 sorted columns | `sort5` + `sel5x5` | 18 + 94 = 112 |
| 7x7 | separable | `sort7` + `sel7x7` | 32 + 308 = 340 |

For reference, OpenCV's 5x5 kernel is the 85-comparator network with 146 live ops per
pixel (`kernels/median25.mm`, also available here as `Method::Direct`), and the best known
49-input median network costs 410. Each column sort is reused by the k windows that
contain that column, the arrangement of classic FPGA median filters (J. L. Smith,
*Implementing Median Filters in XC4000E FPGAs*, Xilinx Xcell 23, 1996).

The 7x7 kernel cannot be checked on all 2^49 inputs. It is verified compositionally:
`sort7` is a sorting network (2^7 vectors) and `sel7x7` returns the median for every input
whose 7 columns are sorted (8^7 = 2,097,152 vectors); `tests/verifier.rs` cross-checks the
same argument by brute force on the flattened 3x3 and 5x5 compositions.

The selection kernels assume sorted columns (`pre cols k k` in the `.mm` header). They are
found by `research/medianet/search/`: a median network is applied to column-sorted inputs,
every comparator that never swaps on that input class is deleted (`careprune.py`), and SAT
window resynthesis (`resynth.py`) then shrinks the result further.

## Throughput

`medianet bench 4096 4096`, one thread, best of 5, Mpix/s, 4 vCPU Intel Xeon 2.3 GHz
(AVX-512BW). OpenCV 5.1.0 (`opencv-python-headless`, `cv2.setNumThreads(1)`) on the same
machine, best of 7.

| window | type | medianet (AVX-512) | medianet (AVX2) | OpenCV 5.1 | ratio (AVX-512) |
|---|---|---:|---:|---:|---:|
| 3x3 | u8  | 4,235 | 2,965 | 4,414 | 0.96 |
| 3x3 | u16 | 2,020 | 1,667 | 1,084 | 1.86 |
| 3x3 | f32 |   843 |   761 |   612 | 1.38 |
| 5x5 | u8  | 1,535 | 1,072 |   869 | 1.77 |
| 5x5 | u16 |   685 |   583 |   400 | 1.71 |
| 5x5 | f32 |   398 |   284 |   243 | 1.64 |
| 7x7 | u8  |   500 |   462 |  25.1 | 19.9 |
| 7x7 | u16 |   212 |   235 | n/a (8-bit only) | |
| 7x7 | f32 |   152 |   111 | n/a | |

Rust alternatives for comparison: `imageproc::filter::median_filter` uses a sliding
histogram (Huang, O(r) per pixel); the phase-0 probe measured that family at 36-44 Mpix/s
for 5x5 `u8` on this machine.

## Gates

`make verify` (from this directory, or `make verify.medianet` at the repository root):
unsafe audit, `no_std` and `wasm32` builds, exhaustive verification of every kernel with
its live-op header rechecked, and the differential tests (every type x size x method x ISA
path against the sort-based reference, plus 1,000 random images). `make verify-full` adds
the throughput floor (5x5 `u8` >= 396 Mpix/s) and re-proves the DRAT lower-bound
certificates of `research/medianet/exact/certs/`.

## Patent note (not legal advice)

A. Adams, *Fast Median Filters using Separable Sorting Networks* (SIGGRAPH 2021) is
covered by US 11,756,175 B2 (Adobe, active). Its method sorts a core shared by a tile of
output pixels and merges the remaining rows and columns in stages. medianet does not do
that: it sorts single image columns and runs a fixed per-window selection network, the
1990s FPGA arrangement cited above.

## Floating point

`f32`/`f64` compare with IEEE `<`: `-0.0 == +0.0`, so the sign of a zero median can differ
from a `total_cmp` sort; NaN inputs give unspecified (non-panicking) output.
