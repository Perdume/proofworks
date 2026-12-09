# seatplan research notes

`make_fixtures.py` writes the class-list fixtures in `apps/seatplan/tests/fixtures/`
(an `.xlsx` saved by openpyxl, a CP949 CSV, a pasted TSV, one name a line).

## Out-of-budget cases in the long gate (2026-12-09)

`make -C crates/seatplan long` runs 100,000 tiny classes and 4,000 random ones
(generator seed 42). The first run left 3 of the 4,000 random classes without an
answer after 100,000 conflicts. Running 4,000 more from seeds 7 and 1234
(`SEATPLAN_SEED=7 SEATPLAN_RANDOM=4000 cargo test --release -p seatplan --test gate
random_classes_checked`) found 3 more and one clash whose proof did not finish in
its budget. Two causes:

1. **"빈자리는 뒤쪽" is a pigeonhole.** With 34 students and 40 seats the front 33 seats
   must all be taken, so only one student may sit in the back zone. A fixed back seat
   plus a "짝으로" partner puts two there: unsatisfiable, but the solver must refute
   "33 seats from 32 students", which CDCL cannot do in reasonable time. The model now
   adds the implied count, "at most n − |front| students in the back zone" (a
   sequential counter behind the same selector), and the clash is found by
   propagation (cases 1826 and 3798, seed 42).

2. **Glucose restarts never fired.** Case 3084 (seed 7) is 12 students in 46 seats
   with no rule at all. Dumped as DIMACS (`SEATPLAN_DUMP=DIR` writes each
   out-of-budget case) and given to `satkit solve --stats`:

   | instance | restarts | conflicts | restarts fired | time |
   |---|---|---:|---:|---:|
   | seats, 12 in 46, no rule (1,598 vars) | Glucose (default) | 102,741 | 0 | 6.7 s |
   | | Luby | 101 | 1 | 0.004 s |
   | groups, 34 in 13 groups, balance (16,887 vars) | Glucose (default) | 137,643 | 1 | 6.0 s |
   | | Luby | 207 | 2 | 0.016 s |

   The learned clauses on these models have uniformly high LBD, so "the last 50 are
   worse than average" never holds and the solver stays on one bad branch. seatplan
   now builds its solvers with `Restarts::Luby` (`solve::solver`).

After both changes:

| run | placed | clashes | out of budget | time (4 vCPU) |
|---|---:|---:|---:|---:|
| long gate (seed 42: 100,000 tiny + 4,000 random) | 3,008 | 992 | 0 | 44 s (was 178 s) |
| seed 7, 4,000 random | 3,039 | 961 | 0 | |
| seed 1234, 4,000 random | 3,000 | 1,000 | 0 | |
| seed 99, 4,000 random | 3,038 | 962 | 0 | |
| seed 2026, 4,000 random | 2,965 | 1,035 | 0 | |

MaxSAT (`satkit::maxsat`) takes no solver configuration, so the optimisation phase
still uses Glucose restarts; when it finds nothing better in its budget the page keeps
the SAT phase's arrangement and says it is the best found, not the best possible.
