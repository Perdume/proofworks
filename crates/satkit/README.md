# satkit

SAT and MaxSAT without dependencies, `no_std`, `forbid(unsafe_code)`, builds for wasm32.
Every answer can be checked by someone who does not trust the solver: a SAT answer comes
with a model, an UNSAT answer with a DRAT proof that `drat-trim` (or satkit's own checker)
replays to the empty clause.

satkit is the engine behind the 안올림 (Anollim) duty roster and seating tools: "find an
arrangement that meets every rule", in the browser, without uploading the roster. When no
arrangement meets every rule (a ward short of nurses), MaxSAT still returns the best roster
found within the time limit and lists the rules it breaks.

```rust
use satkit::{Solver, Status, lits};

let mut s = Solver::new();
s.add_clause(&lits(&[1, 2]));
s.add_clause(&lits(&[-1, 2]));
s.add_clause(&lits(&[-2, 3]));
assert_eq!(s.solve(), Status::Sat);
assert_eq!(s.model_value(lits(&[3])[0]), Some(true));

// Assumptions hold for one call; on UNSAT the failed ones are the reason.
assert_eq!(s.solve_with(&lits(&[-3, 1])), Status::Unsat);
assert_eq!(s.failed_assumptions(), &lits(&[-3])[..]);
```

```rust
use satkit::maxsat::{self, Hooks, Options, Outcome};
use satkit::{Wcnf, lits};

let mut w = Wcnf::new();
w.add_hard(&lits(&[1, 2]));          // at least one of the two works Monday
w.add_soft(&lits(&[-1]), 4);         // 1 asked for Monday off (weight 4)
w.add_soft(&lits(&[-2]), 2);         // 2 asked for Monday off (weight 2)
let mut stop = || false;             // in the browser: performance.now() past a deadline
let r = maxsat::solve(&w, &Options::default(), &mut Hooks { terminate: Some(&mut stop), improved: None });
assert_eq!((r.outcome, r.cost, r.violated), (Outcome::Optimum, Some(2), vec![1]));
```

## What is in it

| Module | What it does |
|---|---|
| `solver` | CDCL: two watched literals (binary clauses apart, blocking literals), first-UIP learning with recursive minimization, EVSIDS with phase saving, Glucose restarts (or Luby), learned clauses kept in three LBD tiers, level-0 simplification, assumptions and incremental clauses, failed assumptions (UNSAT cores), conflict/propagation budgets and a terminate callback |
| `proof`, `check` | DRAT proof logging (text or drat-trim binary) of every learned, strengthened and deleted clause; `check_drat` replays a proof (RUP) and must reach the empty clause; `check_model` |
| `encode` | at most / at least / exactly k (sequential counter), at-most-one, a totalizer that can be asked for any bound later and extended on demand (both directions), pseudo-Boolean `Σ wᵢ·lᵢ ≤ / ≥ / = k` (reduced BDD with interval memo), and `Guarded` to make any constraint conditional on a literal |
| `maxsat` | weighted partial MaxSAT, anytime: `Linear` (default) is SAT-UNSAT search by weight class on totalizers, exact when weights are lexicographic and handed to OLL otherwise; `Oll` is core-guided OLL with stratification, hardening and core trimming. Stopped early, both return the best solution, its violated soft clauses and a lower bound |
| `dimacs` | CNF and WCNF (2022 `h` format and the old `p wcnf ... top` format) in and out, model lines, SATLIB's `%` end marker; header counts are never trusted for allocation |

## How to check an UNSAT proof (UNSAT 증명 확인하는 법)

An UNSAT answer is only as good as its proof. Write one and check it with a tool that did not
produce it:

```console
$ satkit solve --proof uuf50-01.drat uuf50-01.cnf      # SATLIB uuf50-218 instance 1
s UNSATISFIABLE
$ satkit check uuf50-01.cnf uuf50-01.drat              # satkit's own checker (RUP), separate code
c 66 lemmas, 32 deletions (0 ignored), refuted at step 97
s VERIFIED
$ git clone https://github.com/marijnheule/drat-trim && gcc -O2 -o drat-trim drat-trim/drat-trim.c
$ ./drat-trim uuf50-01.cnf uuf50-01.drat               # the reference checker
s VERIFIED
```

`--binary-proof` writes drat-trim's binary format (about a third of the size; drat-trim
detects it). In a program, `Solver::record_proof(DratFormat::Binary)` keeps the proof in
memory and `check_drat(&cnf, &proof.bytes)` replays it, which is how a browser page can show
"impossible, and here is the proof" without a server. What the check establishes: every
clause the solver learned follows from the input by unit propagation, and so does the empty
clause; so the input has no solution. It says nothing about whether the CNF says what you
meant: check the encoding separately (the roster test reads the schedule back and checks
the rules directly).

A model is checked the same way: `satkit model problem.cnf answer.txt`, or `check_model`.

## How it is checked

`make verify` (no network, about 30 s on 4 vCPU warm):

- **100,000 random formulas against enumeration.** 1 to 16 variables around the 3-SAT
  threshold, random solver configurations (Luby or Glucose restarts, clause database
  reduction every few conflicts so garbage collection runs on tiny inputs): every answer
  equals exhaustive enumeration, every model satisfies every clause, every UNSAT answer's DRAT
  proof replays to the empty clause (51,856 proofs). Plus 60,000 calls under random
  assumptions (each failed-assumption set confirmed unsatisfiable by enumeration), 5,000
  incremental sequences (clauses added between calls, every intermediate answer checked) and
  300 threshold formulas of 20 to 60 variables under two configurations.
