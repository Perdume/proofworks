# medianet results

Machine: 4 vCPU Intel Xeon 2.3 GHz (AVX-512BW), 15 GB, rustc 1.97, kissat 4.0.4,
CaDiCaL 3.1.0, drat-trim (commit 2e3b2dc). Date: 2026-12-08.

## 1. Literature gate (CANDIDATES.md 2.3 "착수 전 문헌 게이트")

What is already known, so that nothing below is claimed twice:

- **The live min/max metric is not new.** Bert Dobbelaere's median-network list (page of
  2026-12-06) already prints a "cost" column = live min/max ops once unused CE halves are
  dropped (after Sekanina 2004): n = 7: 20, n = 9: 30, n = 25: 146, n = 49: 410. Phase 0
  said the list tracks only CE count and depth; that was wrong. All those costs are for
  compare-exchange networks.
- **Free-fan-out min/max programs** (AND/OR circuits) are a larger class. Sekanina's
  evolutionary median circuits (EvoWorkshops 2004) use it, but give no lower bounds.
- **Exact values.** MAJ-3-gate (majority-inverter) exact results for self-dual 7-input
  functions exist (Testa et al.); SAT-based circuit minimization papers (Kulikov et al.
  2018, 2022) work in the full binary basis; Sergeev's monotone result is for THR2. We
  found no published exact AND/OR (= min/max) size for MAJ_5 or MAJ_7.
- **Separable median filters**: Smith (Xilinx Xcell 23, 1996) column sharing for FPGA;
  Adams, *Fast Median Filters using Separable Sorting Networks* (SIGGRAPH 2021), patented
  as US 11,756,175 B2 (Adobe, active); Sugy (SIGGRAPH 2025) hierarchical tiling on GPU.
  medianet uses only the 1996-style column sharing.

## 2. Exact min/max complexity of the median (= monotone circuit size of MAJ_n)

| n | upper bound | lower bound | status | evidence |
|---:|---:|---:|---|---|
| 3 | 4 | 4 | **exact** | `exact/certs/MAJ3_lb4.cert`: h = 1..3 UNSAT, DRAT VERIFIED |
| 5 | 10 | 10 | **exact** | `exact/certs/MAJ5_lb10.cert`: h = 1..9 UNSAT, DRAT VERIFIED (h = 9: 5.6 s solve, 5.9 s check, 7.6 MB proof); 10-op program `crates/medianet/kernels/median5_exact.mm` |
| 7 | 20 | **17** | open (17..20) | `exact/certs/MAJ7_lb17.cert`: h = 1..16 UNSAT, DRAT VERIFIED; upper bound: Dobbelaere 13-CE network, cost 20 |

**MAJ_7 >= 17 (2026-12-09, OP-01).** No min/max program with 16 or fewer operations returns the
median of 7. The plain encoding did not get there: kissat ran "exactly 17/18/19 gates" for
45 min to 1 h 25 min each without an answer. Three additions made the difference:

1. *Restriction counting* (`exact/LEMMAS.md` L5). Fixing inputs of a circuit for THR_k^n leaves
   a circuit for a smaller threshold function, so on the matching care rows at least s(k', n')
   gates must stay "new" (not constant, not a copy of a free input or of an earlier gate), where
   s is the proven size of the smaller function. Implied by correctness, so no circuit is lost.
   MAJ_5, h = 9: 3.9 s -> 0.28 s.
2. *Selector-level form* (`--structural`): gates that read a fixed input, or an AND/OR chain that
   absorbs it, cannot be new. Hardest THR_3^6 cube at h = 13: 59 s -> 8 s; MAJ_7 h = 16:
   14 s -> 0.85 s.
3. *Exact sizes of the smaller threshold functions*, proved the same way (table below and
   `exact/certs/THR_table.md`), and cube-and-conquer (`exact/cube_prove.py`, kissat --unsat per
   cube, drat-trim per proof, one cover proof per split) where a single proof would be too large.

The MAJ_7 step uses s(3,6) = s(4,6) >= 14 for one fixed input and s(k,5) = 10 for two. The
gap to 20 rests on s(3,6) (the next lower-bound step needs s(3,6) = 15; 13-gate refutation:
280 cubes, 105 s solve in total) and on the h = 17..19 MAJ_7 instances.

### 2.1 Exact sizes of small threshold functions (k-th largest of n)

| n \\ k | 1 | 2 | 3 | 4 | 5 |
|---:|---:|---:|---:|---:|---:|
| 3 | 2 | **4** | 2 | | |
| 4 | 3 | **7** | **7** | 3 | |
| 5 | 4 | **10** | **10** | **10** | 4 |
| 6 | 5 | 12..13 | 14..15 | 14..15 | 12..13 |

