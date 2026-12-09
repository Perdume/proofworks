# seqcov

Zero-dependency event-order test suites. Give it the events of a workflow
(install steps, API calls, UI actions, devices plugged in) and it returns a
small set of orderings such that **every order of every t events** shows up
in some test, which is what an order-dependent bug needs to be triggered.
The suite is a sequence covering array SCA(N; t, v), and every claim about it
can be re-checked in seconds.

```console
$ seqcov gen --events login,browse,cart,pay,logout --before login:logout --before login:pay --format csv
browse,cart,login,logout,pay
...
seqcov: 7 tests (0 kept, 7 added) cover all 44 orders of 5 events, t = 3
$ seqcov verify --before login:logout --before login:pay suite.csv
OK suite.csv: 7 tests, 5 events, t = 3: all 44 orders covered
```

- **Small suites.** For t = 3 and 3 <= v <= 30 events, `gen` answers from a
  catalog of arrays at the best published size (Chee et al. 2013, Table 5.1),
  except v = 16 (11 rows, published 10). For v = 18, 19 (11 rows), 23, 24
  (12 rows) and 25..28 (13 rows) the stored arrays are one row smaller than
  that table; they are listed as candidates in [`records.toml`](records.toml)
  because a 2022 table we could not read may already match them. Sizes
  3..10 are proved minimal. The
  NIST construction (Kuhn et al.) needs 14 tests for 10 events, 16 for 12 and 22
  for 20; seqcov gives 9, 10 and 12. Strength 4 for v <= 6 gives 4! = 24, the
  minimum; for 7 <= v <= 16 the catalog holds generator arrays at or below the
  best values we could read (32 rows for 7 events against 36; candidates in
  `records.toml`). Other sizes run the generator: each event is inserted where it
  completes the most uncovered orders, then tests are deleted and the gap is
  repaired by simulated annealing (`--moves`).
- **Constraints and existing tests.** `--before A:B` keeps A before B in every
  test; orders no valid test can contain (B before A, and anything a chain of
  constraints rules out) are not required. `--tests FILE` keeps your existing
  tests unchanged and adds only what they miss.
- **Checkable.** `seqcov verify` and the independent
  [`tools/verify_sca.py`](tools/verify_sca.py) recount every ordered t-tuple from
  row positions. Every stored array passes both in `make verify`.
- **Deterministic and portable.** Same seed and budget, same suite. The core
  (`verify`, `generate`, the catalog) is `no_std` + `alloc` and builds for
  wasm32; the CLI adds file handling.

## Library

```rust
use seqcov::{generate, verify, Options, Spec};

// 6 events, strength 3, event 0 before event 5 in every test
let spec = Spec::new(6, 3, &[(0, 5)]).unwrap();
let rows = generate(&spec, &[], &Options::default()).unwrap();
assert!(verify(&spec, &rows).unwrap().ok());
let best = seqcov::best(3, 10).unwrap(); // 9 rows, the proved minimum
```

## Command line

| command | does |
|---|---|
| `seqcov gen (--events A,B,... \| --count V) [-t T] [--before A:B ...] [--tests FILE] [--seed N] [--moves N] [--format text\|csv\|json] [-o FILE]` | build a suite |
| `seqcov verify [-t T] [--before A:B ...] [--json] FILE...` | exit 0 when every file covers every feasible order |
| `seqcov best -t T --count V` | print a stored array |
| `seqcov list` | catalog sizes |

Exit status: 0 success, 1 a file misses an order or breaks a constraint, 2 usage
or I/O error (CLI.md).

## Gates

`make verify` (from this directory, or `make verify.seqcov` at the root):
`no_std` + `forbid(unsafe_code)`, wasm32 build; unit tests; 10,000 random
problems (events, strength 1..4, random constraint DAGs, kept tests, budgets)
whose suites must verify and keep every constraint; the feasibility rule
against brute force over all linear extensions; every catalog array through
both verifiers; catalog sizes against
[`research/seqcov/bounds.tsv`](../../research/seqcov/bounds.tsv) (never below a
lower bound, "exact" only where proved, anything below a published bound must
be in [`records.toml`](records.toml)); determinism; a constrained suite with a
kept test through the CLI.

`make verify-full` adds the SAT certificates of
[`research/seqcov/certify.sh`](../../research/seqcov/certify.sh): SeqCAN(3,9) >= 9
and the finished pieces of the SeqCAN(3,11) search, each a kissat DRAT proof
checked by drat-trim.

## The open question behind it

Is SeqCAN(3, 11) 9 or 10? [RESULTS.md](RESULTS.md) has the search: encoding,
calibration, the case split, what was refuted with certificates, what is left,
and the cost estimate for the rest.
