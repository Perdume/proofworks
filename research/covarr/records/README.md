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

## 5. Post-optimisation of published best arrays (`postopt_hunt.rs`)

covarr's reducer (row deletion with annealing repair) started from the
published best array itself, 6e7 moves each: CA(63;3,21,3), CA(69;3,26,3),
CA(82;3,34,3) and CA(83;3,37,3) keep their size; so does CA(675;5,13,3)
(the "aligned cphf" array, 3e7 moves). A sweep over the 57 open t = 3, 4,
v = 2, 3 instances with arrays was started at 1.5e7 moves and stopped
without a result after 40 minutes at low priority: these arrays have
already been post-optimised by their authors, many with the same kind of
tool.

## 6. Column extension where the table jumps (`extend2.rs`)

`extend2` is `extend_hunt` with incremental tabu deltas for the new column
(fast enough for N in the thousands), extra rows built by coordinate ascent
to cover as many missing (group, symbol) pairs as possible, then the
reducer; it chains to k + 2, k + 3 while the result stays near the table.
Targets: every published array whose next column costs the table at least
2 rows (377 instances; the 160 with the largest jump per row, settled lower
bounds left out). First results:

| from | to k | new column leaves | extra rows | after reduction | best known |
|---|---|---|---|---|---|
| CA(477;5,12,3) | 13 | 4212 pairs | 242 | 684 (3e6 moves), 676 (4e7) | 675 |
| CA(152;3,38,4) | 39 | 1664 | 51 | 187 (2e6), 188 (4e7) | 180 |
| CA(128;6,15,2) | 16 | 7776 | 105 | 180 | 178 |
| CA(1457;6,13,3) | 14 | 43308 | 1145 | 2588 | 2431 |
| chain from 477 | 14, 15 | | | 845, 943 | 723, 842 |
| chain from 1457 | 15 | | | 3084 | 2872 |

The jumps are real: a new column costs about as many rows as the table
already charges. CA(5,13,3) is the closest (676 against 675); two runs of
2e8 moves are under way.

## 7. Covering perfect hash families (`covarr::cphf`)

A weighted tabu search over CPHF(n; k, q, t) (now a covarr stage and the
`covarr cphf` command) does not reach the literature at the record
frontier: CPHF(3; 56, 5, 3) of Sherwood, Martirosyan and Colbourn
(CA(373;3,56,5)) stays at 19 uncovered 3-sets after 5e5 steps, and
CPHF(3; 14, 3, 6) (it would give CA(2185;6,14,3) against 2431) at 24
uncovered 6-sets. Its value is speed for many columns: CA(485;3,60,5),
CA(157;3,100,3) and CA(127;3,20,4) (the best known size for that instance)
in about a second, where greedy needs seconds for 695, and as a start it
moved the benchmark (u3-20-4 172 -> 127, u4-10-3 170 -> 159, u4-15-3
255 -> 237).

## 8. Records at strength 2: extension chains (`extend2.rs`)

The strength-3 and 4 jumps are real (section 6), but at strength 2 many
table entries sit at the k of a construction (products of PCAs,
projection) and the next few k simply inherit the next entry's size. A
published array often takes another column at the same size: the tabu step
finds a new column that leaves nothing uncovered. Chaining `extend2` from
every strength-2 array in the table (303 starts, targets for the next 60
columns, stopped once a step drifts above the table) gave arrays below
the best known sizes; the same step is now the `covarr extend` command
(`covarr extend CA_360_2_21_18.txt -t 2 --add 1 --moves 3000000` gives a
CA(416;2,22,18); the reducer alone takes it to the CA(412;2,22,18) below). A long run of the reducer
alone (`examples/postopt_hunt.rs`, 4e7 to 1.5e8 moves) then takes a few more
rows off the large ones: 463 to 446 rows for CA(N;2,25,17), 427 to 419 at 24
columns, and one row off most 7-symbol arrays (CA(123;2,129,7) to 122).
Alternating the two (one `covarr extend` step, then the reducer alone, keep
the smaller) carries CA(122;2,129,7) to CA(126;2,139,7), at least 2 rows
under the table at every k from 129 to 139 (4 at k = 132, 133). Chains
from the table's 7-symbol arrays with 500 to 700 columns and 9-symbol
arrays with about 1300 columns stay under the table for many columns;
from CA(252;2,1311,9) the reducer even takes rows off while columns are
added, giving CA(249;2,1323,9) where the table has 256, and CA(151;2,744,7)
is 4 rows under the table. The 21 records over
50,000 cells have no Lean copy (lean/Covarr/README.md). The 57 records are listed in
`crates/covarr/records.toml` with certificates in
`crates/covarr/catalog/records/` (both verifiers, and a Lean kernel proof
each in `lean/Covarr/Catalog/`):

