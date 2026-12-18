# Paper: Binary locating arrays with 13 and 14 factors need 13 tests

`locarr-13.tex` writes up the k = 13, N = 12 result of OP-13 for a reader outside this
repository: the definitions and monotonicity, the record arrays (Table 1 is
`crates/locarr/catalog/records/LA_13_2^14.la`), the counting bound, the normal form and its
proof, the encoding of `../encode_la.py --minrow`, the certified cube split, the LRAT runs of
[`../k13n12`](../k13n12/README.md), and what the Lean library `lean/Locarr` verifies.

```sh
cd research/locarr/paper && latexmk -pdf locarr-13.tex
```

`numbers.tex` holds the figures of the cube runs (cubes refuted, solve times, proof sizes,
CPU hours). Until every cube is refuted the PDF carries a red DRAFT banner and the open figures
print as red question marks; they are filled in from `../k13n12/results.tsv` when the runs end.
