# Upper-bound search logs (OP-13)

Every run of `examples/hunt.rs` (simulated annealing with restarts, one thread) made for
the records, including the ones that ran out of time. One line per run:
`hunt <levels> t=2 rows=<N>: <seconds>, <moves> (<rate>), <restarts>, best cost <c>`;
best cost 0 means an array was found, otherwise the cost is the number of uncovered
interactions (weight 2) plus the number of shared row sets left at the best point.
Timestamps are UTC, 2026-12-09, 4 vCPU (other searches ran at the same time, so the move
rates vary).

| file | driver | what |
|---|---|---|
| `hunt-*.log` | `examples/hunt.rs` by hand | first binary records (k = 14..19) and the failed tries below them |
| `maxk-*.txt` | `hunt_maxk.sh` (240 or 300 s per try, seeds 31..33; the certificate comments give each command) | for N = 15..18, the largest k found (k = 21 at 16 rows, k = 25 at 17, k = 29 at 18) |
| `down-*.txt` | `hunt_down.sh ... 120 51 2^30:20 2^40:23 2^50:25 2^100:30` | k = 30, 40, 50, 100, descending N until a 120 s run fails |
| `down3-*.txt`, `down4-*.txt` | `hunt_down.sh ... 600 61` and `... 600 62` | k = 22 below 16, and ternary k = 7..13 below the 2020 sizes (down3 was stopped after k = 10 because down4 had done k = 11..13) |
| `down5..8-*.txt` | `hunt_down.sh ... 1200 63..66` | second tries, 1,200 s each, at the sizes where a 120 s or 600 s run had ended at cost 1..3: found 2^30 at 18 and 3^8 at 22 |
| `hunt-k13n12.log` | `examples/hunt.rs 2^13 2 12 300 1 7 ...` | k = 13, 12 rows, then open: best cost 15 (no such array exists, RESULTS.md section 5) |

The certificates are in `crates/locarr/catalog/records/` (records) and
`crates/locarr/catalog/upper/` (arrays for k = 24..29, where no published size was found);
`crates/locarr/records.toml` lists the records and `make verify.locarr` re-checks them.
