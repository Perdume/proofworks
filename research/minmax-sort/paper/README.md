# Paper: Sorting five values takes eighteen min/max instructions

`minmax-sort5.tex` writes up OP-14 for a reader outside this repository: the reduction from
min/max programs to monotone circuits, the properties of minimal circuits and the pruning rules
of `fsearch/msearch3` with their proofs, the results for n = 3, 4, 5 with the evidence behind
each, and what the Lean library `lean/Minmax` verifies (pull request #453, not merged yet).

```sh
cd research/minmax-sort/paper && latexmk -pdf minmax-sort5.tex
```

`numbers.tex` holds the figures of the two proofs of M(5) >= 18: the 17-gate search, taken from
`../fsearch/logs` after the last prefix orbit was refuted (2026-12-18): all 442 orbits, 130 CPU
hours for the 327 single-prefix jobs; and the LRAT split, taken from `../certs/SORT5_split.cert`
(2026-12-19): all 399 cubes, 101 CPU hours. The paper has not been peer reviewed.
