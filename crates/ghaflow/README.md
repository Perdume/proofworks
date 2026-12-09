# ghaflow

The jobs a GitHub Actions `strategy.matrix` really produces, without pushing
a commit to find out: their order, their `matrix` values, the names GitHub
shows (the check names branch protection asks for), and the matrices GitHub
rejects. Zero dependencies, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`.

```console
$ ghaflow matrix ci.yml
test (ci.yml:3): 5 jobs
    1  test (ubuntu-latest, 3.9)    {"os":"ubuntu-latest","python":3.9,"experimental":true}
    2  test (ubuntu-latest, 3.1)    {"os":"ubuntu-latest","python":3.1,"experimental":true}
    3  test (windows-latest, 3.9)   {"os":"windows-latest","python":3.9}
    4  test (windows-latest, 3.1)   {"os":"windows-latest","python":3.1}
    5  test (windows-latest, 3.12)  {"os":"windows-latest","python":3.12}
  warning: line 8: 3.10 is read as the number 3.1; quote it ("3.10") to keep the text
  warning: exclude[0] {"os":"macos-latest"} removes no job
  note: include[0] {"os":"windows-latest","python":3.12} matches no original combination (python not among the vector values), so it adds a separate job
```

## Why

Matrix rules are short to state and easy to get wrong:

* An `include` entry extends every *original* combination whose vector
  values it matches. If any of its vector values matches nothing, it adds a
  new job instead, and that job has only the entry's keys, so
  `${{ matrix.os }}` is empty there.
* Values added by one `include` may be overwritten by a later one; original
  vector values never are; later entries never extend a job an earlier entry
  created.
* `exclude` entries are partial matches and run before `include`; a key that
  is not a vector makes the whole workflow invalid. Excluding everything is
  not an error: the job runs once with a null `matrix`.
* Values compare loosely, as GitHub's `==` does: `"Ubuntu"` matches
  `ubuntu`, `"12"` matches `12`, but `"true"` does not match `true`. An
  object in an entry matches any object that has its keys, so
  `{node: {version: 20}}` matches `{version: 20, env: prod}`.
* The YAML reader is YAML 1.2 core: `python: [3.9, 3.10]` gives `3.9` and
  `3.1`, and `3.1` is what `${{ matrix.python }}` and the job name show.
* Job names (and so the check names branch protection must list) show only
  the vector values of a job, not what an `include` added to it; objects and
  arrays are flattened, nulls and empty strings dropped, and names longer
  than 100 characters are cut to 97 plus `...`.
* GitHub stops at 256 jobs.

An AI assistant or a reviewer reasoning about a matrix by hand gets these
wrong regularly, and the only other check is to push and look. Existing tools
cover adjacent ground: [actionlint](https://github.com/rhysd/actionlint)
lints workflow syntax and expressions, and web pages such as
[ghmatrix](https://stevenli-phoenix.github.io/toolbox/ghmatrix.html) expand a
pasted matrix with no record of how they were checked. ghaflow is a library
and CLI whose rules are pinned to recorded GitHub behaviour (below).

## CLI

```
ghaflow matrix [--job ID] [--set KEY=JSON]... [--json] <WORKFLOW.yml | ->
ghaflow matrix --matrix JSON [--name NAME] [--json]
ghaflow check [--json] <WORKFLOW.yml>...
```

* `matrix` lists the jobs of every matrix in a workflow (exit 1 if GitHub
  would reject one). `--json` prints one line per workflow job with
  `input` (the workflow file), `ok`, `findings` (`ghaflow/rejected`, and the
  notes as `ghaflow/<kind>`), then `status` (`ok`, `rejected`, `needs-input`, `no-matrix`), `jobs[]` (`index`,
  `name`, `matrix`, `from`: `product`, `product+include[i]`, `include[i]`),
  `error`, `needs` and `notes`.
* `check` prints only problems and exits 1 if there is a warning or a
  rejected matrix: `include-adds-job` when the new job lacks vector keys,
  `exclude-unused`, `duplicate-job`, `all-excluded`, `key-ignored`,
  `yaml-number`. Deliberate patterns
  (`include` adding a complete configuration, overwriting an added value)
  are notes, not warnings.
* Matrices built at run time (`matrix: ${{ fromJSON(...) }}`, or one vector
  written as an expression) are reported as `needs-input`; give the value
  with `--matrix JSON` (whole matrix) or `--set KEY=JSON` (one vector,
  `include` or `exclude`), or expand JSON directly with `--matrix` and no file.

Install: `cargo install --git https://github.com/Perdume/proofworks ghaflow`.

