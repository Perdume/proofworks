# Covarr: machine-checked covering arrays

Lean 4 proofs for [`crates/covarr`](../../crates/covarr). Built by `make lean` (root) or
`make verify` in `lean/`, with no dependencies beyond core Lean and its `Std`. A clean build
of the whole package takes about 50 s on 4 cores.

## What is proved

| theorem | statement | trust |
|---|---|---|
| `Covarr.check_sound` | `check t levels A = true → IsCA t levels A` | kernel |
| `Covarr.Catalog.<name>_isCA` (95 theorems) | the rows of `crates/covarr/catalog/<dir>/<name>.ca` form the covering array its header names, e.g. `IsUniformCA 363 4 30 3 CA_363_4_30_3` | kernel |
| `Covarr.Lower.not_exists_of_unsat` | `(encode N t k v).Unsat → ¬ CAExists N t k v` | kernel |
| `Covarr.Lower.can_*` (16 theorems) | exact covering array numbers, e.g. `∀ k, 6 ≤ k → k ≤ 11 → CANumberIs 3 k 2 12` | kernel + one `native_decide` per refutation |

"kernel" means `propext`, `Classical.choice` and `Quot.sound` only. Every headline theorem
pins its axioms with `#guard_msgs in #print axioms`, so a change in the trust base fails the
build.

### Upper bounds: catalog certificates

Every certificate in `crates/covarr/catalog/` with at most 50,000 cells is covered: the eight anchors
(CA(15;2,13,3), CA(18;3,20,2), CA(32;4,13,2), CA(45;3,14,3), CA(363;4,30,3), CA(46;4,24,2),
CA(50;4,25,2), CA(56;4,29,2)), the 35 benchmark arrays (mixed-level ones included), the
16 arrays of `catalog/exact` and 36 of the 53 arrays of `catalog/records` that are smaller
than the best known sizes (`crates/covarr/records.toml`; long rows and lists also get
`maxRecDepth 100000`, lists over 40,000 entries `maxHeartbeats 0`). The other 17 records
(CA(133;2,518,7) to CA(253;2,1326,9), 68,894 to 335,478 cells) get no Lean copy: elaborating
the literal and evaluating the checker in the kernel took more than five minutes and several
gigabytes each, and the build was killed. Both checkers of the covarr gate verify them.
A new certificate gets its theorem by rerunning the generator
(the covarr gate fails until it is). Each proof
is `decide +kernel` on the checker: the Lean kernel itself evaluates `check` on the rows.

### Lower bounds: 16 exact values

| CAN(t, k, v) = N | for k | refuted: no CA(N-1; ...) |
|---|---|---|
| CAN(2, k, 2) = 4, 5, 6, 7 | 2-3, 4, 5-10, 11-15 | (3;2,2,2), (4;2,4,2), (5;2,5,2), (6;2,11,2) |
| CAN(3, k, 2) = 8, 10, 12 | 3-4, 5, 6-11 | (7;3,3,2), (9;3,5,2), (11;3,6,2) |
| CAN(4, k, 2) = 16, 21, 24 | 4-5, 6, 7-12 | (15;4,4,2), (20;4,6,2), (23;4,7,2) |
| CAN(2, k, 3) = 9, 11, 12 | 2-4, 5, 6-7 | (8;2,2,3), (10;2,5,3), (11;2,6,3) |
| CAN(3, k, 3) = 27 | 3-4 | (26;3,3,3) |
| CAN(2, k, 4) = 16 | 2-5 | (15;2,2,4) |
| CAN(2, k, 5) = 25 | 2-6 | (24;2,2,5) |

CAN(3, 11, 2) = 12 is the value `research/covarr/REPORT.md` quotes as found "instantly" by
the Python SAT encoder; it is now a theorem. All 16 agree with the published tables.

## The definition (`Spec.lean`)