- **SATLIB sample.** 28 uniform random 3-SAT instances (uf/uuf 50, 100 and 250, committed):
  models checked, proofs replayed.
- **Encodings, exhaustively.** Every encoder against every assignment of up to 9 inputs for
  every bound (158,000 assignments, 600 random pseudo-Boolean constraints with weights up to
  1,000, repeated and opposite literals, zero weights).
- **MaxSAT against enumeration.** 5,000 random weighted instances (unweighted, few weights,
  lexicographic, diverse up to 10⁶; empty soft clauses; unsatisfiable hard parts) under four
  settings (linear, linear with speculative steps, OLL, OLL without stratification): the
  optimum, the lower bound, the model's cost and the violated list all match. With
  `Options::hint` set to a random assignment that keeps the hard clauses (3,000 instances),
  the first solution reported is the hint and the optimum is unchanged.
- **Formats and checker.** DIMACS/WCNF/DRAT shapes, round trips, 100,000 mutated inputs
  through every parser without a panic; 30,000 random proofs where the checker never accepts
  one for a satisfiable formula; tampered solver proofs rejected.
- **Roster.** The round-4 probe (25 nurses × 31 days × 4 shifts, 79,050 variables, 159,641
  clauses) solved in about 0.1 s, the schedule checked by a rule checker that reads the
  schedule, not the clauses. An understaffed month (620 nurse-shifts needed, 575 possible)
  as MaxSAT for 4 s: a roster that keeps every hard rule, 53 nurse-shifts short against a
  floor of 45, and the reported empty slots equal the shortfall counted from the schedule.
- **Memory.** Peak RSS of `satkit solve` on the roster CNF: 34 MB.

`make verify-full` (network once, pinned by SHA-256 in `research/satkit/SOURCES.sha256`):

- SATLIB uf50, uuf50, uf100, uuf100 (1,000 each) and the first 10 of uf250 and uuf250: all
  4,020 answers right, all 2,010 models checked by an independent Python script, all 2,010
  UNSAT proofs verified by drat-trim built from source (about 75 s).
- The roster in node through wasm32 (`research/satkit/wasmbench`): probe CNF 0.16 s
  (native CLI 0.12 s, parsing included); the understaffed MaxSAT reaches the same cost in the
  same 4 s.

Speed, for scale (8 uuf250 and 8 uf250 instances, one core): on the unsatisfiable ones satkit
took 1.6 to 2.5 s each where MiniSat 2.2 took 1.9 to 4.2 s; on the satisfiable ones it was
sometimes faster, sometimes slower (0.006 to 3.3 s against 0.013 to 3.0 s).

## Command line

```console
$ satkit solve --stats problem.cnf                  # exit 10 SAT, 20 UNSAT, 0 unknown
$ satkit solve --proof p.drat --binary-proof problem.cnf
$ satkit solve --assume "3 -7" problem.cnf          # prints `c failed ...` on UNSAT
$ satkit solve --time 10 problem.cnf                # `s UNKNOWN` when the time runs out
$ satkit check problem.cnf p.drat                   # exit 0 verified, 1 not
$ satkit model problem.cnf answer.txt
$ satkit maxsat --time 30 roster.wcnf               # o COST lines, then s OPTIMUM FOUND /
                                                    # s SATISFIABLE (best so far) + c lower bound
```

## For model builders (rosters, seating)

- Write headcounts and other soft limits on **both-direction totalizer outputs**
  (`Totalizer::new(.., both = true)`, soft unit clause on `outputs()[j]`). With a
  one-directional counter the solver may leave a "slot" false while the shift is staffed, so
  the violated list overstates the shortfall; with outputs that are equivalent to the count
  the list is exactly the shortfall (the roster test checks this).
- Give MaxSAT a deadline through `Hooks::terminate` (in wasm, import `performance.now()`), and
  show progress through `Hooks::improved`. The default `Linear` algorithm improves the best
  roster steadily (first roster 958, 603 after 4 s on the understaffed month); `Oll` proves optimality
  faster when conflicts are local but on that month sits on its first core without improving
  the first roster.
- To re-solve part of a known solution (large-neighbourhood search: fix most of it with unit
  clauses, free the rest), pass the solution as `Options::hint`: the first solution is the
  hint itself, so the time goes into finding better ones. On a 240-student block plan
  ([`blockplan`](../blockplan)) the same 30-second search leaves 8 to 10 choices out with the
  hint and 16 to 19 without.
- Infeasibility that is a counting argument (more shifts needed than nurses can work) is
  exponentially hard for any CDCL solver to prove: a 25-nurse month with 20 required per day
  is still open after 30 s. Check capacity arithmetic in the model before calling the solver,
  and use MaxSAT so the user gets a roster either way.

## Limits

- `check_drat` checks RUP steps only (all a satkit proof contains). Proofs from other solvers
  that use RAT steps need drat-trim.
- MaxSAT optimality is proven by the algorithm (a final UNSAT call or the meeting of bounds),
  not certified by a proof file.
- Memory is about 130 bytes per variable plus the clauses; variables are capped at
  2²⁴ − 1, and a DIMACS header that declares millions of unused variables allocates nothing.
- No preprocessing (variable elimination, vivification) and no inprocessing: hard industrial
  instances are better served by kissat or CaDiCaL.
