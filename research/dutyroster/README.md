# dutyroster research notes

## Fixtures

`make_fixtures.py` writes the three wards in `crates/dutyroster/tests/data` (January 2027,
D/E/N, made-up names): enough (20 nurses), tight (16), short (12, 68 shifts over capacity).

## Restarts (2026-12-09)

`seatplan` found that satkit's default Glucose restarts never fired in 100,000 conflicts on
an unconstrained 12-student class and moved to Luby. Does the roster search hit the same
stall? `cargo run --release -p dutyroster --example restarts` (4 vCPU):

Single SAT calls (100,000-conflict cap): first roster (hard clauses), "no shortfall" (hard +
soft clauses of weight >= 60 as hard), "perfect" (every soft clause hard).

| ward | call | Glucose | Luby |
|---|---|---|---|
| enough | first roster | SAT, 117 conflicts, 1 restart, 41 ms | SAT, 142 conflicts, 1 restart, 35 ms |
| enough | no shortfall | SAT, 276 conflicts, 0 restarts, 36 ms | SAT, 230 conflicts, 2 restarts, 34 ms |
| enough | perfect | UNSAT, 15,311 conflicts, 19 restarts, 192 ms | UNSAT, 15,886 conflicts, 61 restarts, 223 ms |
| tight | first roster | SAT, 68 conflicts, 27 ms | SAT, 68 conflicts, 24 ms |
| tight | no shortfall / perfect | UNSAT in 11 / 100 conflicts | same |
| short | first roster | SAT, 71 conflicts, 13 ms | same |
| short | no shortfall / perfect | UNSAT in 21 / 6 conflicts | same |

Linear search for 10 s (SAT, then "fewer violated soft clauses than that", unit weights,
100,000-conflict cap per call), the long run of calls where a policy that never fires would
stall:

| ward | Glucose | Luby |
|---|---|---|
| enough | 49 steps, 6 violated, 199,846 conflicts, 798 restarts (250 per restart) | 51 steps, 6 violated, 111,373 conflicts, 291 restarts (383 per restart) |
| tight | 55 steps, 19 violated, 83,079 conflicts, 672 restarts (124 per restart) | 57 steps, 16 violated, 153,544 conflicts, 411 restarts (374 per restart) |
| short | 39 steps, 132 violated, 136,397 conflicts, 1,161 restarts (117 per restart) | 27 steps, 140 violated, 109,193 conflicts, 285 restarts (383 per restart) |

Glucose restarts steadily on roster instances (their learned clauses' LBD varies, unlike the
seating model's), and neither policy is better on all three wards. The product keeps
satkit's default; `satkit::maxsat::Options` has no restart setting anyway, so switching would
need one there first.
