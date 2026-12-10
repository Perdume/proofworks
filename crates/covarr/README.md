# covarr

Zero-dependency t-wise covering arrays: a PICT-compatible combinatorial test
generator whose engine is a covering-array upper-bound search, and whose every
result is a certificate that anyone can re-check in seconds.

- **Smaller test suites.** A covering array CA(N; t, k, v) is an N x k table in
  which every t columns show every combination of values; N is the number of
  test cases. covarr starts from the best of a greedy build and algebraic
  constructions (Bush orthogonal arrays over GF(q), Hadamard / Plackett-Burman
  designs, Kleitman-Spencer, product and Roux doubling) and, for strength 3
  and up, a search over arrays with a symbol group (difference covering
  arrays under Z_v, and AGL(1,q) developments with constant rows, the
  structure behind the best known ternary strength-3 arrays, optionally
  combined with cyclic column rotations for strength 4 and many columns), and,
  for a prime number of symbols, a portfolio of coset unions of balanced
  linear codes (arrays closed under adding codewords, the structure of
  CA(32;4,13,2)) searched by tabu over the coset leaders, and, for a
  prime-power number of symbols and many columns, a covering perfect hash
  family (the size grows with log k: CA(485;3,60,5) in under a second where
  the greedy build gives 695 rows in eight). Then it deletes
  rows and repairs them by simulated annealing until the time or move budget
  runs out.
  On the 39-instance benchmark in [`bench/`](bench/) it never loses to the
  greedy tools (NIST IPOG-F tables, AETG, allpairspy, a Rust port of PICT) and
  is smaller than the best of them by the geometric mean shown in
  [`bench/BENCH.md`](bench/BENCH.md).
- **Certificates.** `covarr verify` and the independent
  [`tools/verify_ca.py`](tools/verify_ca.py) recount every t-subset of columns
  from scratch. `catalog/` holds verified arrays: every benchmark result and
  the anchors CAN(2,13,3) = 15, CAN(3,20,2) = 18, CAN(4,13,2) = 32 (as a
  union of 8 cosets of a binary [13,2] code, reached by plain `covarr ca`), the best known CA(45;3,14,3)
  and CA(363;4,30,3) (see [`catalog/anchors/README.md`](catalog/anchors/README.md)).
  `catalog/records/` holds 57 strength-2 arrays smaller than the best known
  sizes in the living covering array table, e.g. CA(31;2,1260,3) (was 32),
  CA(73;2,324,5) (was 75) and CA(388;2,23,17) (was 442), listed in
  [`records.toml`](records.toml).
  Every certificate in `catalog/` up to 50,000 cells (all but the 21 largest records) is also proved in Lean 4 to be the covering array its
  header names, by the kernel evaluating a checker that is itself proved sound
  ([`lean/Covarr/README.md`](../../lean/Covarr/README.md)). `catalog/exact/` holds 16
  arrays whose size is proved optimal in Lean (e.g. CAN(3,k,2) = 12 for 6 <= k <= 11,
  CAN(4,k,2) = 24 for 7 <= k <= 12), the lower bound by a SAT refutation that Lean's
  verified LRAT checker accepts.
- **Real models.** PICT model files: aliases, negative values, weights,
  parameter references, sub-models with their own strength, and constraints
  (`IF/THEN/ELSE`, `AND/OR/NOT`, `=, <>, <, <=, >, >=`, `IN {..}`, `LIKE`,
  parameter-to-parameter comparisons). Tuples that no valid row can contain are
  detected exactly and left out of the coverage requirement; every emitted row
  satisfies every constraint. Seed rows (`/e:file`) are kept.
- **Deterministic.** The same model, seed, move budget and thread count give a
  byte-identical result on every machine (`--time` trades that for wall-clock
  control).
- **Zero dependencies, no unsafe.** `cargo tree -e normal` is one line,
  `#![forbid(unsafe_code)]`, and the core (everything except the CLI, wall
  clock and threads) is `no_std + alloc` and builds for `wasm32-unknown-unknown`.

## Command line

```text
covarr gen model.txt -t 2                 # PICT-style model -> TSV test cases
covarr model.txt /o:3 /r:7 /e:seeds.txt   # PICT-compatible flags
covarr ca 3 20 3 --time 30 --threads 4 -o ca.ca   # pure CA(N;3,20,3) certificate
covarr ca 2 --levels 5,3,3,3,3,3,3,3,3,2,2        # mixed-level array
covarr construct 3 20 2                   # algebraic construction only: CA(18;3,20,2)
covarr ca 4 13 2 --threads 4                     # CAN(4,13,2) = 32 rows (coset-union stage, ~5 s)
covarr coset 4 13 2 2 8                          # CA(32;4,13,2) as 8 cosets of a [13,2] code directly
covarr cphf 3 60 5                               # CA(485;3,60,5) from a covering perfect hash family CPHF(4;60,5,3)
covarr cphf 3 100 3 6                            # the same with a given number of family rows: CA(157;3,100,3)
covarr extend CA_73_2_312_5.txt -t 2 --add 8 --steps 300000   # a published array plus 8 columns: CA(73;2,320,5), best known 75
covarr extend suite.ca --keep                    # one more parameter, every existing row kept as it is
covarr verify catalog/*/*.ca              # recount coverage
covarr check model.txt other-tool.tsv -t 2   # audit any tool's output against a model
covarr check model.txt tests.tsv --missing all   # every combination a test table misses
covarr gen model.txt --seeds tests.tsv    # keep an existing table, add rows until it covers
covarr shrink model.txt old-suite.tsv --subset   # drop redundant tests, kept lines printed as given
covarr shrink model.txt other-tool.tsv           # fewer tests, same pairwise coverage (cells may change)
covarr shrink suite.ca --moves 40000000          # the same for a covering array certificate
```

