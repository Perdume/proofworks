# research/seqcov

Search, certificate and bound tooling behind `crates/seqcov` and the question
"is SeqCAN(3, 11) 9 or 10?". Results: [crates/seqcov/RESULTS.md](../../crates/seqcov/RESULTS.md).

| path | what |
|---|---|
| `sca_cnf.py` | CNF for "SCA(N; t, v) exists": pair-order variables, transitivity, coverage selectors; row 0 = identity, rows lex sorted. Options: `--balanced` (case A), `--tight I J [--tight-first]` (case B), `--lex none` (for LNS), `--card K` |
| `sca_check.py` | decode a solver model into rows; verify rows (Python) |
| `sca_anneal.cpp` | simulated annealing for SCA(N; 3, v), O(v^2) per move; `SCA_WRITE_BEST=1` saves the best state |
| `lns.py` | large-neighbourhood search: keep all but k rows of an annealing state, SAT-solve the k free rows (pysat, CaDiCaL 1.9.5) |
| `cube_gen.cpp`, `raw2cube.py` | cubes on "which events come after event 0" columns (necessary conditions + lex order) |
| `case_b_cubes.py` | region cubes for case B (a pair split 3/6) |
| `cube_cover_cnf.py` | F plus the negation of every cube, to check a cube list is complete by SAT |
| `run_cubes.sh` | resumable parallel cube runner, optional DRAT proof + drat-trim check per cube |
| `caseb_status.py` | summary of a case-B run (hashes, refuted, open, seconds) |
| `certify.sh` | `make verify-full`: SeqCAN(3,9) >= 9 and the finished case-B pieces, re-derived with DRAT |
| `certs/` | CNF and cube hashes of the certificates, case-B progress (`caseB.tsv`) |
| `collect_solutions.py`, `analyze.py` | sample 10-event 9-row arrays; pair splits and triple patterns |
| `bounds.tsv` | published lower and upper bounds for t = 3 (v <= 90) and t = 4 (v <= 40), sources, check date |
| `catalog.log`, `catalog_summary.txt` | annealing runs that produced `crates/seqcov/catalog/t3/` |
| `records.log` | annealing one row below the Chee et al. 2013 bounds (v = 16..40); the arrays found are `[[candidate]]` entries in `crates/seqcov/records.toml` |

## Reproduce

```sh
research/medianet/tools/build_solvers.sh                  # kissat, cadical, drat-trim in /tmp
pip install python-sat                                    # lns.py, collect_solutions.py
g++ -O3 -march=native -o /tmp/anneal research/seqcov/sca_anneal.cpp
/tmp/anneal 9 10 120 1 1.0 /tmp/sca10.rows                # 9 rows, 10 events, usually < 1 min
SCA_WRITE_BEST=1 /tmp/anneal 9 11 120 21 1.0 /tmp/best11.rows
python3 research/seqcov/sca_cnf.py 9 11 --lex none -o /tmp/n9v11_nolex.cnf
python3 research/seqcov/lns.py /tmp/n9v11_nolex.cnf /tmp/best11.rows 4

# case B, one tight-pair position, every cube with a DRAT check
python3 research/seqcov/sca_cnf.py 9 11 --tight 3 7 --tight-first -o /tmp/b_3_7.cnf
python3 research/seqcov/case_b_cubes.py /tmp/b_3_7.cnf.map 3 7 /tmp/b_3_7.cubes
for k in $(seq 1 28); do echo "/tmp/b_3_7.cnf /tmp/b_3_7.cubes $k"; done > /tmp/jobs
research/seqcov/run_cubes.sh /tmp/jobs /tmp/log 4 3600 /tmp

# one row below the published bound, e.g. SCA(11; 3, 18)
SCA_WRITE_BEST=1 /tmp/anneal 11 18 300 1 1.0 /tmp/v18.rows
python3 crates/seqcov/tools/verify_sca.py /tmp/v18.rows
```
