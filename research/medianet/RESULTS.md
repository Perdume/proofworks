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
| 7 | 20 | pending | g = 19 and g = 18 running | Dobbelaere 13-CE network, cost 20 |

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
| sel3x3 | 9 | 3 sorted columns | 12 | classic med3(max lows, med3 mids, min highs) |
| sel5x5 | 25 | 5 sorted columns | 94 | careprune (100) + SAT window resynthesis with observability don't-cares |
| sel7x7 | 49 | 7 sorted columns | 308 | careprune from the 229-CE, cost-410 network |

Per-pixel cost of the filters: 3x3 direct 30; 5x5 separable 18 + 94 = 112 (OpenCV's
direct network: 146); 7x7 separable 32 + 308 = 340 (best direct network: 410).

Selection-kernel search, 5x5 (live ops): odd-even merge tree 124, Young-tableau
pruning 120, randomized greedy (`selhunt`, 30 s) 106, careprune 100, + resynthesis 94.

## 4. Filter throughput

See `crates/medianet/README.md` for the table. Summary, one thread, AVX-512, vs OpenCV
5.1.0 `cv::medianBlur` on the same machine: 3x3 u8 0.96x, 3x3 u16 1.86x, 3x3 f32 1.38x,
5x5 u8 1.77x, 5x5 u16 1.71x, 5x5 f32 1.64x, 7x7 u8 19.9x (OpenCV falls back to a
histogram filter). Outputs byte-identical to OpenCV for u8 (3, 5, 7) and u16 (3, 5).

Code-generation findings worth keeping:
- Passing kernels as `impl Fn` fn items left them in `Fn::call` shims compiled for the
  SSE2 baseline, so the AVX-512 path ran SSE2 code (5x5 u8 510 Mpix/s). Static dispatch
  through a trait fixed it (1,330).
- Per-op lane loops rely on SLP vectorization, which gave up on the 400-op 7x7 kernel for
  f32 (scalar `vminss`, 6.8 Mpix/s). Emitting one scalar program inside a loop over lanes
  hands the whole kernel to the loop vectorizer (152 Mpix/s).
- Lane width must match the register width per ISA (16/32/64 bytes), otherwise AVX2 spills.
