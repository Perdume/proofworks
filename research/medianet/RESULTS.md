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
| 7 | 20 | open | not settled on this machine (see below) | Dobbelaere 13-CE network, cost 20 |

**MAJ_7 is not settled here.** The instances use the weight-slice principle (only the
70 inputs of weight 3 and 4 constrain the circuit) and the same symmetry breaking as MAJ_5.
kissat 4.0.4 with DRAT logging ran "exactly 19 gates" and "exactly 18 gates" for
1 h 25 min each and the first step of the lower-bound chain ("exactly 17 gates", which
`prove_lower_bound.sh 7 18` must refute) for 45 min, all without an answer (proof files
at 2.2, 2.0 and 1.5 GB). Whether the median of 7 needs 20 min/max ops stays open; no
claim is made for n = 7, and `sel7x7`/`median7` do not depend on it.

Encoding improvements over the phase-0 probe (MAJ_5, same machine): separate operand
selectors with operand-value auxiliaries cut clauses 47,527 -> 13,462 (g = 10); SAT time
63.8 s -> 5.8 s; UNSAT g = 9 22.7 s -> 5.3 s with first-use input ordering. MAJ_7 g = 20:
1,173,323 -> 163,548 clauses.

## 3. Kernels shipped in `crates/medianet/kernels/`

All verified exhaustively by `medianet verify` (counts recomputed from the files).

| kernel | inputs | precondition | live ops | source |
|---|---:|---|---:|---|
| sort3 / sort5 / sort7 | 3 / 5 / 7 | none | 6 / 18 / 32 | optimal-size sorting networks |
| median3 / 5 / 7 / 9 | 3..9 | none | 4 / 10 / 20 / 30 | Dobbelaere list |
| median5_exact | 5 | none | 10 | SAT, optimal (section 2) |
| median25 | 25 | none | 146 | Dobbelaere / OpenCV 4.x 5x5 network |
| sel3x3 | 9 | 3 sorted columns | 12 | classic med3(max lows, med3 mids, min highs); optimal (section 3.1) |
| sel5x5 | 25 | 5 sorted columns | 86 | tableau construction (98) + SAT window resynthesis with observability don't-cares |
| sel7x7 | 49 | 7 sorted columns | 240 | tableau construction (294) + SAT window resynthesis with observability don't-cares (250) + plateau moves (`resynth2.py`, section 3.1) |

