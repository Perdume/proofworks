# version-ranges: what the real tools say

Evidence behind [skills/version-ranges](../../skills/version-ranges/SKILL.md). The skill's
console examples run the workspace's own binaries (`semverreq`, `verdiff`, `proofkit`) in
`make skills`; the claims about Cargo, pip and Go, which have no engine in this workspace,
come from running those tools here.

| file | what it is |
|---|---|
| `cases.tsv` | 34 range strings, each with candidate versions |
| `oracle.py` | runs every oracle, writes `results.json` and `LOG.txt`, regenerates the tables between `<!-- oracle:... -->` markers in `skills/version-ranges/reference/*.md`; `--check` fails if anything would change |
| `npm.js`, `package.json`, `package-lock.json` | node-semver 7.8.6: parse, comparator form, `satisfies`, `maxSatisfying` |
| `pip_probe.py`, `requirements.txt` | packaging 26.3 (`SpecifierSet` `contains` and `filter`) and pip 26.3 installing from a local index of test wheels (`pip install --dry-run --report`) |
| (in `oracle.py`) | cargo on `PATH` resolving against a local registry index (`cargo generate-lockfile --offline`), one crate per (range, version) pair plus one crate with every candidate; go on `PATH` parsing `go.mod` `require` lines |
| `results.json` | every answer, with tool versions |
| `LOG.txt` | the last run: counts and tool versions |

```sh
python3 research/version-ranges/oracle.py --check   # VERIFIED, or DRIFT and the files that would change
```

Needs node 22 with npm, python3 with venv, cargo and go, plus network access to
registry.npmjs.org and pypi.org on the first run (caches go to `target/oracle-cache`).
Cargo and go are not pinned: a newer release that reads ranges differently shows up as
DRIFT, which is the point.
