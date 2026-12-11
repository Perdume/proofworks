# seqcov results

Machine: 4 vCPU Intel Xeon 2.3 GHz (AVX-512BW), 15 GB, rustc 1.97, kissat 4.0.4,
CaDiCaL 3.1.0, drat-trim (commit 2e3b2dc), all pinned by
`research/medianet/tools/build_solvers.sh`. Date: 2026-12-09. Brief:
`open-problems/OP-11-sequence-covering-arrays.md` (project files).

## 1. Question

SeqCAN(3, v) is the fewest orderings of v events such that every ordered choice of
3 distinct events appears, in that order, in one of them. The exact values for
v <= 10 are 6, 6, 7, 8, 8, 8, 9, 9 (v = 3..10; Brain et al. by ASP, Chee et al.
2013). For v = 11 only 9 <= SeqCAN(3, 11) <= 10 is known: is there a 9-row array
on 11 events? (Bounds and sources: [`research/seqcov/bounds.tsv`](../../research/seqcov/bounds.tsv).)

## 2. Verdict

**Not decided within the 4-hour budget.** No 9-row array was found, and the
search that would prove there is none was split into pieces whose cost was
measured: one half of the split (case B below) is about 80 CPU hours with DRAT
checks, and 361 of its 4,741 pieces were refuted with checked certificates; the other half (case A) is estimated at
thousands of CPU hours with this method. All evidence points to
SeqCAN(3, 11) = 10, but none of it is a proof.
A proof that no 9-row array exists for 11 events would settle
SeqCAN(3, v) = 10 for every 11 <= v <= 16 at once (10 rows suffice up to
v = 16, Chee et al. 2013).

| evidence | result |
|---|---|
| plain SAT (brief, 2026-12-09) | 4 solver configurations x 40 min, no answer |
| simulated annealing, 9 rows | 10 events: a full array in 9 to 70 s (3 of 4 seeds). 11 events: best 4 or 5 uncovered triples in every run (4 seeds x 5 min, 1 x 2 min; brief: 4 and 6) |
| large-neighbourhood search | from the best 11-event state (4 uncovered), keep row 0 and all but k rows, SAT-solve the k free rows: UNSAT for every choice with k = 3 (56), 4 (70) and 5 (56): no 9-row array shares 4 rows with it |
| case B: some pair splits 3/6 | 3 of 22 tight-pair positions fully refuted, 361 of 4,741 cubes, every one UNSAT with a DRAT proof drat-trim verified; none satisfiable (section 5) |
| case A: every pair splits 4/5 | not run to completion; a single 4-column cube took over 900 s, and its 37 five-column sub-cubes take about 5 min each |

## 3. Encoding

`research/seqcov/sca_cnf.py N v`: pair-order variables `x[r][a][b]` (a before b in row
r), two transitivity clauses per triple per row, and for every ordered triple a
selector per row that implies the two pair orders; every triple needs a selector.
Symmetry breaking: row 0 is the identity (relabel events) and rows 1..N-1 are
strictly increasing in lex order of their pair vectors (rows of a minimum array
are distinct). Each solution orbit keeps at most 18 representatives (which row
is the identity, times reversing every row).

Calibration on known answers (kissat, 4 jobs in parallel):

| instance | known | result |
|---|---|---|
| N = 9, v = 10 | SAT | model in seconds, decoded and verified |
| N = 8, v = 9 | UNSAT (SeqCAN(3,9) = 9) | UNSAT in 146 to 197 s; DRAT proof verified by drat-trim (`make verify-full`) |
| N = 7, v = 8 | UNSAT | 0.04 s |

## 4. Cubes on where event 0 sits

The first 10 entries of every row's lex vector say which events come after
event 0 in that row. `research/seqcov/cube_gen.cpp` enumerates these columns
under conditions every SCA(9; 3, v) meets (each pair is split at least 3/3,
any two columns meet in >= 2 rows, miss together in >= 2 rows, and neither
contains the other) and the lex order of the rows: 4, 20, 271, 5,619, 162,568
cubes for 1..5 columns.

On the calibration instance (N = 8, v = 9) 606 four-column cubes are all
refuted in 109 CPU-s (30 s wall), against 176 s for one kissat run.

On N = 9, v = 11, eight random four-column cubes: 0.04, 3.4, 3.6, 6.7 and 267 s,
three still open after 520 s. The same eight cubes for **v = 10** split the same
way: the four easy ones are UNSAT already for 10 events, the four hard ones have
10-event solutions. The hard part is exactly "a 9-row array for 10 events that
does not extend to an 11th".

## 5. Case split by pair balance

In a 9-row array every pair {a, b} has a before b in k rows with 3 <= k <= 6
(three orders of {a, b, c} put a first, three put b first).

