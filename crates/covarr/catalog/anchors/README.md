# Anchors

Known optimal or best known sizes that covarr reproduces. Each certificate is
re-checked by `covarr verify` and `tools/verify_ca.py` in `make verify`, and
`tests/anchors.rs` regenerates them from scratch where noted.

| array | status in the literature | how covarr gets it | test |
|---|---|---|---|
| CA(15;2,13,3) | CAN(2,13,3) = 15 (arXiv:2510.17596) | annealing from the greedy start, constructions off, 4M moves, ~2.5 s | `can_2_13_3_is_15_by_search` |
| CA(18;3,20,2) | CAN(3,20,2) = 18 (arXiv:2510.17596) | Roux doubling of the PB12 strength-2 OA (projectivity 3) + Kleitman-Spencer CA(6;2,10,2) | `can_3_20_2_is_18_by_construction` |
| CA(45;3,14,3) | best known 45 (arXiv:2510.17596) | 7-row base array developed under AGL(1,3) + 3 constant rows, 0.4 s | `ca_45_3_14_3_by_affine_symbol_group` |
| CA(32;4,13,2) | CAN(4,13,2) = 32 (arXiv:1711.10040; upper bound from Torres-Jimenez and Rodriguez-Tello 2012) | **not reproduced yet**: best so far 33 rows | `can_4_13_2_is_32_certificate` (ignored until found) |

## CA(32;4,13,2): what has been tried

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

The 32-row array is still the target of the search loop; when found it goes
here as `CA_32_4_13_2.ca` and the test is un-ignored.
