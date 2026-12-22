# Paper: A four-digit decimal code with one check digit that detects all transpositions and twin errors

`verhoeff4.tex` writes up OP-19 section 1 of `../RESULTS.md` for a reader outside this repository:
the decimal length-4 code `../codes/q10_L4_TW_z9.txt` (1,000 codewords) that detects every single
error, adjacent transposition and twin error, the case Verhoeff (1969) left open and Dunning
(arXiv:2312.12116) lists as open. It covers the conditions on the check function (with proofs),
the lemmas that rule out symmetries (fixed symbols, reversal alone), the symmetric SAT search that
found the code, the ten disjoint length-3 slice codes, the checks (`verify_code.py`, the `checkdigit`
crate, the Lean library `lean/Checkdigit` of pull request #459, not merged yet), the non-existence
over six symbols
(`../certs/Q6_L4_T_W.cert`), and the open cases.

```sh
cd research/checkdigit/paper && latexmk -pdf verhoeff4.tex
```

Every figure is taken from `../RESULTS.md`, `../README.md`, `../PROFILES.md` and the certificate
files. Whether a decimal code of length four can also detect jump transpositions and jump twin
errors, and whether one of length five exists, is open. The paper has not been peer reviewed.