| array | best known | start (living table) and steps |
|---|---|---|
| CA(25;2,228,3) | 26 | CA(24;2,209,3) |
| CA(26;2,297,3) | 27 | CA(26;2,296,3) |
| CA(27;2,446,3) | 28 | CA(27;2,436,3), 10 columns at 27 rows |
| CA(28;2,489,3) | 29 | CA(27;2,436,3) |
| CA(30;2,1035,3) | 31 | CA(30;2,975,3), 60 columns at 30 rows |
| CA(31;2,1260,3) | 32 | CA(31;2,1252,3), 8 columns at 31 rows |
| CA(36;2,69,4) | 37 | CA(36;2,66,4) |
| CA(37;2,73,4) | 38 | CA(37;2,72,4) |
| CA(48;2,344,4) | 49 | CA(48;2,343,4) |
| CA(53;2,55,5) | 54 | CA(53;2,54,5) |
| CA(54;2,57,5) | 55 | CA(53;2,54,5) |
| CA(58;2,79,5) | 59 | CA(58;2,77,5) |
| CA(59;2,85,5) | 60 | CA(58;2,77,5) |
| CA(73;2,324,5) | 75 | CA(73;2,312,5), 12 columns at 73 rows |
| CA(74;2,334,5) | 75 | CA(73;2,312,5) |
| CA(109;2,93,7) | 110 | CA(109;2,91,7), `covarr extend`, the reducer alone |
| CA(119;2,113,7) | 121 | CA(115;2,109,7), the reducer alone |
| CA(120;2,115,7) | 121 | CA(117;2,111,7), `covarr extend`, the reducer alone |
| CA(122;2,129,7) | 125 | CA(121;2,128,7), the reducer alone |
| CA(123;2,133,7) | 127 | CA(121;2,128,7), `covarr extend`, the reducer alone |
| CA(124;2,134,7) | 127 | CA(121;2,128,7), the reducer alone |
| CA(125;2,137,7) | 128 | CA(121;2,128,7), `covarr extend`, the reducer alone |
| CA(126;2,139,7) | 128 | CA(121;2,128,7), `covarr extend`, the reducer alone |
| CA(127;2,142,7) | 128 | CA(127;2,135,7), 7 columns at 127 rows |
| CA(128;2,147,7) | 129 | CA(127;2,135,7), `covarr extend`, the reducer alone |
| CA(133;2,518,7) | 136 | CA(134;2,504,7), fewer rows than the start |
| CA(134;2,520,7) | 136 | CA(134;2,504,7), 16 columns at 134 rows |
| CA(135;2,524,7) | 136 | CA(134;2,504,7) |
| CA(136;2,525,7) | 139 | CA(133;2,502,7) |
| CA(137;2,527,7) | 139 | CA(134;2,504,7) |
| CA(138;2,530,7) | 139 | CA(133;2,502,7) |
| CA(141;2,536,7) | 142 | CA(133;2,502,7) |
| CA(143;2,603,7) | 145 | CA(143;2,568,7), 35 columns at 143 rows |
| CA(144;2,605,7) | 145 | CA(143;2,568,7) |
| CA(145;2,667,7) | 149 | CA(145;2,625,7), 42 columns at 145 rows |
| CA(146;2,670,7) | 149 | CA(145;2,625,7) |
| CA(147;2,672,7) | 149 | CA(145;2,625,7) |
| CA(148;2,675,7) | 149 | CA(145;2,625,7) |
| CA(151;2,744,7) | 155 | CA(151;2,693,7), 51 columns at 151 rows |
| CA(152;2,747,7) | 155 | CA(151;2,693,7) |
| CA(153;2,749,7) | 155 | CA(151;2,693,7) |
| CA(154;2,753,7) | 155 | CA(151;2,693,7) |
| CA(177;2,130,9) | 178 | CA(177;2,129,9) |
| CA(249;2,1323,9) | 256 | CA(252;2,1311,9), fewer rows than the start |
| CA(252;2,1324,9) | 256 | CA(254;2,1313,9), fewer rows than the start |
| CA(253;2,1326,9) | 256 | CA(252;2,1311,9) |
| CA(255;2,1327,9) | 256 | CA(250;2,1305,9) |
| CA(258;2,20,14) | 272 | CA(246;2,18,14), the reducer alone |
| CA(352;2,21,17) | 353 | CA(350;2,20,17), the reducer alone |
| CA(356;2,22,17) | 357 | CA(353;2,21,17) |
| CA(388;2,23,17) | 442 | CA(353;2,21,17), the reducer alone |
| CA(418;2,24,17) | 467 | CA(353;2,21,17), the reducer alone |
| CA(445;2,25,17) | 469 | CA(353;2,21,17), the reducer alone |
| CA(465;2,26,17) | 471 | CA(353;2,21,17), `covarr extend`, the reducer alone |
| CA(412;2,22,18) | 442 | CA(360;2,21,18), `covarr extend`, the reducer alone |
| CA(457;2,23,18) | 482 | CA(360;2,21,18), `covarr extend`, the reducer alone |
| CA(525;2,26,21) | 526 | CA(522;2,25,21) |

Every row of the table is the strongest entry for its size: a CA(N; 2, k, v)
also gives every smaller k, so CA(73;2,324,5) improves k = 313..324 from 75
to 73 and CA(74;2,334,5) k = 325..334 to 74. The largest gaps are at 17 and
18 symbols with 23 or 24 columns (22 for 18 symbols), where the table's
entry comes from a generic construction (adding a symbol to a smaller array,
projection, simulated annealing): extending the 21-column array one column
at a time is 25 to 53 rows smaller.

Not every start gives anything: with 10 symbols, one-step `covarr extend`
from the table's CA(116;2,12,10) reaches 120 rows at 13 columns, equal to the
table, and the next steps (and the starts at 136, 145, 220, 225, 228 rows)
land 4 to 13 rows above it. The same holds for the other large jumps in the
table: one column on CA(528;2,25,22) gives 649 rows (table 609), on
CA(624;2,27,24) 878 (713), on CA(288;2,19,16) 345 (337); a column on the
26-column 17-symbol array gives 490 (473), and on CA(457;2,23,18) 491, 490
after 1.5e8 more reducer moves (483). These arrays have no slack: the new column
leaves hundreds of (group, symbol) pairs uncovered. The search stopped on
2026-12-09 with several 7- to 9-symbol starts not yet run; `hunt/README.md`
has the scripts and the steps to resume it and turn results into records.