**Case B (a tight pair, k = 3 or 6).** In the 3 rows with a before b, every
other event c must sit once before a, once between and once after b (the
orders cab, acb, abc need three distinct rows). Canonical form
(`sca_cnf.py --tight I J --tight-first`): row 0 is one of those three rows,
relabelled to the identity, so the pair is (i, j) with i < j; rows 1 and 2 are
the other two; rows 3..8 are lex sorted. Row 0 and the orientation are chosen so
that i = |events before a in row 0| is the smallest of the six region sizes
"before a" and "after b" over the three rows, so i <= 3 and j <= 10 - i.
`case_b_cubes.py` then fixes, for each of the 9 other events, which of its two
remaining regions it takes in row 1 (row 2 gets the last): 22 cases (i, j), 4,741
cubes, sampled at 6 to 62 s each.

Run of 2026-12-09 (kissat 4.0.4 with DRAT output, then drat-trim on every
proof, 3 workers on 4 vCPU, 600 s cap per cube, stopped at 17:43 UTC;
resumed 2026-12-11 07:55 UTC with the same pinned tools and a 1,800 s cap,
stopped on request at 07:58 UTC after 20 more cubes of (2, 6)):

| case (i, j) | cubes | refuted (DRAT checked) | open | seconds (kissat + drat-trim) |
|---|---|---|---|---|
| (3, 7) | 28 | 28 | 0 | 1,783 |
| (2, 5) | 86 | 86 | 0 | 5,856 |
| (1, 3) | 127 | 127 | 0 | 7,757 |
| (2, 6) | 146 | 120 | 26 | 7,213 |
| 18 others | 4,354 | 0 | 4,354 | - |
| **total** | **4,741** | **361** | **4,380** | 22,609 |

No cube hit the 600 s cap and none was satisfiable. Per cube: 27 s kissat and
36 s drat-trim on average. Hashes of each case's CNF and cube file:
`research/seqcov/certs/caseB.tsv`; per-cube status, times and DRAT proof hashes:
`research/seqcov/certs/caseB_run.log` (proofs deleted after checking).
`make verify-full` regenerates case (3, 7), checks both hashes and re-proves
its 28 cubes with DRAT (`CASES=all research/seqcov/certify.sh` does all three
finished cases, about 4 CPU hours). Three cubes of (2, 6) were interrupted
mid-check when the run was stopped and were re-run to completion before the
table was written.

**Case A (every pair 4/5).** Every 10-event array sampled (8 found by SAT,
3 by annealing) is of this kind, although tight 10-event arrays exist
(`--tight 0 1` on v = 10 is SAT in 12 s). With 4/5 splits every triple's 9 rows
show its 6 orders as 2,2,2,1,1,1 (the doubled orders not all on one side of
any pair) or 3,2,1,1,1,1 (the 3 and the 2 are reverses of each other). Adding
the 4/5 cardinality constraints does not make the hard cubes easy: cube 4480
stayed open for 900 s, and one of its 37 five-column sub-cubes took 284 s. At
2,958 balanced four-column cubes, case A is in the thousands of CPU hours with
this split.

## 6. What a longer run needs

1. Case B: `research/seqcov/run_cubes.sh` is resumable; the job list is every
   line of every `b_<i>_<j>.cubes`. At the measured 63 s per cube the 4,380
   open cubes are about 77 CPU hours with DRAT checks (33 without).
2. Case A needs a better idea than column cubes, for example a canonical choice
   of the identity row that cuts the 18 symmetric copies, or a lemma proved on
   10 events that every extension must break.
3. For the SAT side, longer annealing plus the large-neighbourhood search on
   many independent best states.

## 7. Upper bounds

`research/seqcov/sca_anneal.cpp` (insertion moves, Metropolis, periodic reheats)
reaches the best size in Chee et al. 2013 Table 5.1 for every t = 3,
3 <= v <= 30 except v = 16 (11 rows, published 10). Those arrays are the catalog
(`catalog/t3/`). One row below the published bound (`SCA_WRITE_BEST=1
research/seqcov/anneal N v SECONDS SEED 1.0 OUT`, log in
[`research/seqcov/records.log`](../../research/seqcov/records.log)):

