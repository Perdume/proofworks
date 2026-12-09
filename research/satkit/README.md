# research/satkit

Oracles and workloads for `crates/satkit`.

| File | What it is |
|---|---|
| `SOURCES.sha256` | Pinned SATLIB archives and drat-trim source (verify-full fails on drift) |
| `satlib_full.sh` | verify-full: 4,020 SATLIB instances solved, models checked by `check_models.py`, UNSAT proofs by drat-trim built from source |
| `check_models.py` | Independent model checker (reads the CNF and the `v` lines, nothing from satkit) |
| `roster_cnf.py` | The round-4 roster probe (`research/nondev/probes4/p13_roster.py`) written out as CNF, plus the understaffed month as CNF (`tight`, open for CDCL: a counting argument) and as WCNF (headcount on two-way totalizer outputs) |
| `wasmbench/` | Minimal wasm32 export harness and `bench.mjs`: the roster solved in node, timed next to the native CLI |

Measured on this environment (4 vCPU), 2026-12-09:

| Workload | Result |
|---|---|
| SATLIB uf/uuf50, uf/uuf100 (4,000) + 20 of uf/uuf250 | all answers right; 2,010 models checked; 2,010 proofs verified by drat-trim; about 75 s in total, slowest uuf250-09 3.9 s |
| Roster probe CNF (79,050 vars, 159,641 clauses) | native 0.12 s with parsing, 353 conflicts, 34 MB peak RSS; wasm32 in node 0.16 s |
| Understaffed roster WCNF, 4 s limit | first roster cost 958, best 603 (53 nurse-shifts short, floor 45), native and wasm alike |
| Understaffed roster as CNF (`tight`) | unknown after 30 s (836,512 conflicts): pigeonhole-style counting |
| uuf250 (8) vs MiniSat 2.2 | satkit 1.6-2.5 s, MiniSat 1.9-4.2 s |
