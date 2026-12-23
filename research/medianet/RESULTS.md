# medianet results

Machine: 4 vCPU Intel Xeon 2.3 GHz (AVX-512BW), 15 GB, rustc 1.97, kissat 4.0.4,
CaDiCaL 3.1.0, drat-trim (commit 2e3b2dc). Date: 2026-12-08.

## 1. Literature gate (candidates/CANDIDATES.md 2.3 "착수 전 문헌 게이트")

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
  2018, 2022) work in the full binary basis; Sergeev's monotone result is for THR2.
  Knuth (TAOCP 4A, 2011, 7.1.2, Figs. 9 and 10) has the least number of two-input gates of any
  kind for the symmetric functions of 4 and 5 variables: 7 for THR_2^4 and THR_3^4 and 10 for
  THR_4^5 (dual: THR_2^5), lower bounds for AND/OR circuits that such circuits reach; for MAJ_5
  it has 9, which AND/OR circuits do not reach. For AND/OR gates, B. Seidler lists a program for
  every monotone function of up to 5 variables
  ([catalogs, 2022](https://sites.math.rutgers.edu/~bas312/Research/slp/slp.html); dissertation,
  Rutgers 2023, section 2.3 and Table 2.5), found by search and presented as minimal: 4 for
  MAJ_3 and 7 for THR_2^4 and THR_3^4 agree with section 2.1, but 13 for MAJ_5 and 11 for THR_2^5
  and THR_4^5 are too large; 10 is exact for all three. No published exact AND/OR size for MAJ_7
  or for THR_k^6, 1 < k < 6, was found (searched December 2026).
- **Separable median filters**: Smith (Xilinx Xcell 23, 1996) column sharing for FPGA;
  Adams, *Fast Median Filters using Separable Sorting Networks* (SIGGRAPH 2021), patented
  as US 11,756,175 B2 (Adobe, active); Sugy (SIGGRAPH 2025) hierarchical tiling on GPU.
  medianet uses only the 1996-style column sharing.

## 2. Exact min/max complexity of the median (= monotone circuit size of MAJ_n)

| n | upper bound | lower bound | status | evidence |
|---:|---:|---:|---|---|
| 3 | 4 | 4 | **exact** | `exact/certs/MAJ3_lb4.cert`: h = 1..3 UNSAT, DRAT VERIFIED |
| 5 | 10 | 10 | **exact** | `exact/certs/MAJ5_lb10.cert`: h = 1..9 UNSAT, DRAT VERIFIED (h = 9: 5.6 s solve, 5.9 s check, 7.6 MB proof); 10-op program `crates/medianet/kernels/median5_exact.mm` |
| 7 | 20 | **19** | open (19..20) | `exact/certs/THR4_7.cert`: h = 1..17 UNSAT, DRAT VERIFIED (h = 17: 1.2 s solve); h = 18 UNSAT by cube-and-conquer, `exact/certs/THR4_7_g18_r2s_d3.cert` (2,657 sub-problems, every proof checked); upper bound: Dobbelaere 13-CE network, cost 20 |

**MAJ_7 >= 19 (2026-12-09, OP-01).** No min/max program with 18 or fewer operations returns the
median of 7. The 18-gate case was split into 2,657 sub-problems (2,546 cubes and 111 cover
CNFs), each refuted with a checked proof; 14.7 CPU-hours on 4 cores (section 2.3).
Whether 19 operations suffice is open; the best known program has 20.
Write-up with the proofs of the encoder's lemmas: `paper/median7.tex` (`paper/README.md`).

**MAJ_7 >= 18 (2026-12-09, OP-01).** No min/max program with 17 or fewer operations returns the
median of 7 (first step, `MAJ7_lb17.cert`, used s(3,6) >= 14; the second uses s(3,6) = 15). The plain encoding did not get there: kissat ran "exactly 17/18/19 gates" for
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

The MAJ_7 records use s(3,6) = s(4,6) for one fixed input and s(k,5) = 10 for two. s(3,6) = 15
is the expensive part: 13 gates refuted by 185 cubes (105 s of solving), 14 gates by 1,608 CNFs
(280 cubes, 44 of them re-split after 120 s into 1,283 sub-cubes, plus covers; 4.5 h of solving
on 3 cores, every proof checked by drat-trim; the hardest region is the comparator prefix
AND(0,1), OR(0,1), AND/OR(2,3)). With s(3,6) = 15, h = 17 for MAJ_7 takes 1.2 s.

Still open: h = 19 for MAJ_7 (the median of 7 in 19 ops). See 2.3.

### 2.1 Exact sizes of small threshold functions (k-th largest of n)

| n \\ k | 1 | 2 | 3 | 4 | 5 |
|---:|---:|---:|---:|---:|---:|
| 3 | 2 | **4**† | 2 | | |
| 4 | 3 | **7**† | **7**† | 3 | |
| 5 | 4 | **10**† | **10** | **10**† | 4 |
| 6 | 5 | 12..13 | **15** | **15** | 12..13 |
| 7 | 6 | | | 19..20 | |

Bold: exact (DRAT-checked refutations of every smaller h plus a circuit checked on all 2^n
inputs, `exact/circuits/`). †: known before (Knuth, Seidler; section 1), proved again here. New are
s(3,5) = 10, where Seidler's catalog has 13, and s(3,6) = s(4,6) = 15. Asymptotics are known
(Sergeev, Diskretnaya Matematika 32(1), 2020: 2n + Theta(sqrt n) for k = 2, 3n + O(log n) for
k = 3). s(2,4) = 7 and s(3,4) = 7 are also refuted at 6 by `exact/naive_cnf.py`, an independent
encoder without symmetry breaking.

Encoding improvements over the phase-0 probe (MAJ_5, same machine): separate operand
selectors with operand-value auxiliaries cut clauses 47,527 -> 13,462 (g = 10); SAT time
63.8 s -> 5.8 s; UNSAT g = 9 22.7 s -> 5.3 s with first-use input ordering. MAJ_7 g = 20:
1,173,323 -> 163,548 clauses.

### 2.2 Upper-bound search for MAJ_7

`search/resynth.py` on the 20-op Dobbelaere program, windows up to 14 ops (14 inputs), 30 min,
590 windows: no smaller program (it also accepts equal-size moves, so it walked the plateau).

### 2.3 MAJ_7 with 18 gates: refuted; 19 gates open

`cube_prove.py 7 18 -k 4 --restrict table7_s15.txt --rdepth 2 --structural --depth 3 --split 120`
cubes on the operands and types of the first three gates (95 cubes that survive unit
propagation). A cube not refuted within 120 s is replaced by its extensions on the next gate plus a
cover CNF (the cube AND none of its extensions), which must also be UNSAT.

| level | cubes | refuted directly | re-split |
|---:|---:|---:|---:|
| 0 (gates 1-3) | 95 | 68 | 27 |
| 1 (gate 4) | 668 | 609 | 59 |
| 2 (gate 5) | 1,400 | 1,377 | 23 |
| 3 (gate 6) | 481 | 480 | 1 |
| 4 (gate 7) | 12 | 12 | 0 |

2,546 cube leaves + 111 covers = 2,657 UNSAT CNFs, all proofs checked: the first 121 with kissat
--unsat + drat-trim, the rest with CaDiCaL --lrat + lrat-check after switching mid-run
(`--resume`), because drat-trim took 1-3x the solve time and lrat-check about 0.1x
(cube c17.8: 35 s solve + 67 s drat-trim vs 34 s solve + 2.6 s lrat-check). Median cube leaf
4.4 s (3.6 s over all 2,657 CNFs), slowest leaf 120 s (c68.6). CPU: 12.7 h solving (3.7 h of it
on the 110 attempts that hit the 120 s limit) + 2.0 h checking; about 5 h wall on 4 cores. The
hard region is again the comparator prefix: c0 (AND(0,1), OR(0,1), ...) alone needed 18 re-splits
down to level 4.
`THR4_7.cert` chains h = 1..17 (monolithic, DRAT) with this record; `check_certs.py` regenerates
all 2,767 CNFs (with the 110 timed-out ones) from the committed encoder, compares hashes (25 s) and
fails if a cube, a cover or a step h < 19 has no refutation.

**h = 19** (would decide 19 vs 20) is out of reach for this encoding on 4 cores. Same encoding
and cubing, 146 top-level cubes (base CNF sha256 `b7feca3a39d04bab`); a random sample of 8
(`cube_prove.py 7 19 -k 4 --restrict table7_s15.txt --rdepth 2 --structural --depth 3 --sample 8
--timeout 600 --lrat`, seed 1): c9 refuted in 143 s, c49, c57, c77, c111, c118, c125 and c139 not
finished after 600 s each. At h = 18, 68 of the 95 top-level cubes finished within 120 s and the
median leaf took 4.4 s, so h = 19 looks at least two orders of magnitude harder (the
restriction counts lose one unit of slack: 19 - 15 = 4 gates may vanish under one fixed input
instead of 3). Next ideas: a lemma that removes the comparator-prefix cubes (c0-c2, the
hardest region at both h = 17 and 18) up front, a gate-elimination lemma for the output gate,
or a cluster budget (by the sample, well over 1,000 CPU-hours for this encoding).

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
| sel7x7 | 250 | 240 | 61 | restriction lemma + `THR4_7.cert` (MAJ_7 >= 19, OP-01) |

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
sel7x7 >= 54. With OP-01's MAJ_7 >= 19 (`THR4_7.cert`) this improves:
`sel_reduction.py 7 3:3,3:3,3:3,3:3,3:3,3:3,3:3 19` fixes three entries at each end of every
column (42 inputs) and leaves the median of the 7 middle entries, MAJ_7, so sel7x7 >= 61
(59 with the earlier MAJ_7 >= 17). The
bound is 25 + s or 49 + s, s = L - n of the restricted problem; s = 5 for MAJ_5 is the largest
found for 5x5 and s = 12 for MAJ_7 for 7x7 (5x5 has only 5 columns, so no restriction leaves
7 unordered inputs). Other restricted problems tried (kissat, 120 s per h): T(5,2) 10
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
process, 2048x2048, 7 rounds, median per-round ratio (best Mpix/s A -> B), on the code
after the OP-03 merge (a run before it gave 1.036 / 1.052, 1.037 / 1.034, 1.007 / 1.012):

| case | AVX-512 | AVX2 |
|---|---:|---:|
| 7x7 u8  | 1.026 (817 -> 839) | 1.058 (765 -> 809) |
| 7x7 u16 | 1.031 (397 -> 405) | 1.029 (373 -> 384) |
| 7x7 f32 | 1.028 (238 -> 241) | 1.016 (163 -> 169) |

Against OpenCV 5.1 (`bench/interleaved.py --rounds 7 --cases 7u8`, 4096x4096, before the
OP-03 merge, OpenCV on its AVX-512 path): 30.8 vs 813 (medianet AVX-512, median round
26.75x) and 759 (medianet AVX2, 25.03x).

## 3.2 OP-08 (2026-12-09): direct kernels below the compare-exchange cost

Open problem OP-08 asked whether a min/max program with free fan-out (a value may be read by
any number of later ops) computes the median of 9 in fewer than 30 ops, or the median of 25
in fewer than 146: the live costs of the best compare-exchange (CE) networks on Dobbelaere's
list, the 146-op one being OpenCV's 5x5 network. Either would also be a new upper bound on the
monotone circuit size of MAJ_9 or MAJ_25. Literature check (2026-12-09): the Brno CGP and
approximate-median papers (Sekanina 2004; Vasicek et al.; AxMED, arXiv 2502.18174) use the 19-
and 99-element compare-swap networks as their exact references and report no smaller exact
median circuit.

**Result: no smaller program, for either kernel; the shipped kernels are unchanged.** Along the
way: the window search is shown to reach only small windows, the last 10 ops of OpenCV's
5x5 network are proved optimal for the values they read, and median9 programs that begin by
sorting disjoint groups are proved to need 30 ops for 9 group shapes (8 new ones and OP-02's
3,3,3); the 2 finer shapes tried (4,3,2 and 2,2,2,2,1) are open.

### Searches (all on this 4 vCPU VM, usually 4-7 jobs at once; logs in `search/logs/op08/`)

| run | start | neighbourhood | time | moves | result |
|---|---|---|---:|---:|---|
| `resynth2.py` seed 11 | median9 30 (Dobbelaere) | windows <= 18 ops / 16 in, plateau p = 0.4 | 60 min | 1,002 windows, 351 plateau | 30 |
| `resynth2.py` seed 12 | median9 30 (sort3 x 3 + sel3x3) | same | 60 min | 1,244 windows, 431 plateau | 30 |
| `multistart9.sh` | all 388 distinct 30-op CE networks from `selhunt.cpp` seeds 1-400 | `resynth3.py` 30 s each, windows <= 12 / 12 in, p = 0.3 | 2 h (2-3 workers) | about 7,100 windows, 1,930 plateau | 30 on every start |
| `resynth3.py` seed 1 | median25 146 | windows <= 14 ops / 14 in / 4 out, p = 0.3 | 72 min | 1,983 windows, 579 plateau | 146 |
| `resynth3.py` seed 2 | median25 146 | same | 48 min | 1,337 windows, 368 plateau | 146 |
| `resynth3.py` seed 4 | median25 146 | <= 14 ops / 16 in / 8 out | 22 min | 66 windows (SAT-bound) | 146 |
| `resynth3.py` seed 5 | median25 146 | <= 12 ops, p = 0.5, annealing T = 1 | 42 min | 1,298 windows, 538 moves, up to 149 and back | 146 |
| `resynth3.py` seed 6 | median25 146 | <= 10 ops, p = 0.5, global resubstitution 40% | 60 min | 3,083 windows, 1,480 plateau; 3,397 resubstitution steps, 1,682 taken (all plateau) | 146 |
| `resynth3.py` seed 3 | median25 176 (sort5 x 5 + sel5x5) | <= 12 ops, p = 0.3 | 16 min | 1,525 windows, 432 plateau | 176 |

`resynth3.py` is `resynth2.py` on a bit-parallel C++ backend (`search/carebits.cpp`): median25's
10,400,600 care vectors (weights 12 and 13) are evaluated in 0.11 s and one window's patterns and
observability don't-cares take 0.02-0.07 s, so the cost per window is the SAT call, as for the
small kernels. The same tool reproduces OP-02's sel5x5 run (98 -> 86 in 81 s).

**Global resubstitution.** For every op v, `cb_resub` lists the values u (and pairs AND/OR(u, w))
outside v's fan-out cone that agree with v on every care vector where v is observable. On
OpenCV's network each of the 146 ops has exactly one candidate, its own definition: no op equals
any other value, or the AND/OR of any two other values, where it matters. The run above mixed
these moves with window moves (plateau walks create other candidates) without a gain.

### How far the window search reaches

A suffix of the SSA order is a convex window with a single output, so its specification is just
the patterns its cut values take on the care set. `search/suffix_probe.py` / `suffix_cert.sh`,
on median25:

| suffix | cut values | patterns | what the suffix computes | fewer ops? |
|---:|---:|---:|---|---|
| last 8 ops | 7 | 14 | | no: g = 1..7 refuted (CaDiCaL, 1.3 s) |
| last 10 ops | 7 | 18 | MAJ_7 under 5 order relations | **no: g = 1..9 refuted, DRAT checked** (g = 9: kissat 286 s, drat-trim 405 s, 234 MB proof) |
| last 14 ops | 7 | 40 | MAJ_7 under 1 order relation (40 of the 50 rows it allows) | open: g = 13 not decided by kissat in 30 min |

`make -C crates/medianet suffix-cert` re-proves the 10-op line (about 12 minutes); the record is
`search/logs/op08/suffix_L10_cert.log`. The encoding (`search/synth2.py`) adds rules every
minimum circuit satisfies: no dead gate, and no gate equal to another node or constant on every
pattern. CaDiCaL (through pysat) did not decide the 9-gate question within 3 M conflicts, with
the rules (423 s) or without them (`resynth.synth`, 317 s); kissat refuted it in 286 s. So a
10-op window with 7 inputs is a five-minute SAT question, while `resynth*.py` gives each call
200,000 conflicts: in the random-window runs above, windows of about 9 ops or more mostly end in
"budget", not "no". The neighbourhood actually searched is windows of up to about 8 ops plus
plateau moves.

**Calibration.** From a 32-op median9 (the median output of a 25-CE sorting network, dead ops
removed), neither window resynthesis (150 s, 46 windows) nor CGP with neutral drift
(`search/cgp.cpp`: 38 M evaluations, 1.16 M accepted neutral moves in 20 s) reached 31, while
`selhunt.cpp`'s randomized CE search finds a 30-op median9 network in milliseconds (388 distinct
ones from 400 seeds). The CE optima sit deep in local optima of these free-fan-out
neighbourhoods, so "no gain" above is weak evidence that 30 and 146 are optimal. The proven
lower bound for median9 is 21 (fix one input to -inf and one to +inf: MAJ_9 >= MAJ_7 + 2,
restriction lemma of 3.1 on `THR4_7.cert`, MAJ_7 >= 19; it was 20 with `MAJ7_lb18.cert`).