Bold: exact (DRAT-checked refutations of every smaller h plus a circuit checked on all 2^n
inputs, `exact/circuits/`). Asymptotics are known (Sergeev, Diskretnaya Matematika 32(1), 2020:
2n + Theta(sqrt n) for k = 2, 3n + O(log n) for k = 3); these small exact values were not found
in the literature (checked 2026-12-09). s(2,4) = 7 and s(3,4) = 7 are also refuted at 6 by
`exact/naive_cnf.py`, an independent encoder without symmetry breaking.

Encoding improvements over the phase-0 probe (MAJ_5, same machine): separate operand
selectors with operand-value auxiliaries cut clauses 47,527 -> 13,462 (g = 10); SAT time
63.8 s -> 5.8 s; UNSAT g = 9 22.7 s -> 5.3 s with first-use input ordering. MAJ_7 g = 20:
1,173,323 -> 163,548 clauses.

### 2.2 Upper-bound search for MAJ_7

`search/resynth.py` on the 20-op Dobbelaere program, windows up to 14 ops (14 inputs), 30 min,
590 windows: no smaller program (it also accepts equal-size moves, so it walked the plateau).

## 3. Kernels shipped in `crates/medianet/kernels/`

All verified exhaustively by `medianet verify` (counts recomputed from the files).

| kernel | inputs | precondition | live ops | source |
|---|---:|---|---:|---|
| sort3 / sort5 / sort7 | 3 / 5 / 7 | none | 6 / 18 / 32 | optimal-size sorting networks |
| median3 / 5 / 7 / 9 | 3..9 | none | 4 / 10 / 20 / 30 | Dobbelaere list |
| median5_exact | 5 | none | 10 | SAT, optimal (section 2) |
| median25 | 25 | none | 146 | Dobbelaere / OpenCV 4.x 5x5 network |
| sel3x3 | 9 | 3 sorted columns | 12 | classic med3(max lows, med3 mids, min highs) |
| sel5x5 | 25 | 5 sorted columns | 86 | tableau construction (98) + SAT window resynthesis with observability don't-cares |
| sel7x7 | 49 | 7 sorted columns | 250 | tableau construction (294) + SAT window resynthesis with observability don't-cares |

Per-pixel cost of the filters: 3x3 direct 30 or separable 6 + 12 = 18; 5x5 separable
18 + 86 = 104 (OpenCV's direct network: 146); 7x7 separable 32 + 250 = 282 (best direct
network: 410).

### Selection-kernel search history (live ops)

| method | 5x5 | 7x7 |
|---|---:|---:|
| odd-even merge tree of the sorted columns (`tools/selnet.py`) | 124 | |
| Young-tableau pruning + merges (`tools/selnet.py`) | 120 | |
| randomized greedy (`search/selhunt.cpp`, 30 s) | 106 | |
| careprune: best 25/49-input median network, comparators that never swap on sorted columns deleted, wire assignment hill-climbed (`search/careprune.py`) | 100 | 308 |
| careprune + SAT window resynthesis (`search/resynth.py`) | 94 | 282 |
| tableau construction (`search/tableau.py`) | 98 | 294 |
| **tableau + SAT window resynthesis** | **86** | **250** |
| multi-start: 8 random tableau starts x 90 s resynthesis (`search/multistart.sh`) | 86-90 | |

