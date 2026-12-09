# ghaflow research: GitHub Actions matrix expansion

The matrix expander lives on GitHub's servers, so the oracle is github.com
itself. This directory holds the cases, the workflows that ran them, the raw
REST API answers and the observations the tests compare against.

## Files

| Path | What |
|---|---|
| `oracle/cases.py` | every case: literal YAML matrices (`s*`, `e*`) and JSON matrices fed through `fromJSON` (`d*`); writes the workflows and `cases.json` |
| `oracle/workflows/*.yml` | the exact workflow files that ran (byte-identical to what was pushed; `make oracle-drift.ghaflow` re-generates them) |
| `oracle/collect.py` | `fetch`: job names and annotations through the REST API into `raw/`; `build`: `raw/` to `observed.json` |
| `oracle/raw/run-*.json` | the stored API answers, one file per workflow run |
| `oracle/observed.json` | per case: every job's `index`, `total`, display `name` and `matrix` (from `toJSON(matrix)`), or the rejection |

Each matrix job runs one step that writes a notice annotation
`job=<id> idx=<strategy.job-index> total=<strategy.job-total> m=<base64 of toJSON(matrix)>`.
Static cases show how GitHub's YAML reader types values and names jobs;
dynamic cases (`matrix: ${{ fromJSON(needs.gen.outputs.cases).dNN }}`) give
exact JSON types and make a rejection fail only that job.

## Re-running the oracle

1. `python3 cases.py workflows <checkout>/.github/workflows` on a branch named
   `claude/ghaflow-matrix-oracle` (the workflows trigger only on a push to it)
   and push. Keep a group that GitHub may reject in its own file: a rejected
   file fails as a whole, and the reason is only on the run page, not in the
   REST API.
2. When the runs finish: `python3 collect.py fetch raw <run-id>...` for the
   runs to keep, then `python3 collect.py build raw > observed.json`.
3. `cargo test -p ghaflow --test oracle`, then delete the branch.

## Observations (2026-12-09)

Workflow files GitHub refused before creating any job (run conclusion
`failure`, zero jobs; the API returns no message):

| Case | Matrix | ghaflow |
|---|---|---|
| e01 | `exclude: [{nope: a}]` with no vector `nope` | `ExcludeUnknownKey` |
| e02 | `os: []` | `EmptyVector` |
| e03 | `os: [a]` and `OS: [b]` in one matrix | `DuplicateKey` (keys are case-insensitive) |
| s09a3d | a plain scalar `0b11` anywhere in the matrix | YAML error: GitHub rejects it |

The first push had all literal probes in one file and GitHub refused it
whole; bisecting (one probe group per file, then one scalar per file) found
`0b11` as the only refused scalar. `3.10.1`, `1_000`, `0o17`, `010`, `+5`,
`.5`, `1.`, `-0`, `yes`, `on`, `y`, `tRUE`, `~`, an empty value,
`2001-12-14`, `1:30`, `0x1A`, `0x7FFFFFFF`, `0xFFFFFFFF` and
`12345678901234567890` were all accepted (their workflows were queued, not
refused).

### Still queued (to be recorded in a follow-up)

On 2026-12-09 GitHub Actions started no job in this repository from about
12:36 to past 12:55 UTC (120+ runs queued across all branches), so the
accepted workflows above had not run when the crate was merged. Until they
are recorded, these rules in `src/matrix.rs` follow the documentation or a
best reading of it rather than an observation:

| Rule | ghaflow now | Cases that will decide it |
|---|---|---|
| string comparison in include/exclude | ASCII case-insensitive | d01, d08 |
| number vs string, bool vs string | never equal | d02, d03, d09 |
| object values | equal key sets, values recursively, key order ignored; no partial match inside an object | d05, d06, d42 |
| include key spelled in another case | same key, matrix keeps the vector's spelling | d29, s14 |
| key order of `toJSON(matrix)` | vectors in order, then keys added by include in order | d17, d50 |
| an include of `{}` / include-only `{}` | merges into every job / one empty job | d15, d16 |
| everything excluded, no include | rejected (`NoJobs`) | d18, d40 |
| the 256 limit | counted after exclude and include | d26 |
| default name of null / object / array values | empty / `Object` / `Array` | s10a-d |
| a custom `name:` without `matrix` | values appended like the default name | s12 |
| number formatting in names | .NET `G15` (`3.1`, `1E+21`) | s09*, s10a, d34 |

The workflows for all of these are in `oracle/workflows/` and their runs
are queued on the `claude/ghaflow-matrix-oracle` branch; the follow-up
fetches them with `collect.py`, fixes any rule that disagrees, and deletes
the branch.
