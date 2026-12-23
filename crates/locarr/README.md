# locarr

Zero-dependency **locating arrays**: test suites whose pass/fail results alone
name the interaction that broke the system.

A pairwise (covering-array) suite makes sure every pair of factor values is
tested; when a test fails you still have to work out which pair was to blame.
In a `(1̄, 2)`-locating array every pair of values appears in a **different set
of tests**, so the set of failing tests points at exactly one pair:

```text
$ locarr gen --factors 'os=linux|mac|win,browser=chrome|firefox|safari,db=pg|mysql,cache=on|off,lang=ko|en' -o suite.csv
locarr: (1bar,2) locating array, 13 rows for 5 factors (3^2 2^3), lower bound 11, 0.8s
$ # run the 13 tests, write pass/fail per line
$ locarr locate suite.csv results.txt
failing tests: 2 of 13 (2, 10)
cause: os=win db=mysql
```

- **Generator.** Simulated annealing over the array with an exact incremental
  cost (uncovered interactions + interactions that share their row set),
  repair moves aimed at violated interactions, then row deletion. Mixed
  alphabets, any strength `t` (1..8), `(1̄, t)` or `(1, t)` (`--exact`).
  The same engine found binary arrays for 13 to 23, 30, 40, 50 and 100
  factors and ternary arrays for 7 to 13 factors that are one to five rows
  smaller than the published ones (below).
- **Checker.** `locarr verify` checks `(d, t)` and `(d̄, t)` for `d = 1, 2`
  exhaustively (every set of at most `d` interactions against every other), and
  [`tools/verify_la.py`](tools/verify_la.py) is an independent Python checker
  that re-derives every row set from the definition.
- **Locator.** `locarr locate` takes the array and the results; it names the
  set of at most `d` interactions whose tests are exactly the failing ones,
  says when none or several fit (more faults than the array was built for, a
  flaky test), lists the suspects (interactions that appear only in failing
  tests) and notes a single factor value that alone explains the failures.
- **Bounds.** `locarr bound` prints the counting lower bound on the number of
  tests (see [`src/bound.rs`](src/bound.rs)).
- **Zero dependencies, no unsafe.** `cargo tree -e normal` is one line,
  `#![forbid(unsafe_code)]`, and the core is `no_std + alloc` and builds for
  `wasm32-unknown-unknown`. The same seed and move budget give the same array.

## Command line

```text
locarr gen --factors a=3,b=2,os=linux|mac|win [-t 2] [--format csv|la|json] [-o FILE]
locarr gen -k 13 -v 2 --rows 13 --format la     # a 13-test array for 13 binary factors
locarr gen --levels "2^10 3^2" --threads 4 --time 10
locarr verify catalog/records/*.la              # .la certificates or CSV suites
locarr verify suite.csv --factors ... -d 1 -t 2
locarr locate suite.csv results.txt [--json] [-d 2]
locarr bound -k 23 -v 2                         # counting lower bound
```

Exit codes follow [CLI.md](../../CLI.md): `verify` 0 = locating, 1 = not;
`locate` 0 = exactly one explanation (or nothing failed), 1 = none or several;
`gen` 3 = `--rows` not reached within the budget; 2 = usage or input error.

`.la` certificate format (read by both checkers):

```text
# comments
la <N> <k> <d> <t> [bar]
levels <v1> ... <vk>
<N rows of k symbols>
```

## Library

```rust
use locarr::anneal::{generate, GenOptions};
use locarr::{verify, locate, Spec};

let levels = [3u8, 3, 2, 2, 2];
let g = generate(&levels, &Spec::PAIRWISE, &GenOptions::default(), &mut || false).unwrap();
assert!(verify::check(&g.array, &Spec::PAIRWISE).is_ok());
let fail = locate::simulate(&g.array, &[vec![(0, 2), (2, 1)]]);   // f1=2 and f3=1 break it
let d = locate::locate(&g.array, 2, 1, &fail);
assert_eq!(d.unique(), Some(&vec![vec![(0, 2), (2, 1)]]));
```

