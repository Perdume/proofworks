# Glob layer research scripts

These scripts ask a real bash 5.3 and 13 glob libraries. None of them is a
dependency of `crates/ignorespec`. `build-oracles.sh` (one level up)
installs bash and the libraries into `/tmp/ignorespec-oracles`, and the
crate's `make verify-full` runs the scripts.

## Oracles

| what | version | from |
|---|---|---|
| bash (reference) | 5.3 + official patches 001 to 020 | ftp.gnu.org tarball and patches, sha256 checked, default `configure`, run with `LC_ALL=C` |
| picomatch, micromatch, minimatch, fast-glob, tinyglobby, glob | 4.0.7, 4.0.8, 11.0.12, 3.3.3, 0.2.17, 15.0.3 | `npm install` in `$ORACLES/glob-node` |
| Node.js `fs.globSync` | the `node` on PATH (v22.23.5 here) | |
| Python `glob`, `pathlib` | the `python3` on PATH (3.13.18 here) | |
| wcmatch | 13.0 | `pip install --target $ORACLES/py-glob` |
| doublestar, `path/filepath` | v4.10.7, the Go toolchain (1.24.7 here) | `impls/go/go.mod` + `go.sum` |
| glob, globset (Rust) | 0.3.4, 0.4.22 | `impls/rs/Cargo.toml.txt` (exact pins) |

## Scripts

| script | what it does |
|---|---|
| `bashoracle.py gen` | random cases answered by bash: `--profile full` (escapes, braces, odd bytes, the four option sets) or `portable` (ASCII names, default options, tree-guided so that most words match something) |
| `bashoracle.py fill`, `recheck` | write the expect sections of hand-written cases, or re-ask bash and exit 1 on a difference |
| `bashoracle.py cli` | fresh cases laid out on disk: `ignorespec glob -z` against bash itself in the same directory |
| `diff.py` | the table in FINDINGS.md part 2: every library on `spec/glob/portable.txt`, compared with bash as sets of existing paths, with categories (`--json` for the raw answers) |
| `impls/node_glob.js`, `py_glob.py`, `go/`, `rs/` | one JSON line per (library, case): the paths it returns, or its error |
| `findings/check.py` | the 15 reproducers of FINDINGS.md part 2 against every library; `expected.json` is the record (`--update` rewrites it) |

## How the files were made

```sh
O=/tmp/ignorespec-oracles; B=$O/bash-5.3/bin/bash; S=crates/ignorespec/spec/glob
python3 -I bashoracle.py fill $S/basics.txt findings/repros.txt --bash $B
python3 -I bashoracle.py gen --seed 1 --n 5000 --bash $B --out $S/random.txt
python3 -I bashoracle.py gen --profile portable --seed 3 --n 4000 --bash $B --out $S/portable.txt
python3 -I diff.py $S/portable.txt         # = make -C crates/ignorespec glob-diff
python3 -I findings/check.py               # = make -C crates/ignorespec glob-findings
```

`gen` drops words that bash would read differently from a plain glob word
(quotes, `$`, whitespace), words that expand to an absolute path, and words
that would leave the scratch directory, so it writes slightly fewer cases
than `--n`. `LOG.txt` has the output of the last gate run.
