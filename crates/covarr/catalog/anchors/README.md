# Anchors

Known optimal or best known sizes that covarr reproduces. Each certificate is
re-checked by `covarr verify` and `tools/verify_ca.py` in `make verify`, proved in
Lean 4 (`Covarr.Catalog.CA_<N>_<t>_<k>_<v>_isCA`, [`lean/Covarr`](../../../../lean/Covarr/README.md)),
and `tests/anchors.rs` regenerates them from scratch where noted. The Lean proofs
cover existence (the upper bound); the optimality column below is quoted from the
cited papers, not proved here.

| array | status in the literature | how covarr gets it | test |
|---|---|---|---|
| CA(15;2,13,3) | CAN(2,13,3) = 15 (arXiv:2510.17596) | annealing from the greedy start, constructions off, 4M moves, ~2.5 s | `can_2_13_3_is_15_by_search` |
| CA(18;3,20,2) | CAN(3,20,2) = 18 (arXiv:2510.17596) | Roux doubling of the PB12 strength-2 OA (projectivity 3) + Kleitman-Spencer CA(6;2,10,2) | `can_3_20_2_is_18_by_construction` |
| CA(45;3,14,3) | best known 45 (arXiv:2510.17596) | 7-row base array developed under AGL(1,3) + 3 constant rows, 0.4 s | `ca_45_3_14_3_by_affine_symbol_group` |
| CA(363;4,30,3) | 363 in arXiv:1509.03547 (2015; previously 393). Later tables may be lower; not checked (see records.toml) | 2 base rows developed under AGL(1,3) x Z_30 (column rotations) + 3 constant rows, 12 s | `ca_363_4_30_3_by_affine_group_and_column_rotations` |
| CA(46;4,24,2), CA(50;4,25,2), CA(56;4,29,2) | best known 46, 50, 56 (living table, Dec 2026; the first two "Cyclic (Colbourn-Keri)", the third simulated annealing) | one base row of length 23, 25, 28 developed under the cyclic column shifts, closed under complement; 46 and 56 also get a fixed column (0 on the shifts, 1 on the complements). Found by the exhaustive search `examples/cyclic_exhaust.rs` in under a second (research/covarr/records) | catalog gate (both verifiers) |
| CA(32;4,13,2) | CAN(4,13,2) = 32 (arXiv:1711.10040; upper bound from Torres-Jimenez and Rodriguez-Tello 2012) | union of 8 cosets of a balanced binary [13,2] code (one zero column, each nonzero column type 4 times): the plain `covarr ca 4 13 2` pipeline reaches it in its coset-union stage (quotient tabu over the 7 free leaders, a few hundred steps, every seed tried) | `can_4_13_2_is_32_certificate`, `ca_32_4_13_2_by_leader_tabu_every_seed`, `ca_pipeline_reaches_32_for_4_13_2`, `make reach32` |

## CA(32;4,13,2): how it was found

The array in `CA_32_4_13_2.ca` is invariant under complementing the columns
of any codeword of the binary code C spanned by

    0111011100101
    1011110010011

so its 32 rows are 8 cosets `V_i + C` (`V_0 = 0`). Searching only arrays
of this shape shrinks the space from 32 x 13 free bits to a 2 x 13
generator plus 7 x 13 leader bits, and CaDiCaL then answers in 1.7 s
(`research/covarr/anchors/flip_sat.py 32 4 13 2`, cells as XORs of generator
and leader bits). `src/coset.rs` is the native version: annealing over the
generator and the leaders, each move aimed at an uncovered tuple
(`covarr coset 4 13 2 2 8 --threads 4 --time 120`, which since G3 first runs
the leader tabu below). The annealer's time to success varies a lot by seed:

| run | result |
|---|---|
| `search_with`, `gen_every = 2`, seed 3 (the anchor test) | 0.01 s |
| same, seeds 1..8, 60 s each | only seed 3 succeeds |
| default knobs, seed 1 / patience 100k, seed 2 | 119.5 s / 27.5 s |
| CLI, 4 threads, seeds 10-13 / 20-23 / 30-33, 120 s limit | none / 58 s / 20 s |
| generator fixed to the one above, leaders only, seeds 1..8, 30 s each | 6 of 8 (5-26 s) |

### Since G3: in the `ca` pipeline, every seed

`covarr ca 4 13 2 --threads 4` (default budgets) prints 32 rows after 4.5 s
(81.7 s in total, the rest is the symbol-group stage and the reducer trying
31), and two runs give byte-identical certificates. What changed:

