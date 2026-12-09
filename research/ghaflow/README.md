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

### `fromJSON` cases (43 cases: 31 ran 54 matrix jobs, 12 rejected; all equal in ghaflow)

Run 48302761850 (one generator job, then one job per case) finished at
15:44 UTC. A case GitHub rejects gets no job at all, not even a failed one:
the jobs API and the check runs of the run only list the cases that ran, so
`collect.py build` records every case missing from a completed dynamic run
as a rejection.

| Rule | Evidence |
|---|---|
| include/exclude compare primitives with GitHub's expression `==` (`EvaluationResult.AbstractEqual` in actions/runner): strings ignore case, `12` matches `"12"`, `null` matches `null`, but `true` does not match `"true"` (`"true"` converts to NaN). An include that matches only loosely keeps the vector's value (`{"v": 12}`, not `"12"`) | d01, d02, d03, d04, d07, d08, d09 |
| **An object in an include/exclude entry matches any object that has its keys** with matching values: `{"v": 20}` matches `{"v": 20, "env": "e"}`, in include and in exclude; key order does not matter | d05, d06, d42 |
| An array never matches a string (`os: ["a"]` against `os: "a"` adds a job) | d27 |
| Exclude keys and include keys match vector keys case-insensitively; a job an include creates keeps the include's spelling (`OS`) | d07, d29 |
| Excluding every combination with no include does **not** fail: the job runs once, `matrix` is null, the name has no parentheses, `job-total` 1 | d18 |
| An include that adds a job after everything was excluded gives just that job | d19 |
| `{"os": ["a"], "OS": ["b"]}` (possible only in JSON): the first key wins, `OS` is ignored, one job. The same keys in a workflow file reject the file (e03) | d30 |
| Exclude runs before include; the 256 limit counts the jobs left after exclude (300 combinations minus 297 excluded run as 3 jobs) | d26, d48 |
| Duplicate jobs (`os: [a, a]`, two equal includes) both run; a later include overwrites an earlier one's added value; an include of only new keys extends every job | d12, d13, d14, d28, d49, d50, d51, d52 |
| Include keys are added after the vector keys in first-seen order across includes | d17 |
| Arrays and objects as vector values: names flatten them, `toJSON` keeps them | d33, d34 |
| `toJSON` writes every number with `G15`, integers too: `1E+21`, `1.23456789012346E+17` (from 123456789012345678), `1.5E-07`; `-0` and `1.0` as `0` and `1` | d34 |

Rejected (no job created):

| Case | Matrix | ghaflow |
|---|---|---|
| d10 | `exclude: [{"nope": "a"}]` | `ExcludeUnknownKey` |
| d15 | `include: [{}]` with vectors | `EmptyEntry` |
| d16 | `{"include": [{}]}` | `EmptyEntry` |
| d20 | `{}` | `NoJobs` |
| d21 | `{"os": []}` | `EmptyVector` |
| d22 | `{"os": "a"}` | `VectorNotArray` |
| d23 | `include` is a mapping | `ListNotArray` |
| d24 | `exclude` is a mapping | `ListNotArray` |
| d25 | 257 combinations | `TooManyJobs` |
| d38 | only `exclude` | `ExcludeUnknownKey` (no vectors) |
| d40 | `exclude: [{}]` | `EmptyEntry` |
| d53 | include-only matrix with an `exclude` | `ExcludeUnknownKey` |

### Not observed yet

| Question | ghaflow now |
|---|---|
| an array in an include/exclude entry against an array vector value | element by element |
| `include: [{}]` written in a workflow file (only seen through `fromJSON`) | rejected, as with `fromJSON` |
| case-duplicate keys inside an include entry given through `fromJSON` | the first one is used for matching |
| `ParseNumber` details beyond the source (`0x` past 32 bits, `Infinity`) | follows actions/runner `ExpressionUtility.ParseNumber` |
