# Paper: The median of seven values needs at least nineteen min/max instructions

`median7.tex` writes up OP-01 for a reader outside this repository: the reduction from min/max
programs to monotone circuits (0-1 principle), the facts about minimal circuits that the encoder
of `../exact/maj_cnf.py` relies on (slices, duality, normal form, restriction counting, gate
elimination) with proofs, the certificates in `../exact/certs`, the results (the median of 3, 5
and 7 values takes 4, 10 and 19 or 20 instructions; the exact sizes of the threshold functions of
up to five variables, known before except that of MAJ_5, and of THR_3^6 and THR_4^6), and what the
Lean library `lean/Minmax` verifies (`Minmax/Median.lean`, pull request #457, not merged yet). It
has not been peer reviewed.

```sh
cd research/medianet/paper && latexmk -pdf median7.tex
```

Every figure is taken from the certificate files and `../RESULTS.md` section 2; none depends on
a run that is still going. Whether the median of 7 needs 19 or 20 instructions is open.