## Library

```rust
use ghaflow::{analyze, expand, parse_json, Inputs, Outcome};

// a matrix as JSON (what fromJSON returns)
let m = parse_json(r#"{"os":["ubuntu-latest","windows-latest"],"node":[18,20],
                       "exclude":[{"os":"windows-latest","node":18}]}"#).unwrap();
let x = expand(&m).unwrap();
assert_eq!(x.jobs.len(), 3);

// every job of a workflow file
let wf = "jobs:\n  t:\n    strategy:\n      matrix:\n        py: [3.9, 3.10]\n";
let r = analyze(wf, &Inputs::default()).unwrap();
if let Outcome::Expanded { names, .. } = &r[0].outcome {
    assert_eq!(names, &["t (3.9)", "t (3.1)"]);
}
assert_eq!(r[0].rewrites, [(5, "3.10".to_string(), "3.1".to_string())]);
```

* `expand(&Value) -> Result<Expansion, MatrixError>`: jobs (`values` in
  `toJSON(matrix)` order, `origin`), notes (`IncludeAddedJob`,
  `ExcludeUnused`, `IncludeOverwrote`, `DuplicateJob`, `AllExcluded`,
  `KeyIgnored`; `Note::is_warning`), and errors (`VectorNotArray`,
  `EmptyVector`, `EmptyEntry`, `ExcludeUnknownKey`, `DuplicateKey`,
  `TooManyJobs`, `NoJobs`, ...).
* `matrix::values_match` / `value::loose_equal`: how an include or exclude
  value matches a job's value (GitHub's `==` for primitives, subset match
  for objects).
* `analyze(workflow_text, &Inputs) -> Vec<JobReport>`: per job, the outcome,
  display names, YAML number rewrites and expressions kept as text.
* `yaml::parse`: the workflow YAML subset (block and flow collections, all
  scalar styles, block scalars, anchors and aliases with an expansion budget),
  typed like GitHub's reader. Anything outside the subset is an error, never
  a guess.
* `value::format_number` / `format_json_number`: GitHub's number formats.
  Matrix numbers are rounded to 15 significant digits on the way to the job
  (12345678901234567890 arrives as `1.23456789012346E+19`); names and
  `toJSON` both use .NET `G15` (`1E+21`, `1.23456789012346E+17`).

## How it is checked

* `tests/docs.rs`: every matrix example in GitHub's documentation, with the
  jobs the documentation lists.
* `tests/oracle.rs`: cases run on GitHub itself. `research/ghaflow/oracle/`
  generates workflows that record `toJSON(matrix)`, `strategy.job-index` and
  `strategy.job-total` from every matrix job; `collect.py` stores the job
  names and records from the REST API, and the test compares every case.
  Recorded: 31 literal-YAML cases and 31 `fromJSON` cases (131 matrix jobs:
  order, values, names, `job-total`), the four workflow files GitHub refused
  (unknown exclude key, empty vector, `os`/`OS` in one matrix, a plain
  `0b11`) and the twelve `fromJSON` matrices it refused (empty include or
  exclude entry, `{}`, 257 jobs, wrong types, ...).
  [research/ghaflow/README.md](../../research/ghaflow/README.md) lists every
  rule with the cases behind it, and what is not observed yet.
* `tests/robustness.rs`: 20,000 random matrices (mixed types, nested
  objects, case-duplicate keys, empty entries) against an independent
  reference implementation of the documented and observed rules; 20,000 generated values
  read back from flow and block YAML; 120,000 mutated YAML and JSON inputs
  without a panic; alias bombs refused.

`make verify` (from this directory) runs hygiene, the `no_std` and wasm32
builds and all tests; `make verify-full` adds the oracle drift check.

## Limits

* Matrix values written as expressions inside `include`/`exclude` entries
  are compared as written (GitHub evaluates them first).
* A job `name:` is evaluated only for plain `matrix.key[.sub]` references;
  other expressions leave the name marked approximate.
* Workflow-level validation outside `strategy.matrix` is out of scope (use
  actionlint).