## (1̄, 2)-locating arrays: smallest sizes

Smallest number of tests for `k` factors of 2 or 3 values, `t = 2`: published
bounds (sources and dates in [`research/locarr/bounds.tsv`](../../research/locarr/bounds.tsv))
against the bounds now. Bold = better than published; every upper bound credited to
this crate is a certificate that `make verify` checks with both checkers, and every
lower bound in bold is the counting bound (`locarr bound`) except for 13 and 14 binary
factors, where it is the SAT result below. Cells with exact published
values (binary `k <= 12`, ternary `k <= 6`) are in the bounds table; `?` = no published
lower bound, `none found` = no published size for that `k`.

| factors | published (lower .. upper) | now (lower .. upper) | certificate |
|---|---|---|---|
| 13 binary | 12 .. 14 | **13** (exact) | [`LA_13_2^13.la`](catalog/records/LA_13_2^13.la) |
| 14 binary | 12 .. 14 | **13** (exact) | [`LA_13_2^14.la`](catalog/records/LA_13_2^14.la) |
| 15 binary | 12 .. 15 | **13** .. **14** | [`LA_14_2^15.la`](catalog/records/LA_14_2^15.la) |
| 16 binary | 12 .. 15 | **13** .. **14** | [`LA_14_2^16.la`](catalog/records/LA_14_2^16.la) |
| 17 binary | 12 .. 16 | **13** .. **15** | [`LA_15_2^17.la`](catalog/records/LA_15_2^17.la) |
| 18 binary | 12 .. 16 | **13** .. **15** | [`LA_15_2^18.la`](catalog/records/LA_15_2^18.la) |
| 19 binary | 12 .. 16 | **14** .. **15** | [`LA_15_2^19.la`](catalog/records/LA_15_2^19.la) |
| 20 binary | 12 .. 17 | **14** .. **16** | [`LA_16_2^20.la`](catalog/records/LA_16_2^20.la) |
| 21 binary | 12 .. 17 | **14** .. **16** | [`LA_16_2^21.la`](catalog/records/LA_16_2^21.la) |
| 22 binary | 12 .. 17 | **14** .. **16** | [`LA_16_2^22.la`](catalog/records/LA_16_2^22.la) |
| 23 binary | 12 .. 18 | **14** .. **17** | [`LA_17_2^23.la`](catalog/records/LA_17_2^23.la) |
| 24 binary | none found | 14 .. 17 | [`LA_17_2^24.la`](catalog/upper/LA_17_2^24.la) |
| 25 binary | none found | 15 .. 17 | [`LA_17_2^25.la`](catalog/upper/LA_17_2^25.la) |
| 26 binary | none found | 15 .. 18 | [`LA_18_2^26.la`](catalog/upper/LA_18_2^26.la) |
| 27 binary | none found | 15 .. 18 | [`LA_18_2^27.la`](catalog/upper/LA_18_2^27.la) |
| 28 binary | none found | 15 .. 18 | [`LA_18_2^28.la`](catalog/upper/LA_18_2^28.la) |
| 29 binary | none found | 15 .. 18 | [`LA_18_2^29.la`](catalog/upper/LA_18_2^29.la) |
| 30 binary | ? .. 21 | 15 .. **18** | [`LA_18_2^30.la`](catalog/records/LA_18_2^30.la) |
| 40 binary | ? .. 24 | 16 .. **20** | [`LA_20_2^40.la`](catalog/records/LA_20_2^40.la) |
| 50 binary | ? .. 26 | 17 .. **22** | [`LA_22_2^50.la`](catalog/records/LA_22_2^50.la) |
| 100 binary | ? .. 31 | 20 .. **26** | [`LA_26_2^100.la`](catalog/records/LA_26_2^100.la) |
| 7 ternary | 18 .. 22 | 18 .. **21** | [`LA_21_3^7.la`](catalog/records/LA_21_3^7.la) |
| 8 ternary | 20 .. 24 | 20 .. **22** | [`LA_22_3^8.la`](catalog/records/LA_22_3^8.la) |
| 9 ternary | 21 .. 25 | 21 .. **24** | [`LA_24_3^9.la`](catalog/records/LA_24_3^9.la) |
| 10 ternary | 22 .. 26 | 22 .. **25** | [`LA_25_3^10.la`](catalog/records/LA_25_3^10.la) |
| 11 ternary | 22 .. 27 | 22 .. **26** | [`LA_26_3^11.la`](catalog/records/LA_26_3^11.la) |
| 12 ternary | 23 .. 28 | 23 .. **27** | [`LA_27_3^12.la`](catalog/records/LA_27_3^12.la) |
| 13 ternary | 24 .. 29 | 24 .. **28** | [`LA_28_3^13.la`](catalog/records/LA_28_3^13.la) |

