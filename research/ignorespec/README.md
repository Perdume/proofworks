# ignorespec research scripts

Everything here talks to git or to other implementations; none of it is a
dependency of `crates/ignorespec`. The crate's `make verify-full` runs these
scripts against oracles installed by `build-oracles.sh`. The glob layer's
scripts (bash 5.3 and 13 glob libraries) are in [`glob/`](glob/README.md).

## Oracles

```sh
research/ignorespec/build-oracles.sh          # into /tmp/ignorespec-oracles, or ORACLES=DIR
```

| what | version | from |
|---|---|---|
| git (reference) | 2.56.1 | kernel.org tarball, sha256 checked, built without gettext/perl/curl |
| git (legacy dialect) | 2.43.0 | same |
| pathspec, gitignore-parser, dulwich, pygit2 (libgit2 1.9.7) | 1.1.1, 0.1.13, 1.2.22, 1.21.0 | `pip install --target $ORACLES/py` |
| node-ignore | 7.0.17 | `npm install` in `$ORACLES/node` |
| go-git, sabhiram/go-gitignore, git-pkgs/gitignore | v5.19.4, 525f6e1, v1.4.0 | `impls/go/go.mod` + `go.sum` |
| `ignore`, gix-ignore | 0.4.35, 0.25.0 | `impls/rs/Cargo.toml.txt` (exact pins) |
| Linux 6.19 `.gitignore` files + 100,000 paths | 6.19 | cdn.kernel.org tarball, sha256 checked (`bench/kernel.sh`) |
| ripgrep | 14.1.0 | the system package; `findings.py` uses `rg` from PATH if present |
| bash, glob libraries | 5.3 + 20 patches, see `glob/README.md` | ftp.gnu.org (sha256 checked), npm, pip, Go and Cargo pins |

Needs a C toolchain and make, python3 with pip, node with npm, go and cargo,
and the network on the first run (several minutes, most of it building git
and bash).

## Scripts

| script | what it does |
|---|---|
| `gitoracle.py` | the case format, and `Oracle.truth(case)`: lay the case out in a scratch repository, run `git check-ignore -v -n -z --stdin` with a clean environment, cross-check every file with `git ls-files -o -i --exclude-standard` |
| `gen.py` | random cases by profile (`flat`, `hier`, `icase`, `bytes`, `prefix`, `single`, `hsmall`), answered by git; produced `crates/ignorespec/spec/cases/` |
| `spec_fill.py` | fill or `--check` the expect blocks of the examples in `SPEC.md` (current and legacy git) |
| `recheck.py` | re-ask git for every recorded case; exit 1 if any answer changed |
| `cli_diff.py` | random repositories (SHA-1/SHA-256, index v2/v3/v4, tracked files); `ignorespec check/ls` vs `git check-ignore/ls-files`, byte for byte |
| `impls/materialize.py` | lay cases out as real repositories with a per-case HOME for the harnesses |
| `impls/py_impls.py`, `node_impls.js`, `go/`, `rs/` | one JSON line per (implementation, case): the files each one considers ignored |
| `impls/compare.py` | the per-profile mismatch table in FINDINGS.md |
| `impls/minimize.py` | greedy delta debugging of a mismatching case, keeping git's answer in sync |
| `findings/findings.py` | `fill`, `check`, `record` the FINDINGS reproducers (`crates/ignorespec/spec/cases/findings.txt`) against git and every harness; `expected.json` is the record |
| `bench/` | kernel benchmark: ignorespec vs the `ignore` crate, compared with git's answers |

## Differential run behind FINDINGS.md

```sh
O=/tmp/ignorespec-oracles; G=$O/git-2.56.1/bin/git
for p in flat single hsmall icase prefix; do
  python3 gen.py --profile $p --seed 100000 --n N --git $G --out /tmp/diff-$p.txt
done                                   # N = 3000, 3000, 2000, 800, 500
python3 impls/materialize.py /tmp/idiff /tmp/diff-*.txt
python3 impls/py_impls.py /tmp/idiff/manifest.jsonl  > /tmp/idiff/out_py.jsonl
node impls/node_impls.js /tmp/idiff/manifest.jsonl   > /tmp/idiff/out_node.jsonl
$O/bin/go-harness /tmp/idiff/manifest.jsonl          > /tmp/idiff/out_go.jsonl
$O/bin/rs-harness /tmp/idiff/manifest.jsonl          > /tmp/idiff/out_rs.jsonl
python3 impls/compare.py /tmp/idiff
python3 impls/minimize.py --impl libgit2 --git $G /tmp/diff-flat.txt flat-100015
```

`LOG.txt` has the output of the last full gate run.