`IsCA t levels A`: every row has `levels.length` entries, the entry in column `c` is below
`levels[c]`, and for every increasing list of `t` columns and every tuple of symbols that fits
them, some row shows that tuple in those columns. `IsUniformCA N t k v A` adds `A.length = N`
and `levels = [v, ..., v]` (k times); `CAExists N t k v` is `∃ A, IsUniformCA N t k v A`;
`CANumberIs t k v N` is "a CA(N; t, k, v) exists and every CA(M; t, k, v) has `N ≤ M`". This
file is the only thing a reader has to trust besides the kernel (and, for `can_*`, the
compiler).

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
CA(363;4,30,3) (27,405 column quadruples x 81 tuples), checks in about 23 s.
`lake env leanchecker Covarr.Catalog` replays the catalog declarations through the kernel
again (about 50 s).

## The lower-bound pipeline (`Lower/`)

1. `Normal.lean`, `exists_normal`: if a CA(N; t, k, v) exists, one exists whose row 0 is all
   zeros (rename symbols column by column) and whose rows are sorted (`List.mergeSort`),
   comparing rows by their order bits `[a ≥ 1, ..., a ≥ v-1]`. Both symmetries are proved,
   not assumed.
2. `Encode.lean`, `not_exists_of_unsat`: `encode N t k v` is a CNF over order bits, one
   witness variable per (columns, tuple, row) and prefix-equality flags for the row order.
   `encode_sat` builds a satisfying assignment from any normal-form array, so an
   unsatisfiable CNF rules out every array. Nothing about the encoding has to be trusted:
   a too-weak CNF would only fail to be refuted.
3. `Cert.lean`, `lrat_cert% N t k v`: at build time, like `bv_decide`, writes the CNF
   (`dimacs`, the same clause list), runs CaDiCaL (shipped next to `lean` in every
   toolchain), trims the LRAT proof and returns it as a string. No proof files are stored;
   the largest is about 37 MB.
4. `Results.lean`: `verifyCert_correct` (Lean's LRAT checker, proved sound in `Std`) turns
   `verifyCert (encode ...) cert = true`, evaluated by `native_decide`, into
   `(encode ...).Unsat`. `Bounds.lean` adds monotonicity (fewer columns keep an array, more
   rows keep an array) so one refutation and one certificate give a range of k.

`native_decide` is used only in step 4, with the same trust model as `bv_decide`: the
compiled checker's answer enters as one axiom per refutation, so the Lean compiler is trusted
for the `can_*` theorems. The kernel cannot run this check itself because the LRAT parser is
a `partial` function and the proofs have up to millions of steps.

`lake env lean --run scripts/covarr_dimacs.lean N t k v` prints the CNF for experiments
with other solvers.

## What is not proved

The optimality claims quoted for the anchors in `crates/covarr/catalog/anchors/README.md`
are lower bounds from the cited papers and remain unproved in Lean:

| claim | needs a refutation of | CaDiCaL on `encode` (this machine) |
|---|---|---|
| CAN(2,13,3) = 15 (arXiv:2510.17596) | CA(14; 2, 13, 3) | no answer in 25 min |
| CAN(3,20,2) = 18 (arXiv:2510.17596) | CA(17; 3, 20, 2) | no answer in 25 min |
| CAN(4,13,2) = 32 (arXiv:1711.10040) | CA(31; 4, 13, 2) | no answer in 25 min |

Smaller steps toward them fail the same way: CA(12;2,8,3), CA(13;2,10,3), CA(14;3,12,2) and
CA(14;2,11,3) gave no answer in 5 min each (same clause families, generated by a Python
prototype), CA(18;2,6,4) and CA(7;2,16,2) none in 2 and 5 min. The
papers reach these values with problem-specific searches (isomorph-free enumeration of
CA(16;3,12,2) classes, for example). Bringing them into Lean would need either much stronger
symmetry breaking (column order, which interacts with the row order and needs its own
soundness proof) or a verified checker for the papers' enumeration, not more SAT time.

## Keeping the copies in sync

`lean/scripts/gen_covarr_catalog.py` writes `Covarr/Catalog/*.lean` from the `.ca` files
(rows copied verbatim). `make verify` in `crates/covarr` runs it with `--check` (gate
`lean-sync`, Python only), so a certificate added or changed without regenerating its Lean
copy fails the covarr gate, and `make lean` then proves the new copy.
