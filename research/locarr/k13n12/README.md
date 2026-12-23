# k = 13, N = 12: no 12-row array (OP-13)

**Question.** Is there a binary `(1̄, 2)`-locating array with 12 rows and 13 columns? The
counting bound allows 12; Konishi et al. (2019) left it open after 12 hours of Glucose, and the
records give 13 rows for both k = 13 and k = 14.

**Answer: no.** The formula `encode_la.py 13 12 --minrow` is unsatisfiable: it splits into
1,030 cubes whose cover is proved complete, and every cube is refuted with an LRAT proof that
lrat-check verified. So the smallest size is 13 for k = 13, and also for k = 14 (deleting a
column of a 14-column array leaves a 13-column one, and `LA_13_2^14.la` has 13 rows). The
claim is line `13 12` of
[`crates/locarr/catalog/exact/claims.tsv`](../../../crates/locarr/catalog/exact/claims.tsv);
the Lean library `lean/Locarr` (pull request #448, not merged yet) derives both sizes from it:
its theorem `lanumber_13_14` takes this claim as its one hypothesis.

## What is proved

[`results.tsv`](results.tsv) has one line per solved piece; `make verify.locarr` (targets
`exact` and `cubes`) regenerates everything below, checks every hash in it and fails on an
open cube or without a verified cover proof, and `make -C crates/locarr verify-full` re-solves
the cover and the five fastest cubes and re-checks their LRAT proofs.

- **Base formulas.** `encode_la.py 13 12` (plain: 460,308 variables, 965,203 clauses,
  SHA-256 `ce0cf35bedbb872d…`) and `encode_la.py 13 12 --minrow` (465,404 variables,
  975,215 clauses, `48aeb29e151eb84a…`). The minrow formula is the plain one plus clauses,
  so a cube that is UNSAT under the plain base is UNSAT under the minrow base too; the
  record mixes both and the claim is about the minrow formula (the symmetry argument for
  each breaking rule is in the docstring of `encode_la.py` and in RESULTS.md section 5).
- **Split.** `cubes.py 13 12 DIR 3`: the first three columns of a canonical array take one of
  1,030 values (37 two-column prefixes, 6 of which have no third column). The cover formula
  (base and the negation of all 1,030 cubes) is UNSAT: CaDiCaL 1.5 s, LRAT proof 6.6 MB
  verified by lrat-check. So the formula is UNSAT if and only if every cube is.
- **Cubes.** Each line of `results.tsv` is a formula (base + the cube's unit clauses, hash in
  the last column) that CaDiCaL 3.1.0 refuted with an LRAT proof that lrat-check verified;
  the proofs (1.9 MB to 3.0 GB, 128 GB in all) were deleted after checking, their SHA-256 is
  kept. Two-column prefix 10 (`000000011111 001111100011`) was refuted whole in 26 s,
  closing its 22 three-column cubes; the other 1,008 cubes were refuted one by one (30 under
  the plain base, 978 under the minrow base).

| prefix | columns 0, 1 | cubes | refuted as | solve time per cube | CPU (solve + check) |
|---|---|---|---|---|---|
| 0 | `000000011111 000000101111` | 18 | single cubes, plain base | median 24.7 s, max 126 s | 706 s |
| 1 | `000000011111 000001100111` | 42 | single cubes, minrow and plain bases | median 133.3 s, max 1704 s | 11,642 s |
| 2 | `000000011111 000001101111` | 32 | single cubes, minrow base | median 30.6 s, max 452 s | 3,337 s |
| 3 | `000000011111 000011100011` | 44 | single cubes, minrow base | median 109.8 s, max 2527 s | 13,350 s |
| 4 | `000000011111 000011100111` | 48 | single cubes, minrow base | median 47.6 s, max 2057 s | 9,397 s |
| 5 | `000000011111 000011101111` | 38 | single cubes, minrow base | median 1.0 s, max 359 s | 1,362 s |
| 6 | `000000011111 000111100001` | 26 | single cubes, minrow base | median 90.9 s, max 1703 s | 8,266 s |
| 7 | `000000011111 000111100011` | 38 | single cubes, minrow base | median 5.2 s, max 1507 s | 9,555 s |
| 8 | `000000011111 000111100111` | 40 | single cubes, minrow base | median 0.8 s, max 149 s | 1,082 s |
| 9 | `000000011111 001111100001` | 16 | single cubes, minrow base | median 30.5 s, max 81 s | 605 s |
| 10 | `000000011111 001111100011` | 22 | the whole prefix, plain base | 26.2 s for the prefix | 27 s |
| 11 | `000000011111 011111100001` | 0 | no valid third column (cover proof) | - | - |
| 12 | `000000111111 000001001111` | 32 | single cubes, minrow base | median 36.8 s, max 417 s | 2,690 s |
| 13 | `000000111111 000001011111` | 20 | single cubes, minrow base | median 1.5 s, max 52 s | 229 s |
| 14 | `000000111111 000011000111` | 48 | single cubes, minrow base | median 32.9 s, max 2138 s | 7,097 s |
| 15 | `000000111111 000011001111` | 47 | single cubes, minrow base | median 18.0 s, max 600 s | 2,811 s |
| 16 | `000000111111 000011011111` | 32 | single cubes, minrow base | median 0.9 s, max 39 s | 208 s |
| 17 | `000000111111 000111000011` | 38 | single cubes, minrow base | median 1.4 s, max 713 s | 3,804 s |
| 18 | `000000111111 000111000111` | 46 | single cubes, minrow base | median 5.5 s, max 618 s | 3,891 s |
| 19 | `000000111111 000111001111` | 44 | single cubes, minrow base | median 1.4 s, max 76 s | 558 s |
| 20 | `000000111111 001111000001` | 16 | single cubes, minrow base | median 3.2 s, max 24 s | 123 s |
| 21 | `000000111111 001111000011` | 25 | single cubes, minrow base | median 3.6 s, max 29 s | 234 s |
| 22 | `000000111111 001111000111` | 28 | single cubes, minrow base | median 2.9 s, max 18 s | 191 s |
| 23 | `000000111111 011111000001` | 0 | no valid third column (cover proof) | - | - |
| 24 | `000000111111 011111000011` | 0 | no valid third column (cover proof) | - | - |
| 25 | `000001111111 000010001111` | 38 | single cubes, minrow base | median 0.9 s, max 228 s | 755 s |
| 26 | `000001111111 000010011111` | 32 | single cubes, minrow base | median 0.8 s, max 47 s | 195 s |
| 27 | `000001111111 000010111111` | 18 | single cubes, minrow base | median 0.7 s, max 1 s | 19 s |
| 28 | `000001111111 000110000111` | 40 | single cubes, minrow base | median 0.6 s, max 23 s | 151 s |
| 29 | `000001111111 000110001111` | 44 | single cubes, minrow base | median 0.7 s, max 20 s | 148 s |
| 30 | `000001111111 000110011111` | 38 | single cubes, minrow base | median 0.6 s, max 4 s | 47 s |
| 31 | `000001111111 001110000011` | 22 | single cubes, minrow base | median 0.8 s, max 3 s | 28 s |
| 32 | `000001111111 001110000111` | 28 | single cubes, minrow base | median 0.8 s, max 1 s | 31 s |
| 33 | `000001111111 001110001111` | 30 | single cubes, minrow base | median 0.8 s, max 2 s | 35 s |
| 34 | `000001111111 011110000001` | 0 | no valid third column (cover proof) | - | - |
| 35 | `000001111111 011110000011` | 0 | no valid third column (cover proof) | - | - |
| 36 | `000001111111 011110000111` | 0 | no valid third column (cover proof) | - | - |

## Cost

Solving and checking took 22.9 CPU hours (80,539 s of CaDiCaL, 2,034 s of lrat-check). Over the
1,008 single cubes the median solve time is 1.1 s and the maximum 2,527 s (cube 100, prefix 3,
proof 3.0 GB); 595 minrow cubes took under 10 s and 4 took over 30 minutes. lrat-check took 0.3
to 47 s per proof. The first 136 cubes ran on 2026-12-09 with up to six workers and annealing
runs sharing 4 vCPU (Xeon 2.3 GHz), so their times are inflated; the remaining 894 ran on
2026-12-18 with one cube per core on five 4-vCPU containers (Xeon 2.1 GHz), and the last cube
finished at 02:08 UTC.

## Rerun

```sh
d=/tmp/k13n12; mkdir -p $d
python3 research/locarr/cubes.py 13 12 $d 3                                 # base.cnf (plain), cover.cnf, cubes.txt
python3 research/locarr/encode_la.py 13 12 --minrow -o $d/base.cnf          # the 2x faster base
for w in 1 2 3 4; do research/locarr/run_cubes.sh $d 14400 & done          # one worker per core
python3 research/locarr/collect_cubes.py 13 12 new.tsv $d:d3:minrow        # a record of the rerun
```

`run_cubes.sh` claims cubes one at a time (a claim directory per cube), so workers can be
stopped and restarted; a cube whose worker was killed keeps its claim directory and must
be released by removing it. A satisfiable cube would be an array: the worker keeps the
solver output as `SAT_cube_<i>.out`, and `crates/locarr/tools/verify_la.py --sat 13 12`
decodes and checks it. `check_cubes.py RECORD --write-open FILE` lists the cubes a record
leaves open (none for this one).
