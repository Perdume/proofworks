# Locarr: machine-checked locating arrays

Lean 4 proofs for [`crates/locarr`](../../crates/locarr). Built by `make lean` (root) or
`make verify` in `lean/`, with no dependencies beyond core Lean. A clean build of the library
takes about 15 s on one core.

## What is proved

| theorem | statement | trust |
|---|---|---|
| `Locarr.check_sound` | `check N k v A = true → IsLA N k v A` | kernel |
| `Locarr.la13x14_isLA` | the rows of `crates/locarr/catalog/records/LA_13_2^14.la` form a binary (1bar, 2)-LA(13; 14, 2) | kernel (`decide +kernel`, about 10 s) |
| `Locarr.isLA_append`, `laExists_of_le` | more rows keep an array | kernel |
| `Locarr.isLA_take`, `laExists_take` | dropping the last columns keeps an array | kernel |
| `Locarr.laNumberIs_of` | an LA(N; k, v) and no LA(N - 1; k, v) give `LANumberIs k v N` | kernel |
| `Locarr.lanumber_13_14` | `¬ LAExists 12 13 2 → LANumberIs 13 2 13 ∧ LANumberIs 14 2 13` | kernel |

"kernel" means `propext`, `Classical.choice` and `Quot.sound` only; `Locarr/Audit.lean` pins
the axioms of every theorem above with `#guard_msgs in #print axioms`.

## The definition (`Spec.lean`)

An interaction is two columns `a < b` with a symbol for each; `InRho A T i` says row `i` shows
the interaction in `T`, a set of at most one interaction (`Option Inter`, `none` = the empty
set). `IsLA N k v A`: `A` has `N` rows of `k` symbols below `v`, and any two such sets with the
same rows are equal. This is the (1bar, 2)-locating condition of Colbourn and McClary (2008)
read literally; with `T₁ = ∅` it includes covering (every interaction appears in some row).
`LANumberIs k v N`: an LA(N; k, v) exists and every LA(M; k, v) has `N ≤ M`.

## What is not proved in Lean

`lanumber_13_14` takes "there is no binary (1bar, 2)-LA with 12 rows and 13 columns" as its
hypothesis. That statement is the certified SAT computation of
[`research/locarr/k13n12`](../../research/locarr/k13n12/README.md), finished on 2026-12-18
(claim `13 12` in `crates/locarr/catalog/exact/claims.tsv`, re-checked by `make verify.locarr`): the CNF of
`research/locarr/encode_la.py 13 12 --minrow` (its SHA-256 is recorded there), a cover proof
that every solution lies in one of 1,030 cubes, and an LRAT refutation of every cube checked
by `lrat-check`. Bringing it into Lean needs two more pieces, in the style of
`Covarr.Lower`: a Lean copy of the encoder with a proof that every array in normal form
satisfies it (`encode_sat`), and proofs of the symmetry breaking it uses (row 0 all zeros by
column flips, strictly increasing rows and columns, at least 5 zeros and 5 ones per column,
and the `--minrow` choice of row 0). The refutations themselves are 1.9 MB to 3 GB of LRAT
each (128 GB in all), too large for the `native_decide` route `Covarr` takes for its small instances.