The tableau construction sorts the rank-rows across the columns, which turns the k x k
window into a Young tableau. Cell (i, j) then has at least (i+1)(j+1)-1 elements below
it and (k-i)(k-j)-1 above, so only 13 cells (5x5) or 29 cells (7x7) can be the median,
and the answer is the median of those candidates, which goes to one of Dobbelaere's
median networks on 13 or 29 inputs. Those networks are far smaller than the 25/49-input
ones, and resynthesis then removes another 12 (5x5) and 44 (7x7) ops. The resynthesis
picks a random window of 3-10 connected ops, collects the window's input/output
behaviour on every admissible 0-1 vector plus the output combinations the rest of the
program cannot tell apart (observability don't-cares), and asks CaDiCaL for a smaller
AND/OR replacement. On both kernels the search stalled early: 5x5 reached 86 after 5 s
and tried 3,200 more windows over 10 minutes without a gain; 7x7 reached 250 after 141 s
and tried 4,700 more windows over 23 minutes without a gain. These are local optima of
this neighbourhood, not lower bounds.

In the filter, 7x7 went from 624 to 697 Mpix/s (u8), 331 to 383 (u16) and 180 to 213 (f32)
in an interleaved A/B run of the 308- and 250-op builds (2048x2048, best of 8 x 5); the
5x5 change (94 -> 86) is within this VM's noise (-6% to +5%).

## 4. Filter throughput

See `crates/medianet/README.md` for the tables. Summary (2026-12-09, GAPS.md G7), one
thread, 4096x4096, vs OpenCV 5.1.0 `cv::medianBlur` in the same process
(`bench/interleaved.py --rounds 7`, median of per-round ratios), AVX-512 / AVX2:
3x3 u8 1.74 / 1.66, 3x3 u16 1.26 / 1.19, 3x3 f32 1.07 / 1.08, 5x5 u8 1.84 / 1.71,
5x5 u16 1.54 / 1.45, 5x5 f32 1.06 / 0.90, 7x7 u8 26.6 / 25.0 (OpenCV falls back to a
histogram filter). Outputs byte-identical to OpenCV for u8 (3, 5, 7) and u16 (3, 5).

### 4.1 Why 3x3 lost, and what changed

The earlier table (separate-process timing) had 3x3 u8 at 0.74x and u16/f32 ahead. Timed
in one process on the same arrays, the old code was behind on all three 3x3 types on this
machine: u8 about 1.0x, u16 0.66x, f32 0.71x. OpenCV's 3x3 kernel loads its nine inputs
straight from the source rows and keeps everything in registers. The old medianet copied
each row into a padded ring buffer, ran the 30-op direct network for 16/32-bit pixels, and
for 8-bit pixels wrote the sorted columns to a buffer between the two stages. The cost was
memory traffic, not min/max count.

The new 3x3 path (`crates/medianet/src/x86.rs`) does one output row per call and stores
nothing in between:

1. load one vector from each of the three source rows (masked load for the tail, the edge
   pixel replicated past it) and sort the three columns with `sort3` (6 ops);
2. build the left and right neighbour columns by shifting the sorted vectors one pixel
   against the previous / next vector: AVX-512 8/16-bit lanes `valignq` + `vpalignr`,
   32/64-bit lanes `valignd`/`valignq`, AVX2 one shared `vperm2i128` per vector boundary
   + `vpalignr`; 6 shifts per vector;
3. run `sel3x3` (12 ops) on the 9 sorted vectors and store.

Both kernels come from the same `.mm` files as before (`build.rs` now also emits them as
register-only macros), so the 0-1 proofs still cover the code that runs. The vector width
is one register (64 or 32 bytes) for every type; the column sorts of the next vector are
computed once and carried to the next iteration.

The last step was a `PREFETCHT0` of the source row two below, at the current column.
A/B in one process: 1080p u8 1.47x -> 1.74x, 4096x4096 f32 1.16x -> 1.38x; the hardware
prefetchers alone left bandwidth unused on this VM with three input streams and one output
stream live.

Rejected: non-temporal stores (gains were inconsistent across sizes, and they evict the
output that the next filter in a pipeline would read); two output rows per iteration
sharing the middle column sorts (the shared-core idea of Adams 2021, avoided for the
patent reason in the README).

### 4.2 Strategy for the other windows

For every window and type the separable path now beats the direct one, so `Method::Auto`
always takes it. On the portable path (2048x2048, `MEDIANET_ISA=portable`): 3x3 u8
5,428 vs 3,011 Mpix/s, u16 2,011 vs 1,348, f32 1,004 vs 683; 5x5 u8 1,019 vs 766. The
portable 3x3 path and the 5x5/7x7 blocks sort columns into an L1-sized strip (rows outer,
strips inner); the 5x5/7x7 blocks read the source rows in place, with an aligned
left/right border fill, instead of copying them into a ring buffer.

Remaining gap: 5x5 f32 on AVX2 is 0.90x OpenCV (AVX-512 1.06x). It was not part of G7 and
is listed in GAPS.md.

Code-generation findings worth keeping:
- Passing kernels as `impl Fn` fn items left them in `Fn::call` shims compiled for the
  SSE2 baseline, so the AVX-512 path ran SSE2 code (5x5 u8 510 Mpix/s). Static dispatch
  through a trait fixed it (1,330).
- Per-op lane loops rely on SLP vectorization, which gave up on the 400-op 7x7 kernel for
  f32 (scalar `vminss`, 6.8 Mpix/s). Emitting one scalar program inside a loop over lanes
  hands the whole kernel to the loop vectorizer (152 Mpix/s).
- Lane width must match the register width per ISA (16/32/64 bytes), otherwise AVX2 spills.
- Closures defined inside generic code without `#[target_feature]` compile for the
  baseline ISA even when called from an AVX-512 function; closures defined inside the
  `#[target_feature]` function inherit its features. The 3x3 rows therefore use a macro
  for the loop body, not a closure helper.
- A loop over an array of column ranges, or the same loop body written twice in one
  function, made LLVM add alias checks and give up on vectorizing; the same work through
  separate `#[inline(always)]` functions that take slices (noalias) vectorized.
- LLVM rewrites `valignd` with a register-shuffle pattern into `vpermt2ps` for f32; same
  speed.