`shrink` takes a test table you already have: from another tool, written by
hand, or every combination someone once listed. With `--subset` it keeps only
original rows: a greedy set cover of the t-way tuples the table covers, then
any row the others make redundant is dropped. Extra columns such as test ids
or expected results are ignored for coverage and printed unchanged, so the
expected results still line up. Without `--subset` it runs covarr's row
deletion with repair from the table, which can also rewrite cells and
usually gets further. On the 198 valid combinations of a 3 x 4 x 3 x 3 x 2
model with one constraint, `--subset` keeps 15 tests and row deletion 12,
the lower bound. Rows must be complete and valid; without `--subset` the
table must also already cover every required tuple (`covarr gen model.txt
--seeds old-suite.tsv` completes one).

`gen` writes `tsv` (default), `csv`, `json` or `ca`. Statistics go to stderr:
start size and source, lower bound, required and excluded tuples, moves, time.

`check` reads a tab-separated table with a header of parameter names (PICT's
output, a hand-written table, another tool's). It names each row that breaks a
constraint (with the constraint's model line) or leaves a cell empty; such a row
tests nothing it claims to, so it does not count toward coverage (the same rule
as devfacts' `test_matrix`). Then it lists the missing tuples: one example, or
up to N with `--missing N` (`--missing all` for every one). Exit status 0 only when every row is valid and complete and
nothing is missing. Seed rows given to `gen --seeds` must satisfy the
constraints: a row that does not is an error naming its line (PICT's
[user guide](https://github.com/microsoft/pict/blob/main/doc/pict.md) says it
skips such a row entirely).

Both commands warn about model mistakes that still parse: a constraint value
the parameter does not have (`"Linux" is not a value of [OS]`), and a value
that no row satisfying the constraints can hold, which would otherwise never
be tested.

## Library

```rust
use covarr::engine::{generate, Options, Problem};
use covarr::anneal::NoStop;

let model = covarr::model::Model::parse(text, ',', false)?;
let out = generate(&model.problem(2), &Options::default(), &mut NoStop)?;
print!("{}", model.format_tsv(&out.array));
```

`covarr::par::generate_parallel` adds threads and a wall-clock limit.

## Certificate format (`.ca`)

```text
# comments
ca <N> <t> <k> <v>                  (or: ca <N> <t> levels <v1> ... <vk>)
<N rows of k symbols; digits may be written without separators when every v <= 10>
```

## Gates

`make verify` (from this directory, or `make verify.covarr` at the root):
hygiene (zero dependencies), `forbid(unsafe_code)` + `no_std` + wasm32 build,
unit and integration tests (anchors, determinism, constraints against brute
force, seed rows), both verifiers over `catalog/`, the Lean copies of `catalog/` in sync
(`lean-sync`; `make lean` at the root proves them), the benchmark gate
(`tools/bench_gate.py`), `records.toml`, a CLI determinism check, and
`reach32`: `covarr ca 4 13 2` must reach CAN(4,13,2) = 32 rows, with the same
array on 1 and 4 threads, and `cphf`: `covarr cphf 3 60 5 4` must give
CA(485;3,60,5), checked by both verifiers.
`make verify-full` re-runs the benchmark (60 s per instance).

## How it works

| module | role |
|---|---|
| `space` | interaction sets (uniform strength or PICT sub-models), dense tuple index |
| `verify` | from-scratch coverage recount |
| `gf`, `construct`, `seeds` | GF(q) arithmetic, algebraic constructions, smallest verified construction per instance |
| `constraint`, `model` | compiled three-valued constraint formulas, backtracking completion, PICT parser |
| `greedy` | constraint-aware density greedy (AETG/PICT family) |
| `cyclic` | symbol-group search: base arrays whose Z_v / AGL(1,q) development (optionally x Z_k column rotations, plus constant rows) is a covering array |
| `coset` | unions of cosets of a linear code over Z_v (v prime): balanced (repeated simplex) generators, tabu over the coset leaders in the quotient `Z_v^t / C|S` of every t-set, the `ca` portfolio of (dimension, zero columns) jobs; coset unions plus free rows (`leaders_rows_tabu_run`); also annealing over generator and leaders |
| `cphf` | covering perfect hash families (Sherwood, Martirosyan, Colbourn): n x k arrays of vectors of GF(q)^t, every t columns independent in some row, expanded to CA(n(q^t - 1) + 1; t, k, q) or, in Sherwood's affine form, n(q^t - q) + q rows; weighted tabu search that scores a cell for every candidate vector at once from the normals of the hyperplanes it must avoid |
| `shrink` | subset selection: lazy greedy set cover over the tuples a table covers, then redundant rows dropped |
| `extend` | column extension: tabu over the new column (incremental deltas per row), extra rows by coordinate ascent for the (group, symbol) pairs left, then the reducer; the method behind `records.toml` |
| `anneal` | O(1) uncovered-tuple sampling, targeted single-cell moves scored over the best-matching rows, Metropolis acceptance, row deletion with restarts |
| `engine`, `par` | end-to-end pipeline, epoch-synchronised worker threads |
