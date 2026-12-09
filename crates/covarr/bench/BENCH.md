# covarr benchmark

39 instances: 25 uniform (t = 2, 3, 4), 10 mixed-level, 4 with forbidden
combinations. Every covarr run: `--time 60 --seed 1`, **one thread**, four
instances at a time on a 4-vCPU container (`research/covarr/bench/run_bench.sh`).
Re-check everything with `make verify` (certificates, gate, constraints) or
re-run with `make verify-full`.

## Gate 3 result

```
bench: 39 instances, 35 with a greedy baseline; geomean covarr/best-greedy = 0.781 (gate <= 0.90); vs lattice-engine = 0.912 (informational)
gate: benchmark passed
```

* covarr is at or below the best of IPOG-F, AETG and allpairspy on all 35
  instances that have one of them, and 21.9 % smaller in geometric mean.
* It is also at or below pict-engine and lattice-engine on every one of the
  39 instances (lattice-engine is the strongest baseline; covarr is 8.8 %
  smaller in geometric mean, equal on 9, smaller on 30).
* Every unconstrained number is a certificate in `catalog/bench/<id>.ca`
  (checked by both verifiers). Every constrained number is a TSV in
  `bench/constrained/<id>.tsv`, re-checked by the independent
  `tools/check_constrained.py`: 0 rows violate a constraint and every
  t-tuple that some valid row can contain is covered.

## Baselines

| tool | version / source | how it was run |
|---|---|---|
| IPOG-F | NIST ACTS tables (`research/covarr/baselines/nist_ipogf.tsv`, fetched by `fetch_nist.py`) | published sizes, uniform instances only |
| AETG | `research/covarr/bench/py_baselines.py`, AETG-style greedy (Phase 0 probe), 50 candidate rows per step for t = 2, 20 for t >= 3 | Python, same instances |
| allpairspy | allpairspy 2.5.1 (PyPI), t = 2 only | Python |
| pict-engine | crates.io `pict-engine =0.1.0` (Rust port of Microsoft PICT), C API | `research/covarr/bench/harness` |
| lattice-engine | crates.io `lattice-engine =0.1.0` | `research/covarr/bench/harness` |

The baseline tools live only in `research/covarr/bench/harness` (its own
`[workspace]`), so the covarr crate keeps zero dependencies.

## Table

Bold: covarr at or below every other tool.

