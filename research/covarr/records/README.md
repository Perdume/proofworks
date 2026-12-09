# Record hunt against the best known covering arrays (GAPS.md G3)

Reference: `../bounds.tsv` (best known N for t = 3, 4 and v = 2, 3, 4 from
the living covering array table, whose baseline is Colbourn's tables of
November 2024; see `../bounds/README.md`). A record is an array with fewer
rows than `best_N` that passes both verifiers. **None was found.** What was
compared, and how far covarr's searches are from the table, is below.

## 1. Structured searches on every instance (`hunt.tsv`)

`crates/covarr/examples/record_hunt.rs`, per instance with prime v, starting
from S = best_N + best_N / 4 + 4 rows and descending while it succeeds:

* the coset-union portfolio of `covarr ca` (balanced codes of every
  dimension, leader tabu, 5e8 work per job; 2e8 for the second batch), and
* the symbol-group search (every structure of `cyclic::specs`, 5e5 moves per
  structure; 2e5 for the second batch).

Columns: `coset_min`, `group_min` = smallest verified array each reached,
`gap` = min of the two minus best_N, `detail` = per structure.

| t, v | k | instances | equal to best known | gap (median) | smallest positive gap |
|---|---|---|---|---|---|
| 3, 2 | 4..64 | 61 | 3 (k = 4, 5, 6) | 8 | 1 (k = 12: 16 vs 15) |
| 3, 3 | 4..50 | 47 | 9 (k = 4..6, 8..12, 14) | 14 | 3 |
| 4, 2 | 5..40 | 36 | 8 (k = 5, 7..13) | 3 | 1 (k = 6, 14, 15, 16: fold-over 36 vs 35) |

Not measured: t = 4, v = 2 for k > 40 and t = 4, v = 3 (each instance takes
several minutes at these budgets; the gaps grow with k), and v = 4 (not
prime, no coset unions).

The structured searches match the table where the optimum is algebraic
(orthogonal arrays, CAN(3,14,3) = 45, CAN(4,13,2) = 32) and fall behind
by a few rows where the best known arrays come from long simulated annealing
(Torres-Jimenez and Rodriguez-Tello) or covering perfect hash families.

## 2. Exhaustive search of cyclic binary strength-4 arrays (`cyclic_exhaust.tsv`)

The best known CA(42;4,21,2), CA(44;4,22,2), CA(46;4,23..24,2) and
CA(50;4,25,2) are "Cyclic (Colbourn-Keri)": one base row developed under the
cyclic shifts of its columns. `crates/covarr/examples/cyclic_exhaust.rs`
checks every base row b of length n (b and its complement give the same
array) for the forms

* 2n rows: the n shifts of b and their complements, k = n;
* plus a fixed column (0 on the shifts, 1 on the complements), k = n + 1;
* plus the all-0 and all-1 rows (2n + 2 rows), with or without the fixed column;

for n = 16..34 (2^33 base rows at n = 34, under two minutes on 4 threads).
By the cyclic symmetry only 4-sets through column 0 are checked, and by the
complement symmetry half of the patterns.

* It reproduces the table: CA(42;4,21,2) (42 base rows), CA(44;4,22,2)
  (n = 21, fixed column and constant rows), CA(46;4,23,2), CA(46;4,24,2)
  (n = 23 with fixed column), CA(50;4,25,2) and CA(56;4,29,2) (n = 28 with
  fixed column; the table's 56 is a simulated annealing array). Three are in
  `crates/covarr/catalog/anchors`.
* **No array of these forms beats the table for k = 16..35.** In particular
  no CA(50;4,26,2) and no CA(52;4,27,2) exists with n = 25, 26 and a fixed
  column (best known 51 and 53), no CA(36..38;4,19,2), CA(38;4,20,2),
  CA(40;4,21,2), CA(42;4,22,2), CA(44;4,23,2) or CA(48;4,25,2) of these
  forms. These are complete searches, so the cyclic route to those sizes is
  closed; any improvement there needs another structure.

## 3. Extending published best arrays by a column (`extend_hunt.rs`)

For a best array CA(N; t, k, v) with best_N(k + 1) > N: add the column that
leaves the fewest uncovered t-tuples (tabu), cover the rest with extra rows,
then let covarr's reducer delete rows (2e6 moves). Arrays from the living
table (`table/arrays/`, fetched 2026-12-09):

| from | new column leaves | extra rows | after reduction | best known for k + 1 |
|---|---|---|---|---|
| CA(18;3,20,2) | 2 tuples | 2 | 19 rows, 21 columns | 19 (equal) |
| CA(46;4,24,2) | 216 | 47 | 51 rows, 25 columns | 50 |
| CA(50;4,25,2) | 168 | 29 | 53 rows, 26 columns | 51 |
| CA(59;3,20,3) | 147 | 44 | 68 rows, 21 columns | 63 |

The strength-4 arrays are too tight for a new column: hundreds of tuples
stay uncovered.

## 4. Coset unions plus free rows (`coset::leaders_rows_tabu_run`)

Sizes between multiples of v^d: m cosets of a fixed code plus r rows with
no structure. It finds CA(33;4,13,2) = 32 + 1 at once, but not
CA(34;4,14,2) = 8 cosets of a [14,2] code + 2 rows (best 108, 172, 256
uncovered tuples for balanced codes with 2, 1, 0 zero columns, 1e9 work
each) nor 35 = 32 + 3 or 36 = 32 + 4 at k = 14 (87 and 95 uncovered); the fold-over (17 cosets of the repetition code) gets closer to 34
(6 uncovered) but not there. CAN(4,14,2) stays 34 or 35.