* **Generator fixed to a balanced code.** Up to column permutations and a
  change of basis, a binary [13,2] code is the number of columns of each
  type (00, 10, 01, 11). The anchor's code above has 1, 4, 4, 4: one zero
  column, then each projective point of PG(1,2) four times.
  `coset::balanced_generator(k, v, d, zeros)` builds exactly this (the
  repeated simplex code), and `coset::zero_options` tries `k mod P` zero
  columns first, then none.
* **Tabu in the quotient instead of annealing on rows.** With the code fixed,
  a leader covers one coset of `C|S` in `Z_2^4` for every 4-set S, so the
  array is a CA exactly when the 8 leaders hit every coset of every S
  (`coset::leaders_tabu_run`). Each step takes a random uncovered coset and
  makes the best non-tabu one-symbol leader change that covers it
  (Nurmela's tabu search, on 7 x 13 leader bits). Work is counted in t-set
  updates, so the budget is deterministic and scales with the instance.
* **Portfolio in `ca`.** For uniform, unconstrained instances with a prime
  number of symbols, every dimension d with two or more cosets below the
  best start gets a job per zero-column option; each job descends one coset
  at a time from the largest size below the start while it succeeds. Jobs
  have their own random streams, so the result does not depend on the
  thread count (`make reach32` checks 1 vs 4 threads).

| run | result |
|---|---|
| balanced (1,4,4,4) generator, leader tabu, seeds 1..200 | 200 of 200, each under 0.01 s |
| balanced (0,5,4,4) generator, seeds 1..4, 2M steps each | none (best 40 uncovered cosets) |
| (1,4,4,4) with tabu tenure 1, 2, 4, 8, seeds 1..50 each | 50 of 50 for every tenure |
| `covarr ca 4 13 2 --threads 4 --group-moves 0 --moves 10000`, seeds 1..12 | 32 rows for all 12 |
| `covarr coset 4 13 2 2 8` | 155 tabu steps, 0.00 s |
| d = 3 (4 cosets of a [13,3] code) or d = 1 (fold-over, 16 cosets) | not reached with 1e9 work per job |

Every earlier attempt below searched unstructured or fold-over arrays and
failed; the fold-over case is the d = 1 coset union (C = {0, 1..1}).

### Earlier attempts (none found it)

arXiv:1711.10040 settles CAN(4,13,2) = 32 by splitting a CA(31 or 30;4,13,2)
on one column into two CA(n;3,12,2) halves (juxtaposition `[A, 0; B, 1]`) and
ruling out every pair; it also lists CA(32;4,13,2) in a "tower"
CA(8;2,11,2) -> CA(16;3,12,2) -> CA(32;4,13,2) where each step doubles the
rows. So a 32-row array is two CA(16;3,12,2) halves A, B whose union has
strength 4 on the 12 columns. The fold-over special case B = ~A is what
covarr's `cyclic` module (Z_2, 16 base rows) and `examples/fold_hunt.rs`
search; the general case is what the reducer searches.

| attempt | budget | result |
|---|---|---|
| general annealing (reducer), several seeds | up to 25 min x 3 threads | 33 rows; fixed-N 32 stalls at 4-5 uncovered tuples |
| fold-over base array (B = ~A), 16 rows, Z_2 development | 3 seeds x 25 min | not solved |
| fold-over, constant-temperature bit flips incl. the first column of each set (`examples/fold_hunt.rs`) | 4 temperatures x 15 s | best 9 complementary classes uncovered |
| fold-over with A = PB12 rows (row complements chosen by S, 12th column = S) + 4 free rows, exhaustive DFS (`examples/tower_probe.rs`) | 15 min, incomplete | none found in the part searched |
| column-cyclic orbits, two cosets of a linear code, tabu | see research/covarr/phase0 | far from complete |
| SAT (CaDiCaL 1.9.5 via python-sat), split [A,0; B,1] with row-lex, column-lex and zero first row (`research/covarr/anchors/sat_ca.py --split`) | 1 h 40 min + | no answer |
| same, unsplit; split without column-lex | 37 min, 50 min | no answer |
| same, fold-over B = ~A | 55 min | no answer |
| juxtaposition: sample A = CA(16;3,12,2) by SAT, decide a partner B exactly by SAT (`juxt_search.py`) | 298 samples | every sampled A has no partner (UNSAT in ~5 s each) |
| SAT large-neighbourhood descent from 34 rows minus 2 (`lns_ca.py`) | 2 x 8 min | 19 -> 16 uncovered tuples, then stuck |
| SAT with a prescribed column automorphism of order 2, 3 or 4 on the 12 free columns (`sat_ca.py --order d`) | 30 min each | see research/covarr/REPORT.md |