| id | t | levels | constrained | IPOG-F | AETG | allpairspy | pict-engine | lattice-engine | covarr | covarr / best greedy | covarr / lattice |
|---|---|---|---|---|---|---|---|---|---|---|---|
| u2-13-3 | 2 | 3^13 | no | 20 | 20 | 17 | 20 | 15 | **15** | 0.882 | 1.000 |
| u2-20-3 | 2 | 3^20 | no | 21 | 21 | 21 | 22 | 18 | **17** | 0.810 | 0.944 |
| u2-50-3 | 2 | 3^50 | no | 26 | 27 | 27 | 28 | 22 | **21** | 0.808 | 0.955 |
| u2-100-3 | 2 | 3^100 | no | 30 | 32 | 29 | 33 | 25 | **24** | 0.828 | 0.960 |
| u2-200-2 | 2 | 2^200 | no | 15 | 18 | 17 | 18 | 11 | **11** | 0.733 | 1.000 |
| u2-10-4 | 2 | 4^10 | no | 29 | 30 | 31 | 30 | 25 | **24** | 0.828 | 0.960 |
| u2-30-4 | 2 | 4^30 | no | 41 | 41 | 43 | 43 | 35 | **34** | 0.829 | 0.971 |
| u2-100-4 | 2 | 4^100 | no | 52 | 57 | 58 | 57 | 47 | **43** | 0.827 | 0.915 |
| u2-10-5 | 2 | 5^10 | no | 45 | 44 | 47 | 46 | 39 | **37** | 0.841 | 0.949 |
| u2-30-5 | 2 | 5^30 | no | 63 | 63 | 63 | 66 | 55 | **45** | 0.714 | 0.818 |
| u2-20-6 | 2 | 6^20 | no | 79 | 78 | 83 | 83 | 71 | **68** | 0.872 | 0.958 |
| u3-12-3 | 3 | 3^12 | no | 71 | 67 | - | 75 | 63 | **45** | 0.672 | 0.714 |
| u3-20-3 | 3 | 3^20 | no | 92 | 90 | - | 95 | 79 | **75** | 0.833 | 0.949 |
| u3-30-3 | 3 | 3^30 | no | 106 | 106 | - | 110 | 96 | **93** | 0.877 | 0.969 |
| u3-16-2 | 3 | 2^16 | no | 22 | 23 | - | 23 | 18 | **18** | 0.818 | 1.000 |
| u3-20-2 | 3 | 2^20 | no | 25 | 26 | - | 25 | 21 | **18** | 0.720 | 0.857 |
| u3-50-2 | 3 | 2^50 | no | 36 | 38 | - | 40 | 31 | **30** | 0.833 | 0.968 |
| u3-10-4 | 3 | 4^10 | no | 155 | 149 | - | 156 | 140 | **112** | 0.752 | 0.800 |
| u3-20-4 | 3 | 4^20 | no | 215 | 212 | - | 224 | 200 | **127** | 0.599 | 0.635 |
| u3-10-5 | 3 | 5^10 | no | 299 | 287 | - | 308 | 277 | **225** | 0.784 | 0.812 |
| u4-13-2 | 4 | 2^13 | no | 49 | 48 | - | 53 | 34 | **32** | 0.667 | 0.941 |
| u4-20-2 | 4 | 2^20 | no | 65 | 61 | - | 67 | 56 | **39** | 0.639 | 0.696 |
| u4-30-2 | 4 | 2^30 | no | 80 | 76 | - | 81 | 71 | **58** | 0.763 | 0.817 |
| u4-10-3 | 4 | 3^10 | no | 228 | 220 | - | 230 | 200 | **159** | 0.723 | 0.795 |
| u4-15-3 | 4 | 3^15 | no | 302 | 288 | - | 314 | 280 | **237** | 0.823 | 0.846 |
| m2-a | 2 | 5^1 3^8 2^2 | no | - | 21 | 24 | 21 | 15 | **15** | 0.714 | 1.000 |
| m2-b | 2 | 7^1 6^1 5^1 4^5 3^8 2^3 | no | - | 54 | 42 | 50 | 42 | **42** | 1.000 | 1.000 |
| m2-c | 2 | 5^1 4^4 3^11 2^5 | no | - | 32 | 29 | 32 | 23 | **22** | 0.759 | 0.957 |
| m2-d | 2 | 6^1 5^1 4^6 3^8 2^3 | no | - | 39 | 37 | 39 | 30 | **30** | 0.811 | 1.000 |
| m2-e | 2 | 4^15 3^17 2^29 | no | - | 39 | 37 | 40 | 30 | **28** | 0.757 | 0.933 |
| m2-f | 2 | 4^1 3^39 2^35 | no | - | 29 | 27 | 30 | 22 | **21** | 0.778 | 0.955 |
| m3-a | 3 | 5^2 4^2 3^2 | no | - | 127 | - | 125 | 100 | **100** | 0.787 | 1.000 |
| m3-b | 3 | 10^1 6^2 4^3 3^1 | no | - | 394 | - | 376 | 360 | **360** | 0.914 | 1.000 |
| m3-c | 3 | 4^5 3^5 2^5 | no | - | 119 | - | 121 | 98 | **86** | 0.723 | 0.878 |
| m4-a | 4 | 3^4 2^6 | no | - | 109 | - | 109 | 83 | **81** | 0.743 | 0.976 |
| c2-disk | 2 | 7^1 7^1 2^1 3^1 8^1 2^1 | yes | - | - | - | 63 | 56 | **56** | - | 1.000 |
| c2-a | 2 | 3^20 | yes | - | - | - | 24 | 18 | **17** | - | 0.944 |
| c2-b | 2 | 4^5 3^10 2^10 | yes | - | - | - | - | 22 | **21** | - | 0.955 |
| c3-a | 3 | 3^6 2^8 | yes | - | - | - | 55 | 43 | **41** | - | 0.953 |

