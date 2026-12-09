# k = 13, N = 12: timeout record (OP-13)

**Question.** Is there a binary `(1̄, 2)`-locating array with 12 rows and 13 columns? If
not, the smallest size for k = 13 and k = 14 is 13 (the records give 13 rows for both).
The counting bound allows 12; Konishi et al. (2019) left it open after 12 hours of Glucose.

**Status: undecided.** The 4-hour budget of the brief ran out ({{WINDOW}} UTC,
2026-12-09, 4 vCPU). {{CLOSED}}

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
  the proofs (66 MB to 730 MB) were deleted after checking, their SHA-256 is kept.
  Two-column prefix 10 (`000000011111 001111100011`) was refuted whole in 26 s, closing its
  22 three-column cubes.

{{TABLE}}

## Cost

{{COST}}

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
