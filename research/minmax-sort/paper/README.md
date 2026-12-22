# Paper: Sorting five values takes eighteen min/max instructions

`minmax-sort5.tex` writes up OP-14 for a reader outside this repository: the reduction from
min/max programs to monotone circuits, the properties of minimal circuits and the pruning rules
of `fsearch/msearch3` with their proofs, the results for n = 3, 4, 5 with the evidence behind
each, and what the Lean library `lean/Minmax` verifies.

```sh
cd research/minmax-sort/paper && latexmk -pdf minmax-sort5.tex
```

`numbers.tex` holds the figures of the 17-gate run (prefixes refuted, nodes, CPU hours). Until
every one of the 442 prefix orbits is refuted the PDF carries a red DRAFT banner and the open
figures print as red question marks; they are filled in from the merged logs when the run ends.