## Notes

* **pict-engine 0.1.0 aborts on c2-b** (the process dies, no output):
  `index out of bounds: the len is 300 but the index is 300` at
  `pict-engine-0.1.0/src/model.rs:698`, inside `Model::process_exclusions`
  during `Parameter::sort_combinations`, called through the C entry point
  `PictGenerate`, where the panic cannot unwind. The model is 25 parameters
  with 15 forbidden pairs and 3 forbidden triples
  (`bench/constrained/c2-b.model`). The harness runs each (instance, tool) in
  its own process so the rest of the table survives.
* **Optimal sizes.** m2-b (42 = 7 x 6) and m3-b (360 = 10 x 6 x 6) meet the
  trivial lower bound, as does c2-disk (56). u2-13-3 = 15 and u3-12-3 = 45
  match the published CAN(2,13,3) = 15 and best known CAN(3,14,3) <= 45
  (arXiv:2510.17596), so CAN(3,12,3) <= 45 as well.
* **Where the strength-3 and 4 gains come from** (the start source is in
  each certificate's first comment line).
  * Symbol-group search (`cyclic::search`, AGL(1,q) development plus
    constant rows, first 40 % of the time): u3-12-3 45 vs 63 for
    lattice-engine, u3-20-3 75 vs 79, u3-30-3 93 vs 96, u3-20-4 184 vs 200,
    u4-10-3 183 vs 200, u4-15-3 255 vs 280.
  * Algebraic constructions: u3-10-4 112 vs 140 and u3-10-5 225 vs 277
    (Roux doubling of Bush orthogonal arrays), u4-20-2 39 vs 56 (Hadamard(20)
    fold-over, 40 rows, then one row removed by annealing), u3-20-2 18 vs 21
    (Roux doubling of PB12).
* **Covering perfect hash families.** For strength 3 and up with a
  prime-power number of symbols, `covarr ca` tries a CPHF right after the
  greedy and algebraic starts (`cphf::construct`, a deterministic work
  budget of 3e7, well under a second here). It gives the start of u3-20-4
  (CPHF(2; 20, 4, 3), 127 rows, was 172: the best known size), u4-10-3
  (CPHF(2; 10, 3, 4) in Sherwood's affine form, 159, was 170) and u4-15-3
  (CPHF(3; 15, 3, 4), 237, was 255). On u3-30-3 its 99-row start shrinks
  the coset-union budget split, and the run ends at 93 (coset union, no row
  deleted in time) instead of 92.
* **Coset unions (since GAPS.md G3).** For strength 3 and up with a prime
  number of symbols, `covarr ca` first runs a portfolio of coset unions of
  balanced linear codes (`coset::portfolio`, tabu over the coset leaders,
  at most 15 % of the time). It gives the start of u4-13-2 (32 = CAN(4,13,2),
  was 34), u3-30-3 (93) and u3-50-2 (32, final 30, was 31); before the CPHF
  stage it also gave u4-10-3 (171, final 170).
* **Literature, honestly.** These are test-generation baselines, not the
  best known covering arrays. The best known sizes (Colbourn's tables as of
  November 2024 plus the living table that continues them) are in
  [`research/covarr/bounds.tsv`](../../../research/covarr/bounds.tsv). Of
  the 13 strength-3 and 4 instances it covers, covarr equals the best known
  size on 5 (u3-12-3 45, u3-20-2 18, u4-13-2 32 = CAN(4,13,2), u4-20-2 39,
  u3-20-4 127) and is above it on 8 (u3-16-2 18 vs 17, u3-50-2 30 vs 28,
  u4-30-2 58 vs 56, u3-10-4 112 vs 100, u4-10-3 159 vs 156, u3-30-3 93 vs
  79, u4-15-3 237 vs 219, u3-20-3 75 vs 59). `records.toml` lists nothing
  because nothing here is smaller.
* Wall-clock note: time-limited runs depend on machine speed; the fixed
  `--moves`/`--group-moves` budgets are deterministic (gate 5).
