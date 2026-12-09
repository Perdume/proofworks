# Covarr: machine-checked covering arrays

Lean 4 proofs for [`crates/covarr`](../../crates/covarr). Built by `make lean` (root) or
`make verify` in `lean/`, with no dependencies beyond core Lean.

## What is proved

| theorem | statement |
|---|---|
| `Covarr.check_sound` | `check t levels A = true → IsCA t levels A` |
| `Covarr.Catalog.<name>_isCA` (40 theorems) | the rows of `crates/covarr/catalog/<dir>/<name>.ca` form the covering array its header names, e.g. `IsUniformCA 363 4 30 3 CA_363_4_30_3` |

Every certificate in `crates/covarr/catalog/` is covered: the five anchors
(CA(15;2,13,3), CA(18;3,20,2), CA(32;4,13,2), CA(45;3,14,3), CA(363;4,30,3)) and the 35
benchmark arrays, mixed-level ones included. Each proof is `decide +kernel` on the checker:
the Lean kernel itself evaluates `check` on the rows, so the trust base is the kernel and the
three standard axioms (`propext`, `Classical.choice`, `Quot.sound`), pinned per theorem with
`#guard_msgs in #print axioms`. No `native_decide`.

## The definition (`Spec.lean`)

`IsCA t levels A`: every row has `levels.length` entries, the entry in column `c` is below
`levels[c]`, and for every increasing list of `t` columns and every tuple of symbols that fits
them, some row shows that tuple in those columns. `IsUniformCA N t k v A` adds `A.length = N`
and `levels = [v, ..., v]` (k times). This is the textbook definition and the only thing a
reader has to trust besides the kernel.

## The checker (`Checker.lean`, `Swar.lean`)

1. `rowOk` checks every row's length and symbol range.
2. `colMasks` turns each (column, symbol) into a bitmask over rows (via a transpose, so the
   kernel never indexes deep into a row).
3. `cov` walks increasing column selections depth-first and ANDs one mask per chosen column.
   The last column is not walked: `allMeet` tests the prefix mask against all remaining
   (column, symbol) masks with five big-number operations on numbers holding one
   `N + 1`-bit field per mask (multiply to replicate, AND, add `2^N - 1` per field so bit `N`
   of a field says "non-zero" with no carry between fields, AND, compare).

The kernel evaluates `Nat` arithmetic with GMP, so the largest certificate,
CA(363;4,30,3) (27,405 column quadruples x 81 tuples), checks in about 23 s, and the whole
catalog in about 40 s of wall time on 4 cores. `leanchecker Covarr` replays every
declaration through the kernel again (about 30 s).

## Keeping the copies in sync

`lean/scripts/gen_covarr_catalog.py` writes `Covarr/Catalog/*.lean` from the `.ca` files
(rows copied verbatim). `make verify` in `crates/covarr` runs it with `--check` (gate
`lean-sync`, Python only), so a certificate added or changed without regenerating its Lean
copy fails the covarr gate, and `make lean` then proves the new copy.

## What is not proved here

The catalog theorems are upper bounds: an array of that size exists. The optimality claims
quoted in `crates/covarr/catalog/anchors/README.md` (CAN(2,13,3) = 15, CAN(3,20,2) = 18,
CAN(4,13,2) = 32) are lower bounds from the cited papers and are not proved in Lean.
