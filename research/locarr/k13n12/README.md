# k = 13, N = 12: timeout record (OP-13)

**Question.** Is there a binary `(1̄, 2)`-locating array with 12 rows and 13 columns? If
not, the smallest size for k = 13 and k = 14 is 13 (the records give 13 rows for both).
The counting bound allows 12; Konishi et al. (2019) left it open after 12 hours of Glucose.

**Status: undecided.** The 4-hour budget of the brief ran out (16:47 to 20:47 UTC,
2026-12-09, 4 vCPU). 136 of the 1,030 cubes are refuted and 894 are open; at the median minrow cube time (77 s on one core) the rest would take about 19 CPU hours (a rough guess: single cubes took from under a second to 28 minutes, and the open prefixes have not been sampled).

## What is proved

[`results.tsv`](results.tsv) has one line per solved piece; `make verify.locarr` (target
`cubes`) regenerates everything below and checks every hash in it, and
`make -C crates/locarr verify-full` re-solves the cover and the five fastest cubes and
re-checks their LRAT proofs.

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
  the proofs (3 MB to 3.0 GB) were deleted after checking, their SHA-256 is kept.
  Two-column prefix 10 (`000000011111 001111100011`) was refuted whole in 26 s, closing its
  22 three-column cubes.

| prefix | columns 0, 1 | cubes | closed | open | solve time of its closed cubes |
|---|---|---|---|---|---|
| 0 | `000000011111 000000101111` | 18 | 18 | 0 | 0..126 s (plain) |
| 1 | `000000011111 000001100111` | 42 | 42 | 0 | 0..1704 s (both bases) |
| 2 | `000000011111 000001101111` | 32 | 32 | 0 | 0..452 s (minrow) |
| 3 | `000000011111 000011100011` | 44 | 22 | 22 | 30..2527 s (minrow) |
| 4 | `000000011111 000011100111` | 48 | 0 | 48 | - |
| 5 | `000000011111 000011101111` | 38 | 0 | 38 | - |
| 6 | `000000011111 000111100001` | 26 | 0 | 26 | - |
| 7 | `000000011111 000111100011` | 38 | 0 | 38 | - |
| 8 | `000000011111 000111100111` | 40 | 0 | 40 | - |
| 9 | `000000011111 001111100001` | 16 | 0 | 16 | - |
| 10 | `000000011111 001111100011` | 22 | 22 (prefix refuted whole) | 0 | 26.2 s for the prefix |
| 11 | `000000011111 011111100001` | 0 | - | 0 | no valid third column (cover proof) |
| 12 | `000000111111 000001001111` | 32 | 0 | 32 | - |
| 13 | `000000111111 000001011111` | 20 | 0 | 20 | - |
| 14 | `000000111111 000011000111` | 48 | 0 | 48 | - |
| 15 | `000000111111 000011001111` | 47 | 0 | 47 | - |
| 16 | `000000111111 000011011111` | 32 | 0 | 32 | - |
| 17 | `000000111111 000111000011` | 38 | 0 | 38 | - |
| 18 | `000000111111 000111000111` | 46 | 0 | 46 | - |
| 19 | `000000111111 000111001111` | 44 | 0 | 44 | - |
| 20 | `000000111111 001111000001` | 16 | 0 | 16 | - |
| 21 | `000000111111 001111000011` | 25 | 0 | 25 | - |
| 22 | `000000111111 001111000111` | 28 | 0 | 28 | - |
| 23 | `000000111111 011111000001` | 0 | - | 0 | no valid third column (cover proof) |
| 24 | `000000111111 011111000011` | 0 | - | 0 | no valid third column (cover proof) |
| 25 | `000001111111 000010001111` | 38 | 0 | 38 | - |
| 26 | `000001111111 000010011111` | 32 | 0 | 32 | - |
| 27 | `000001111111 000010111111` | 18 | 0 | 18 | - |
| 28 | `000001111111 000110000111` | 40 | 0 | 40 | - |
| 29 | `000001111111 000110001111` | 44 | 0 | 44 | - |
| 30 | `000001111111 000110011111` | 38 | 0 | 38 | - |
| 31 | `000001111111 001110000011` | 22 | 0 | 22 | - |
| 32 | `000001111111 001110000111` | 28 | 0 | 28 | - |
| 33 | `000001111111 001110001111` | 30 | 0 | 30 | - |
| 34 | `000001111111 011110000001` | 0 | - | 0 | no valid third column (cover proof) |
| 35 | `000001111111 011110000011` | 0 | - | 0 | no valid third column (cover proof) |
| 36 | `000001111111 011110000111` | 0 | - | 0 | no valid third column (cover proof) |

## Cost

Solving and checking took 7.6 CPU hours. Plain-base cubes: 30, median 70 s, max 875 s; minrow-base cubes: 84, median 77 s, max 2527 s (several workers and annealing runs shared the 4 vCPU, so these are wall times under load). LRAT proofs 3 to 3024 MB, lrat-check 0.3 to 38.8 s each.

## Resume

```sh
d=/tmp/k13n12; mkdir -p $d
python3 research/locarr/encode_la.py 13 12 --minrow -o $d/base.cnf          # the 2x faster base
python3 research/locarr/check_cubes.py research/locarr/k13n12/results.tsv --write-open $d/cubes.txt
for w in 1 2 3 4; do research/locarr/run_cubes.sh $d 14400 & done          # one worker per core
python3 research/locarr/collect_cubes.py 13 12 new.tsv /tmp/d2:d2:plain ... $d:d3:minrow   # merge
```

`run_cubes.sh` claims cubes one at a time (a claim directory per cube), so workers can be
stopped and restarted; a cube whose worker was killed keeps its claim directory and must
be released by removing it. A satisfiable cube would be an array: the worker keeps the
solver output as `SAT_cube_<i>.out`, and `crates/locarr/tools/verify_la.py --sat 13 12`
decodes and checks it.