Per-pixel cost of the filters: 3x3 direct 30 or separable 6 + 12 = 18; 5x5 separable
18 + 86 = 104 (OpenCV's direct network: 146); 7x7 separable 32 + 240 = 272 (best direct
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
| resynthesis, windows up to 16 ops / 14 inputs, 25 min (7x7) and 10 min (5x5) (OP-02) | 86 | 250 |
| **`resynth2.py`: ODC-weighted windows, plateau moves, restarts (OP-02)** | 86 | **240** |
| multi-start: 6 random tableau starts x 240 s `resynth2.py` (`search/multistart2.sh`) | 86-88 | |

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

## 3.1 OP-02 (2026-12-09): optimality and lower bounds of the selection kernels

Open problem OP-02 asked whether the selection kernels can shrink and how far they are from
optimal. Summary (min/max ops = AND/OR gates on 0-1 inputs):

| kernel | before | now | proven lower bound | evidence |
|---|---:|---:|---:|---|
| sel3x3 | 12 | 12 | **12 (exact)** | `exact/certs/SEL3x3_lb12.cert` = restriction lemma + DRAT refutations |
| sort3 (min, median and max together) | 6 | 6 | **6 (exact)** | `exact/certs/SORT3_lb6.cert` |
| sel5x5 | 86 | 86 | 30 | restriction lemma + `MAJ5_lb10.cert` |
| sel7x7 | 250 | 240 | 54 | restriction lemma + `MAJ5_lb10.cert` |

### The restriction lemma

If rho fixes m inputs of f (here: bottom entries of some columns to -inf, top entries to
+inf, so the rest are again sorted columns), every fixed input is essential and f|rho is not
constant, then L(f) >= L(f|rho) + m. Proof (also in `exact/sel_reduction.py`): in a minimum
circuit for f, call a node constant if it is a fixed input or a gate that the constants make
constant, and a gate a copy if one operand is constant and the gate equals the other one.
Removing the constant and copy gates D leaves a circuit for f|rho. Each constant node is read
at least once (fixed inputs are essential; a minimum circuit has no unread gate but the
output, and the output is not constant), and every reader of a constant node is in D. A copy
gate reads one constant node and a constant gate at most two, so m + |D_const| <=
2 |D_const| + |D_copy|, i.e. |D| >= m.

### sel3x3 needs 12 ops

Direct exact synthesis on the 9 sorted-column inputs (24 care rows: the admissible vectors of
weight 4 and 5) gets slow fast even with the new rules: h = 8 0.3 s, h = 9 10.8 s, h = 10 not
finished in 100 s, h = 11 not finished within 6 minutes with the DRAT proof growing by about
100 MB a minute. The lemma avoids it: with a0 = -inf and b2 = +inf (two essential inputs in different
columns), sel3x3 restricts to the median of 7 values in sorted columns of heights 2, 2, 3, so
L(sel3x3) >= L(that) + 2. For the 7-input problem every h <= 9 is refuted with DRAT (h = 9:
57 s solve, 95 s drat-trim check; `SEL3x3_lb12.cert`), so L(sel3x3) >= 12, which the classic
kernel meets. The restricted problem is not "too easy": with a0 = -inf and a2 = +inf instead
(both in column A) the median of 7 on columns 1, 3, 3 has an 8-op program, and that restriction
only gives L(sel3x3) >= 10.

`make verify-full` re-runs `sel_reduction.py` (the lemma's side conditions: both inputs
essential, the restricted set and function by enumeration, f|rho not constant) and re-proves
the 9 refutations, comparing CNF hashes with the certificate.

### The 3x3 filter: 18 ops per pixel is optimal in the sorted-column model

Model S: each image column is sorted once by a program P (shared by the three windows that
contain it) and each output pixel runs a program Q on its three sorted columns; cost per pixel
|P| + |Q|. P must output min, median and max of 3, which needs 6 ops (`SORT3_lb6.cert`,
`maj_cnf.py 3 h --ranks 0,1,2`, h <= 5 refuted), and Q needs 12, so 6 + 12 = 18 is optimal in
model S. Model G, where P may compute any set of monotone functions of a column and Q may read
the raw pixels as well, is open: it contains P = nothing, i.e. "the median of 9 needs 18 ops",
and the median of 7 is itself unsettled (OP-01). Reusing work between neighbouring output
pixels beyond the column sorts (horizontal sharing) is outside both models; see the patent
note in `crates/medianet/README.md`.

### Lower bounds for sel5x5 and sel7x7

`sel_reduction.py 5 2:2,2:2,2:2,2:2,2:2 10`: fix the two lowest entries of every column to
-inf and the two highest to +inf (20 essential inputs); what is left is the median of the 5
middle entries with no order between them, MAJ_5, which needs 10 (`MAJ5_lb10.cert`). So
sel5x5 >= 30. For 7x7, `sel_reduction.py 7 0:7,7:0,3:3,3:3,3:3,3:3,3:3 10` fixes one column to
+inf, one to -inf and three at each end of the other five (44 inputs), again leaving MAJ_5:
sel7x7 >= 54. The bound is 25 + s or 49 + s, s = L - n of the restricted problem; s = 5 for
MAJ_5 is the largest found. Other restricted problems tried (kissat, 120 s per h): T(5,2) 10
(s = 5), T(4,2) 7 (s = 3), columns 2,1,1,1,1 with threshold 3 or 4 >= 10 (s >= 4), T(6,3)
>= 11 (s >= 5). A restricted problem with s = 6 would need a refutation near h = 12 on 7 or
more inputs, where these encodings stop finishing.

These bounds are far below the kernels (86, 240): the method charges one op per fixed
input, while the kernels spend about 3.4 (5x5) and 4.9 (7x7) ops per input.

### Search for smaller sel5x5 / sel7x7 (OP-02)

All runs on this 4 vCPU machine, logs in `search/logs/op02/` (seed, windows tried, plateau
moves, time). Every kept program was re-verified by `medianet verify` on all admissible
vectors (6^5 = 7,776 and 8^7 = 2,097,152).

| run | start | windows / plateau | time | windows tried | result |
|---|---|---|---:|---:|---|
| `resynth.py`, seed 101 (baseline, larger windows) | sel7x7 250 | <= 16 ops, <= 14 in / none | 25 min | 3,628 | 250 |
| same | sel5x5 86 | same | 10 min | 1,457 | 86 |
| `resynth2.py` seed 1 | sel7x7 250 | <= 18 / p = 0.3 | 40 min | 4,243 | **246** (248 at 632 s) |
| `resynth2.py` seed 2 | sel7x7 250 | <= 12 / p = 0.5 | 40 min | 3,218 | **244** (at 1,527 s) |
| `resynth2.py` seed 3 | 248 (seed 1) | <= 18 / p = 0.4 | 30 min | 2,910 | 248 |
| `resynth2.py` seed 21 | 244 (seed 2) | <= 18 / p = 0.4 | 50 min | 4,158 | **240** (at 832 s) |
| `resynth2.py` seed 22 | 244 | <= 12 / p = 0.6 | 35 min | 2,531 | 244 |
| `resynth2.py` seed 23 | 246 (seed 1) | <= 14 / p = 0.5 | 35 min | 2,951 | 242 |
| `resynth2.py` seeds 41, 42 | 240 | <= 18, <= 14 / p = 0.5, 0.4 | 15 min each | 1,122 / 1,378 | 240 |
| `resynth2.py` seed 1 | sel5x5 86 | <= 18 / p = 0.5 | 20 min | 3,551 | 86 |
| `resynth2.py` seed 31 | sel5x5 86 | <= 24 ops, <= 20 in / p = 0.8 | 45 min | 4,656 | 86 |
| `multistart2.sh` seeds 101-106 | random tableau starts 98-104 | <= 18 / p = 0.4 | 4 min each | 723-1,243 | 86, 86, 86, 88, 88, 86 |

What changed for 7x7 is the plateau move: when no smaller replacement exists, the window is
re-synthesised at its own size with random solver phases and kept if the whole program still
verifies. Every 7x7 gain came after a few hundred such moves (the earlier search had stalled
at 250 for 23 minutes and 4,700 windows, and again for 25 minutes with windows up to 16 ops).
The stop rule of OP-02 (four hours without a gain on both kernels) did not trigger: 7x7 last
improved at 13:42 UTC, and the runs were stopped at 14:21 after 40 minutes at 240 on three
seeds. 5x5 never moved from 86 in about 100 CPU-minutes across 9 runs, from the shipped kernel
and from 6 random starts; 86 looks like a robust local optimum of this neighbourhood, still
not a lower bound.

Throughput. The first 240-op build lost 4.5% on AVX2 `f32` (all 7 rounds below 1.0): the
splices had raised the program's register pressure (up to 51 values live at once, mean 33,
inputs counted from first to last use; the 250-op kernel: 50, mean 25.5), and `build.rs`
emits the ops in file order. `tools/reorder.py` (greedy list scheduling) brought it to 30
(mean 20.4). The shipped 240-op kernel against the 250-op one, `bench/ab_kernels.py`, one
process, 2048x2048, 7 rounds, median per-round ratio (best Mpix/s A -> B):

| case | AVX-512 | AVX2 |
|---|---:|---:|
| 7x7 u8  | 1.036 (815 -> 851) | 1.052 (766 -> 794) |
| 7x7 u16 | 1.037 (393 -> 408) | 1.034 (382 -> 393) |
| 7x7 f32 | 1.007 (246 -> 240) | 1.012 (161 -> 163) |

Against OpenCV 5.1 (`bench/interleaved.py --rounds 7 --cases 7u8`, 4096x4096): 30.8 vs 813
(AVX-512, median round 26.75x) and 759 (AVX2, 25.03x).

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
