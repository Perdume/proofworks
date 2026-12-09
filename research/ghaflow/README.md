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

### Literal-YAML cases (31 cases, 77 matrix jobs, all equal in ghaflow)

Recorded from runs that finished between 13:40 and 14:50 UTC. Each row is a
rule ghaflow now implements; `observed.json` holds every job.

| Rule | Evidence |
|---|---|
| Product order: first key outermost, `toJSON(matrix)` keys in matrix order | s01, s03 |
| The documentation's include/exclude examples give exactly the documented jobs, in that order | s02-s08 |
| Keys added by `include` go after the vector keys, in the order they were added | s02, s04, s11 |
| An include key spelled `os` matches the vector `OS`; the job keeps `OS` | s14 |
| **Default names show only the job's vector values**, not values an `include` added (`s04 (windows-latest, 16)` although `npm: 6` was added; `s14 (a)`); a job an `include` created shows all its values (`s02 (banana, cat)`, `s06 (production, site-a)`) | s02, s04, s06, s08, s11, s14 |
| Object and array values are flattened into their leaf values in names (`s07 (ubuntu-latest, 20, NODE_OPTIONS=...)`, `s10d (1, 2)`) | s07, s09*, s10c, s10d |
| null and empty-string parts are left out; with nothing left there are no parentheses (`s10b`, `s09a6`) | s09a6, s09e, s10a, s10b |
| Names longer than 100 characters become the first 97 plus `...` | s15 |
| A custom `name:` without `matrix` gets the values appended (`Build (a)`); with `${{ matrix.os }}` it is evaluated (`Build a`) | s12, s13 |
| Plain scalars: YAML 1.2 core. `3.10` -> 3.1, `1.0` -> 1, `1e3` -> 1000, `.5` -> 0.5, `1.` -> 1, `0o17` -> 15, `010` -> 10, `+5` -> 5, `-0` -> 0, `0x1A` -> 26, `0x7FFFFFFF` -> 2147483647, `0xFFFFFFFF` -> -1 (32-bit), `true`/`True`/`TRUE` booleans, `tRUE`/`yes`/`on`/`off`/`y`/`3.10.1`/`1_000`/`2001-12-14`/`1:30` strings, `~`/`Null`/`NULL`/empty null | s09a1-s09d |
| Numbers are rounded to 15 significant digits and printed with .NET `G15` in names and in `toJSON` (`1.23456789012346E+19` for 12345678901234567890) | s09b |
| `strategy.job-total` equals the job count, `job-index` follows the order above | all |

### Still queued

The `fromJSON` workflow (one generator job, then 45 case jobs) was still
queued at 14:50 UTC. Until it is recorded these rules follow a best reading
of the documentation:

| Rule | ghaflow now | Cases that will decide it |
|---|---|---|
| string comparison in include/exclude | ASCII case-insensitive | d01, d08 |
| number vs string, bool vs string | never equal | d02, d03, d09 |
| object values | equal key sets, values recursively, key order ignored; no partial match inside an object | d05, d06, d42 |
| an include of `{}` / include-only `{}` | merges into every job / one empty job | d15, d16 |
| everything excluded, no include | rejected (`NoJobs`) | d18, d40 |
| the 256 limit | counted after exclude and include | d25, d26 |
| non-array vector, non-array include/exclude, `{}` matrix | rejected | d20-d24, d38 |
| integral numbers of 16+ digits in `toJSON` | integer text | d34 |
