# GitHub's own answers for globdiff's `gha` and `codeowners` dialects

GitHub matches `on.push` / `on.pull_request` filters (`paths`,
`paths-ignore`, `branches`, `branches-ignore`, `tags`) and CODEOWNERS
patterns on its servers, with code that is not published. The only oracle is
github.com itself, so these scripts ask it: workflows pushed on throwaway
branches of this repository, and GitHub's REST API for what it did.

## Workflow filters

One workflow file per case (`cases.py`), every job `if: false`, so a run
costs no runner time. A case matched a push when GitHub created a run of its
file for that push.

| phase | branch(es) | what it asks |
|---|---|---|
| check, check2, check3 | `oracle/gha-filters-check{,2,3}` | does GitHub load the workflow? A refused file fails on every push |
| canary0..canary4 | `oracle/gha-filters-canary` | the same, with a `README` canary pattern next to each probe, so every loaded probe makes a run and a missing run means "refused" (GitHub did not report every refusal in the check phases) |
| paths, paths2 | `oracle/gha-filters-base{,2}`, `oracle/gha-filters-p/*`, `oracle/gha-filters-q/*` | one new branch per set of changed files: the push's changed files are exactly the set |
| refs | `oracle/gha-filters-r/*` | one branch per ref name; the patterns carry the `oracle/gha-filters-r/` prefix so only these pushes match |

```sh
python3 -I push.py check            # then check2, check3, canary, paths --skip ..., round2, refs
python3 -I collect.py fetch 2026-12-09T00:00:00Z > raw/runs.json
python3 -I collect.py build raw/runs.json > ../../../crates/globdiff/tests/corpus/github.txt
```

`raw/runs.json` holds the 1,247 runs (one JSON object per line: workflow
path, branch, commit, event, conclusion). `collect.py build` turns them into
`tests/corpus/github.txt`: 420 cases, each `refused` or `accepted` and, for
the accepted ones, `on TARGET 1|0` per push (8,195 answers).

What did not happen: tag pushes and branch deletions were refused by this
session's git proxy (HTTP 403), so there are no tag cases, the `feature` ref
(which collides with `feature/*` refs) was not pushed, and the oracle
branches are still on the repository. `push.py delete` removes them where
deleting is allowed.

## The model

`model/` (Go 1.24, standard library only) is the matcher the records point
to: GitHub's own pattern check (refusals: empty pattern, three `*`, `?` or
`+` after `*`/`**`/`?`/`+`, `[...]` with anything but ASCII letters, digits
and same-kind ranges, a trailing `\`, `\` before a newline, escapes Go
refuses), then `*` to `[^/]*`, `**` to `.*`, `**/` to `.*/?`, `?`, `+`,
`[...]` and `\x` kept, everything else `regexp.QuoteMeta`, anchored `^...$`
and run with `regexp.MatchString`. The escapes GitHub accepts are exactly
the set Go's `regexp/syntax` accepts (every `\` + letter and digit was
pushed), which is how the engine was identified.

```sh
(cd model && go build -o ghamodel .)
python3 -I check_model.py model/ghamodel ../../../crates/globdiff/tests/corpus/github.txt
#   8615 checks, 0 disagree
python3 -I gen_model.py model/ghamodel > ../../../crates/globdiff/tests/corpus/github-model.txt
```

`gen_model.py` (seed 20261209) asks the model about 3,000 random patterns
(mostly glob syntax, 4% regex-only tokens) with 12 paths each; globdiff
must give all 36,000 answers.

## CODEOWNERS

`codeowners_probe.py push` puts one CODEOWNERS file of 62 probe lines on
`oracle/codeowners-check`; `GET /repos/{owner}/{repo}/codeowners/errors`
lists the lines GitHub refuses (`raw/codeowners-errors.json`), and `build`
writes `tests/corpus/codeowners.txt`. Matching itself comes from the
`codeowners` crate (a port of hmarr/codeowners, checked against it).

## Re-checking

`make oracle-drift.globdiff` (scripts/oracle-drift.sh) rebuilds
`github.txt` and `codeowners.txt` from `raw/`, rebuilds the model, requires
it to agree with every recorded run, and re-derives `github-model.txt`. It
does not ask GitHub again: GitHub can change its matcher at any time, and
re-recording means pushing the branches again by hand (above).