No binary array with 13 factors has 12 tests: the SAT formula, split into 1,030 cubes,
is unsatisfiable, and every cube and the proof that the split is complete were checked by
lrat-check (22.9 CPU hours; record in
[`research/locarr/k13n12/`](../../research/locarr/k13n12/README.md), claim in
[`catalog/exact/claims.tsv`](catalog/exact/claims.tsv)). With the 13-test records, 13 is
the smallest size for 13 and for 14 factors; the smallest open binary cell is now 15
factors (13 or 14 tests).

## Gates

`make verify.locarr` (root) or `make verify` (here): build, `no_std` wasm32
build, no unsafe, unit and integration tests (checker against a brute-force
definition, 10,000 planted faults for `locate`, determinism), every
certificate in `catalog/` through both checkers, `records.toml` (each record
certified and strictly below its cited size), the bounds table
(`research/locarr/bounds.tsv`) against certificates and `locarr bound`, the
CNF hashes of the exact claims, the k = 13, N = 12 cube record (every hash, no open cube,
a verified proof that the cubes cover every case; `tools/test_check_exact.py` tests that a
record lacking either is refused), byte-identical `gen` output, and a gen -> planted
fault -> locate run.
`make verify-full` also re-solves every exact claim with kissat and checks the
DRAT proof with drat-trim, and re-solves the cube cover and five cubes with
CaDiCaL and checks their LRAT proofs.

## References

- C. J. Colbourn, D. W. McClary, *Locating and detecting arrays for interaction faults*, J. Comb. Optim. 15 (2008).
- Y. Tang, C. J. Colbourn, J. Yin, *Optimality and constructions of locating arrays*, J. Stat. Theory Pract. 6 (2012).
- T. Konishi, H. Kojima, H. Nakagawa, T. Tsuchiya, *Finding minimum locating arrays using a CSP solver*, Fundamenta Informaticae 174 (2020), [arXiv:1904.07480](https://arxiv.org/abs/1904.07480).
- T. Konishi, H. Kojima, H. Nakagawa, T. Tsuchiya, *Using simulated annealing for locating array construction*, Information and Software Technology 126 (2020) 106346, [arXiv:1909.13090](https://arxiv.org/abs/1909.13090).
- R. E. Dougherty, D. N. Green, G. M. Kim, *Faster location in combinatorial interaction testing*, [arXiv:2310.07448](https://arxiv.org/abs/2310.07448), Table 3 (binary, t = 2: k = 30, 40, 50).
- S. A. Seidel, K. Sarkar, C. J. Colbourn, V. R. Syrotiuk, *Separating interaction effects using locating and detecting arrays*, IWOCA 2018, LNCS 10979, 349–360 (k = 50, 100, as cited in arXiv:2310.07448).

Results, search logs and the SAT timeout record: [research/locarr/RESULTS.md](../../research/locarr/RESULTS.md).
