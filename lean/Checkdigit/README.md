# Checkdigit: a decimal length-4 code that catches transpositions and twin errors

Lean 4 proof (core only, no Mathlib, no `native_decide`) of the main result of
[`research/checkdigit/RESULTS.md`](../../research/checkdigit/RESULTS.md) section 1 (OP-19).

**Statement.** `CheckCode z9` is the code of the 1,000 words `a b c (z9 a b c)`, where `z9` is
the check function of [`codes/q10_L4_TW_z9.txt`](../../research/checkdigit/codes/q10_L4_TW_z9.txt).

* `z9_detects`: no single error, adjacent transposition (`ab → ba`, `a ≠ b`) or twin error
  (`aa → bb`, `a ≠ b`) turns a codeword into a codeword. Verhoeff (1969, §1.5) had such codes for
  length 3 only; Dunning (arXiv:2312.12116) lists length 4 as open.
* `z9_slices`: for each first digit `a`, the words `b c (z9 a b c)` form a length-3 code with
  the same three properties; the ten codes are pairwise disjoint and cover all 1,000 words of
  length 3.
* `z9_shift`: the code is invariant under `x ↦ x + 1 mod 9` on `0..8` (fixing `9`) applied to
  every digit, the symmetry the SAT search imposed.
* `z9_misses_jump`: it does not detect every jump transposition or jump twin error
  (`0108 ↦ 0801`, `0004 ↦ 2024`), so the claim is exactly the three error types.

The error types and `Detects` are defined in `Defs.lean` on words `Fin L → Fin q`, the way
`verify_code.py` counts them. `Examples.lean` shows each detection property fails for a simple
code (check digit `0`, or `a + b + c mod 10`), so the definitions are not vacuous.

**How.** `Reduce.lean` proves, for any check function `f`, that each error type reduces to a
property of `f` on at most four digits (for example, transpositions of the last two digits are
detected if `f a b (f a b c) ≠ c` whenever `f a b c ≠ c`). `Z9.lean` checks those properties
for `z9` in the kernel (`decide +kernel`, about 11 s).

**Table.** `Table.lean` is generated from the code file by `gen_table.py`; `make verify` (and
`gen_table.py --check`) fails if they differ.

**Not here.** The non-existence results of RESULTS.md (no such code of length 4 over 6 symbols;
`certs/Q6_L4_TW.cert`) rest on checked DRAT proofs, not on Lean.