| v | Chee et al. 2013 | tried | result | time to full coverage |
|---|---|---|---|---|
| 17 | 11 | 10 | not reached: best 16 and 10 uncovered triples (seeds 1, 2, 300 s each) | - |
| 18 | 12 | 11 | **SCA(11; 3, 18)**, seeds 1 and 2 | 103 s, 13 s |
| 19 | 12 | 11 | **SCA(11; 3, 19)** | 277 s |
| 20 | 12 | 11 | not reached: 6, 6 and 4 uncovered (seeds 1, 2 at 300 s; seed 3 at 600 s) | - |
| 23 | 13 | 12 | **SCA(12; 3, 23)** | 40 s |
| 24 | 13 | 12 | **SCA(12; 3, 24)** | 221 s |
| 25 | 14 | 12 | not reached: 2 uncovered (seeds 1, 2) | - |
| 25 | 14 | 13 | **SCA(13; 3, 25)** | 18 s |
| 26 | 14 | 13 | **SCA(13; 3, 26)** | 12 s |
| 27 | 14 | 13 | **SCA(13; 3, 27)** | 45 s |
| 28 | 14 | 13 | **SCA(13; 3, 28)** | 294 s |
| 29 | 14 | 13 | not reached: 6, 7 and 2 uncovered (seeds 1, 2 at 300 s; seed 3 at 600 s) | - |

v = 16 with 10 rows (the published size; the catalog has 11) was not reached
either: 6 uncovered triples with seeds 3 and 4 at 300 s each. v = 40 with 15
rows was dropped once the product construction (40, 15) in Colbourn's 2014 talk
turned out to give that size already.
Each array found is stored in `catalog/t3/v<v>.sca`, passes `seqcov verify` and
the independent `tools/verify_sca.py` (`make verify` runs both), and is a
`[[candidate]]` in [`records.toml`](records.toml). Re-check one with
`python3 tools/verify_sca.py catalog/t3/v18.sca`.

None of these is a record claim. Torres-Jimenez, Ramirez-Acuna, Acevedo-Juarez
and Avila-George 2022 ("New upper bounds for sequence covering arrays using a
3-stage approach", Expert Syst. Appl. 207:118022) improved published SCA upper
bounds, and its table could not be read (paywalled; a web search on 2026-12-09
found no open copy and no later paper quoting its t = 3 values). It may already
list these sizes or smaller ones. Comparing with that table is the one step
between these candidates and a record.

For comparison, the NIST construction quoted by Brain et al. (Kuhn et al.) uses
14 rows at v = 10, 16 at v = 12 and 22 at v = 20; `seqcov gen` with no catalog
gives 10, 10 and 12 at the default budget, and the catalog gives 9, 10 and 12.

## 8. Strength 4

SeqCAN(4, v) = 24 = 4! exactly for v <= 6 (Chee et al. 2013); the catalog
holds such arrays. For v = 7 the best lower bound we found is 26 (Gentle,
Horsley, Wanless 2025, Des. Codes Cryptogr. 93:5257-5269, which also cites the
nonexistence of SCA(24; 4, 7)). For upper bounds we read Chee et al. 2013
Table 5.2 and the post-optimization table of Colbourn's 2014 Monash talk (with
P. Murray): 36, 41, 46, 51 for v = 7..10, 62 for 13 and 67 for 15.

`seqcov gen -t 4 --no-catalog` (greedy insertion, then delete-and-repair by
annealing; deterministic for a seed and move budget) gives:

| v | best read | seqcov | seeds tried | moves | seconds per run |
|---|---|---|---|---|---|
| 7 | 36 | **32** | 23 (sizes 32 x2, 33 x5, 34 x7, 35 x3, 36 x6) | 8M (seed 1: 2M) | 15 |
| 8 | 41 | 41 | 3 | 8M | 20 |
| 9 | 46 | 46 | 2 | 4M | 14 |
| 10 | 51 | **50** | 2 | 4M | 18 |
| 11 | 60 | **54** | 2 | 4M | 24 |
| 12 | 62 (from v = 13) | **59** | 2 | 4M | 31 |
| 13 | 62 | 62 | 1 | 4M | 38 |
| 14 | 67 (from v = 15) | **65** | 1 | 4M | 46 |
| 15 | 67 | 67 | 3 | 4M, 8M | 59 to 119 |
| 16 | 80 | **71** | 2 | 8M | 145 |

The six bold sizes are `[[candidate]]` entries in `records.toml` for the same
reason as section 7: Torres-Jimenez et al. 2022 was not read, and the spread of
the v = 7 runs (32 to 36) suggests that a dedicated search improves on all of
these, so smaller published values would not be a surprise. Every array is in
`catalog/t4/` with the command that rebuilds it, for example
`seqcov gen -t 4 --count 7 --moves 8000000 --seed 7 --no-catalog`.

A direct SAT attempt on SCA(31; 4, 7) and SCA(30; 4, 7) (`sca_cnf.py 31 7 --t 4`,
25,389 variables, 79,009 clauses) gave no answer in 300 s each with kissat, so
SeqCAN(4, 7) is only known to lie in [26, 32] after this run.