### Exact synthesis for median9

* **29 gates, whole problem.** `maj_cnf.py 9 29 --structural --restrict certs/table9_op08.txt
  --rdepth 1` (236,118 variables, 1,267,465 clauses, sha256 `ce5c9fbf94400b33`): kissat 4.0.4,
  no answer in 2.5 hours (9,000 s timeout). `table9_op08.txt` extends the proven table to
  n = 7, 8 with the restriction lemma (fix one input): s(4,7) >= 17 (`MAJ7_lb17.cert`), s(3,7) = s(5,7) >= 15, s(2,7) = s(6,7)
  >= 13, s(4,8) = s(5,8) >= 18, s(3,8) = s(6,8) >= 16, s(2,8) = s(7,8) >= 14. (OP-01's
  `MAJ7_lb18.cert` landed during the run; the table keeps the bound the run used.)
* **Counterexample-guided synthesis** (`exact/cegis.py`, incremental CaDiCaL, rows added on
  demand): MAJ_5 g = 10 found and g = 9 refuted in 3 s from 19 of the 20 rows, but MAJ_7 g = 20
  (satisfiable: Dobbelaere's network) was not found in 10 minutes, so it was not run on MAJ_9.
* **Programs that start by sorting disjoint groups.** Sort the 9 inputs in groups (sizes
  lambda) with optimal sorting networks (2 x CE ops: 2, 6, 10, 18, 24 for sizes 2..6; for sizes
  <= 5 no min/max program sorts with fewer, `SORT3_lb6.cert`,
  `research/minmax-sort/certs/SORT4_lb10.cert` and, for 5, the search of OP-14,
  `research/minmax-sort/README.md`), then compute the median from the sorted values
  only. The rest is a selection problem on sorted
  columns, `maj_cnf.py --heights lambda`, and a 29-op median9 of this shape needs a rest of at
  most 29 - prefix ops. Refuting every h up to that (`prove_lower_bound.sh` with
  `ENC_ARGS="--heights ..."`, DRAT, drat-trim):

  | groups | prefix | rest needs | evidence |
  |---|---:|---:|---|
  | 3,3,3 | 18 | >= 12 | `SEL3x3_lb12.cert` (OP-02, model S) |
  | 4,4,1 | 20 | >= 10 | `GRP_4_4_1_lb10.cert` (h = 9: 8.9 s) |
  | 5,2,1,1 | 20 | >= 10 | `GRP_5_2_1_1_lb10.cert` |
  | 5,2,2 | 22 | >= 8 | `GRP_5_2_2_lb8.cert` |
  | 5,3,1 | 24 | >= 6 | `GRP_5_3_1_lb6.cert` |
  | 6,1,1,1 | 24 | >= 6 | `GRP_6_1_1_1_lb6.cert` |
  | 6,2,1 | 26 | >= 4 | `GRP_6_2_1_lb4.cert` |
  | 5,4 | 28 | >= 2 | `GRP_5_4_lb2.cert` |
  | 4,3,2 | 18 | ? (needs >= 12) | h = 11 not decided: kissat 15 min, then 50 min; then 49 min each with `--sat --seed=1` and `--sat --seed=2` and 41 min with `--unsat` (a planned 90 min `--sat`/`--unsat` pair was cut after 12 min by a container restart) |
  | 5,1,1,1,1 | 18 | >= 12 | `GRP_5_1_1_1_1_lb12.cert` (h = 11: kissat 981 s, drat-trim 1,586 s) |
  | 2,2,2,2,1 (Dobbelaere's first layer) | 8 | ? (needs >= 22) | kissat found neither 22 (satisfiable: the network's own rest) nor 21 in 42 min each |

  So no median9 program of these shapes has fewer than 30 ops (groups of 5 and 6 sorted by networks;
  for 5 that is optimal, M(5) = 18 (OP-14); a free-fan-out sort6 below 24 ops would weaken the
  rows with a group of 6 by the difference). The
  records are in `exact/certs/MANIFEST.txt`, re-checked by `make verify-full`. The finer shapes,
  where a 29-op program is most plausible, are where SAT stops: rest budgets of 11 (4,3,2) and
  21 (2,2,2,2,1) gates on 9 inputs.

### Next instances

1. `--heights 4,3,2` with h = 11, and the finer shapes 3,3,2,1 / 4,2,2,1 (h <= 15),
   3,2,2,2 (h <= 17), 2,2,2,2,1 (h <= 21), by cube-and-conquer (`exact/cube_prove.py`).
2. MAJ_9 with 29 gates by cubes on the first 2-3 gates, satisfiable side first (one satisfiable
   cube is enough).
3. The 14-op tail of median25 (7 cut values, 40 patterns) with exactly 13 gates.
4. Window synthesis that decides 9-14 op windows (cube splitting, selection-specific rules);
   until then the random-window runs do not search that neighbourhood.

## 4. Filter throughput

See `crates/medianet/README.md` for the tables. Summary (2026-12-09, GAPS.md G7 and
open-problems OP-03), one thread, 4096x4096, `bench/interleaved.py --rounds 7`, median of
per-round ratios. OpenCV 5.1.0 dispatches `medianBlur` to AVX-512 on this CPU (4.3), so the
AVX-512 column is against OpenCV's default build and the AVX2 column against the same
OpenCV with `OPENCV_CPU_DISABLE=AVX512-SKX,AVX512-CLX`. AVX-512 / AVX2: 3x3 u8 1.70 / 3.07,
3x3 u16 1.26 / 1.52, 3x3 f32 1.13 / 1.38, 5x5 u8 2.00 / 2.28, 5x5 u16 1.90 / 1.78, 5x5 f32
1.50 / 1.90, 7x7 u8 27.0 / 24.7 (OpenCV falls back to a histogram filter). Against OpenCV's
default (AVX-512) build the medianet AVX2 path is also ahead in every cell; the smallest
margin is 5x5 f32 at 1.19. Outputs byte-identical to OpenCV for u8 (3, 5, 7) and u16 (3, 5).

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

The 5x5 gap this section used to list (f32 on AVX2 at 0.90x) is closed in 4.3; the 5x5 rows
on x86 no longer use the block code below.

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

### 4.3 5x5 on x86: an L1 strip instead of registers (OP-03)

The last cell behind OpenCV was 5x5 f32 on AVX2: 0.90x at 4096x4096 (0.93 / 0.90 / 0.85 at
640x480 / 1920x1080 / 4096x4096 when re-measured at the start of this work).

**OpenCV runs AVX-512 here.** OpenCV 5.1.0 (`opencv-python-headless` 5.1.0.95, dispatch list
`AVX2 AVX512_SKX ...`) has a 5x5 f32 loop for each ISA. Disassembled from `cv2.abi3.so`: the
AVX2 loop is 270 instructions per 8 pixels (25 unaligned loads, 202 `vminps`/`vmaxps`, about
18 spills); the AVX-512 loop is 240 instructions per 16 pixels (202 min/max on zmm, no
spills), and that is the one that runs. `cv2.getCPUFeaturesLine()` marks AVX512-SKX as
dispatched, and disabling it changes the speed (2048x2048 f32, best of 12: 5x5 431 -> 270
Mpix/s, 3x3 2,219 -> 1,821). The README's earlier "OpenCV has no AVX-512 code for
medianBlur (same speed with either disabled)" came from `OPENCV_CPU_DISABLE=AVX512_SKX`,
which OpenCV ignores with "unknown CPU feature"; the names are `AVX512-SKX,AVX512-CLX`. So
the 0.90x cell compared medianet's AVX2 code with OpenCV's AVX-512 code. AVX2 against AVX2,
the old code was already ahead: 1.69 / 1.66 / 1.55 (main at 7dbae0e, 7 rounds, 13:18 UTC).
`interleaved.py` now prints OpenCV's feature line, and the README table has both
comparisons. The goal below was kept as stated, against OpenCV's fastest path.

**Where the old AVX2 loop spent its time.** No `perf` on this VM (Firecracker guest kernel,
no linux-tools), so: microbenchmarks (`vminps`/`vmaxps` ymm 2.0 per cycle on two ports,
latency 4; `vpalignr` 1 per cycle; clock about 3.8 GHz from an `imul` chain; zmm min/max
1.5 per cycle) and instruction counts from `objdump` of the bench shim, per vector of 8
f32 pixels:

| loop | instructions | min/max | loads | stores | spills | other |
|---|---:|---:|---:|---:|---:|---|
| old block path, column sorts | ~70 | 18 | 5 + 5 reloads | 5 + 5 stack copies | 0 | bounds checks, row pointers reloaded from the stack |
| old block path, selection | 189 | 86 | 25 | 1 | 1 | ~50 scalar (bounds checks, pointer reloads) |
| register rows (shifts) | 215 | 104 | 5 + 34 reloads | 1 + 34 spills | 34 | 15 `vpalignr`, 5 `vperm2f128`, 5 `vpermpd` + 5 `vblendps` |
| **L1 strip, column sorts** | 40 | 18 | 5 | 5 | 0 | 6 scalar |
| **L1 strip, selection** | 121 | 86 | 26 (most folded into min/max) | 1 | 0 | 9 scalar |

The 104 min/max of a vector take 52 cycles on two ports, so that is the floor. The old path
ran at about 76 cycles per vector (400 Mpix/s), the 1 KiB strip at about 55 (555 Mpix/s at
640x480 in the A/B run), within 6% of the floor. Scalar ALU work competes for the same two ports, which is why
deleting bounds checks and stack copies mattered as much as the spills.

**Attempts (A/B, AVX2 f32, ratio to OpenCV's default build, median of 5 rounds).** Variants
were switched in one process by an environment variable at commits c6e3b20 and 25d1565 of
the `claude/medianet-5x5-f32-avx2` branch and timed by `bench/ab_variants.py` (OpenCV, then
each variant, every round); the switch is gone from the merged code. Rows from different
runs differ by the VM's drift.

| variant | 640x480 | 1920x1080 | 4096x4096 |
|---|---:|---:|---:|
| old block path | 0.93 | 0.90 | 0.85 |
| registers + shifts (3x3 recipe), PREFETCHT0 row y+3 at x | 1.03 | 0.95-0.98 | 0.91-0.92 |
| registers + shifts, no prefetch | 1.12-1.14 | 1.04-1.05 | 0.98-0.99 |
| same, PREFETCHT0 of row y+2 1 KiB ahead / PREFETCHT1 row y+2 2 KiB ahead | 1.01 / 1.01 | | 0.91 / 0.87 |
| same, PREFETCHT1 of row y+3 at x | 1.02 | | 0.93 |
| L1 strip, 512 B | 1.30 | 1.24 | 1.13 |
| L1 strip, 1 KiB (chosen) | 1.30 | 1.24 | 1.15 |
| L1 strip, 2 KiB | 1.27 | 1.22 | 1.07 |
| L1 strip, 4 KiB | 1.21 | 1.20 | 1.04 |
| L1 strip, 8 KiB | 1.05 | 1.06 | 1.00 |

What the table says:
- Keeping the 5x5 column sorts in registers (the 3x3 solution, brief item 2b) needs 15
  carried sorted vectors (left boundary halves, current, next) plus the selection's
  temporaries; with 16 ymm registers that is 34 spills per vector, on top of 25 shuffle
  uops. It reached 0.99 at 4096x4096. Keeping only the 13 tableau
  candidates does not help: `sel5x5` reads all 25 inputs (its first layer sorts the rank
  rows), the 13-candidate reduction happens inside it.
- Prefetching, which gave 3x3 +15-20%, costs 5x5 7-12% at every distance and level tried.
  Five 16 KiB rows of a 4096-wide f32 image are 80 KiB, more than the 48 KiB L1, so a
  row prefetched into L1 a whole output row early most likely evicts rows still in use;
  the hardware prefetchers already keep up with one new row per output row (not measured
  directly: no performance counters on this VM).
- When another variant with a 10 KiB stack array was compiled into the same function, the
  register variant's spill slots lost their 32-byte alignment (`vmovups` spills crossing
  cache lines) and it fell to 0.65-0.69. Spill-heavy code is fragile in a way the strip
  is not.
- The strip keeps the five rank rows of 1 KiB of columns in L1 and reads the shifted
  columns with unaligned loads, which x86 folds into the min/max instructions and which go
  to the three load ports, not to the two min/max ports. No shuffles, no spills. Smaller
  strips are better up to a point: the rank rows of one strip are read back while they are
  still in L1 and the stores have long retired; 512 B and 1 KiB tie, 8 KiB loses the gain.
- Rescheduling `sel5x5` to lower its register pressure (brief item 2a) was not needed: the
  strip's selection loop has no spills on AVX2, so `kernels/sel5x5.mm` is unchanged and so
  is its 0-1 proof.
- Two output rows per pass sharing the middle column sorts was not tried (Adams patent,
  README).

**Other types and AVX-512.** The same strip row is generated for all seven pixel types on
both ISAs (`row5_fn!` in `src/x86.rs`). A/B against the old block path in one process
(best of 3 rounds each, Mpix/s ratio new / old, commit 25d1565):

| ISA, image | u8 | u16 | i16 | u32 | f32 | f64 |
|---|---:|---:|---:|---:|---:|---:|
| AVX2, 1920x1080 | 1.14 | 1.20 | 1.13 | 1.20 | 1.25 | 1.24 |
| AVX2, 4096x4096 | 1.18 | 1.21 | 1.23 | 1.19 | 1.23 | 1.26 |
| AVX-512, 1920x1080 | 1.08 | 1.08 | 1.10 | 1.21 | 1.36 | 1.41 |
| AVX-512, 4096x4096 | 1.16 | 1.17 | 1.20 | 1.17 | 1.32 | 1.37 |

No cell got slower, so there is no per-type branch: `Method::Auto` 5x5 on x86 always takes
the strip rows. 7x7 still uses the block path.

**Gate runs** (`interleaved.py --cases 5f32 --rounds 7 --sizes 640x480,1920x1080,4096x4096`,
median of per-round ratios):

| session (UTC, 2026-12-09) | OpenCV build | 640x480 | 1920x1080 | 4096x4096 |
|---|---|---:|---:|---:|
| 1, 13:11 | default (AVX-512), medianet AVX2 | 1.34 | 1.26 | 1.19 |
| 1, 13:11 | default (AVX-512), medianet AVX-512 | 1.80 | 1.66 | 1.56 |
| 1, 13:16 | AVX-512 disabled, medianet AVX2 | 2.18 | 2.10 | 1.89 |
| 2, 14:08 | default (AVX-512), medianet AVX2 | 1.33 | 1.25 | 1.13 |
| 2, 14:08 | default (AVX-512), medianet AVX-512 | 1.81 | 1.64 | 1.43 |
| 2, 14:09 | AVX-512 disabled, medianet AVX2 | 2.16 | 2.05 | 1.86 |

Both sessions clear the gate (4096x4096 AVX2 >= 1.0, no smaller size behind). Before, at
13:18 on main 7dbae0e: 0.94 against OpenCV's default build, 1.55 against its AVX2 build.
