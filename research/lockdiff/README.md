# lockdiff oracles

Everything lockdiff is tested against comes from the package managers
themselves. The npm reading is tested against npm 12.2.3
(pinned in `package.json` + `package-lock.json` here, installed with
`npm ci --ignore-scripts`), its `@npmcli/arborist` and its bundled
node-semver 7.8.6. Node 22 (scripts/oracle-pins.env). The Cargo, Python and
Go readings are tested against cargo, uv, Poetry, PDM, pip and go; see
[Cargo, Python and Go](#cargo-python-and-go) below.

| file | what it does |
|---|---|
| `inventory.js` | npm's reading of a lockfile: `Arborist.loadVirtual`, the code behind `npm ls --all --package-lock-only`. One TSV line per node (location, name, version, resolved, integrity, flags, link target) plus every invalid or missing edge. The lockfile is copied alone into a scratch project, with the `package.json` files the lockfile itself records (root and workspaces), as an in-sync checkout would have them |
| `changes.js` | the change list between two inventories, computed with npm's node-semver (the spec is in its header and in crates/lockdiff/README.md) |
| `semver.js` | `semver.compare`, `semver.diff` and `satisfies(b, '^' + a)` for version pairs |
| `semver-pairs.txt` | 8,852 version pairs: versions from the real lockfile changes below, node-semver's own `diff` tests, and edge cases (build metadata, prereleases, `v` prefixes, `Number.MAX_SAFE_INTEGER`) |
| `attacks.py` | the 12 tampered lockfiles in crates/lockdiff/tests/data/signals, each a small text edit of an npm-generated fixture, and `cases.tsv` with the signals each must raise |
| `gen.py` | runs all of the above and writes the committed oracle data under crates/lockdiff/tests/data |
| `fixtures/` | the fixture projects and `generate.sh`, which writes their lockfiles with npm 6.14.18 (v1), 8.19.4 (v2) and 12.2.3 (v3) |
| `realworld/` | the real-history corpus: `pairs.tsv`, `collect.py` (how the pairs were chosen) and `realworld.py` (the comparison) |

## Regenerate

```
cd research/lockdiff
npm ci --ignore-scripts
python3 -I gen.py                      # rewrites crates/lockdiff/tests/data/{oracle,signals,changes.tsv,semver.tsv}
```

`make oracle-drift.lockdiff` (or `scripts/oracle-drift.sh lockdiff`) does the
same in a scratch directory and fails on any byte difference with the
committed files (178 files on 2026-12-09, with the Cargo, Python and Go
data below).

The fixture lockfiles themselves are inputs, not oracle output, because the
registry moves. `fixtures/generate.sh OUT_DIR` reproduced all 13 byte for byte
on 2026-12-09. npm 12 refuses git and remote tarball dependencies unless
`--allow-git=all --allow-remote=all` is given (its new `allow-git=none` and
`allow-remote=none` defaults), so the `sources` fixture needs them.

## Cargo, Python and Go

| file | what it does |
|---|---|
| `gen_formats.py` | runs everything below and writes the committed data: `tests/data/oracle/{cargo,python,go,edge,tampered}`, `tests/data/{pep440,goversions}.tsv`, the older Cargo encodings and the derived `tampered/` and `edge/` files |
| `cargo/old`, `cargo/new` | one workspace (a `util` member as a path dependency, crates.io dependencies, a dev-dependency, a renamed second `cfg-if` on the old side, a git dependency on the new side); `cargo generate-lockfile` wrote `cargo-old-v3.lock` (`rust-version = "1.70"`) and `cargo-new-v4.lock` |
| `cargo/encodings.py` | the same resolves in the encodings older cargo wrote: v1 (`[metadata]` checksums), v2 (no `version` line) and v3 (unencoded git URLs) |
| `cargo/inventory.py` | cargo's reading: `cargo metadata --locked --format-version 1` on a scratch copy of the project with that Cargo.lock. Cargo checks each checksum against the crates.io index while reading, so a tampered Cargo.lock has no cargo reading to compare with |
| `python/old`, `python/new` | one project as `pyproject.toml` + `requirements.in` (a dev group, an extra, environment markers, a git dependency on the new side) |
| `python/generate.sh` | writes `uv-*.lock`, `poetry-*.lock`, `pdm-*.lock` and a hash-pinned `pip-*.txt` (`uv pip compile --generate-hashes --universal`, pip-compile's format) for both sides |
| `python/inventory.py` | each tool's own reading: `uv export --frozen --format pylock.toml --all-packages` plus `uv tree --frozen --universal --depth 1 --all-groups` for the direct dependencies; Poetry's `Locker.locked_repository()`; PDM's `get_locked_repository()` and `lockfile.compatibility()`; pip's `parse_requirements` with its `PackageFinder` |
| `python/pep440.py`, `pep440-versions.txt` | `packaging` 26.4 ordering and release levels, and poetry-core 2.4.0's caret, on 5,184 version pairs (4,624 of them valid) |
| `python/requirements.txt` | uv 0.11.32, Poetry 2.4.3, PDM 2.29.8, pip 26.3, packaging 26.4, poetry-core 2.4.0 and everything they import, hash-pinned |
| `go/fixtures/old`, `go/fixtures/new` | a module whose `go mod tidy` wrote `gomod-*.mod` and `gosum-*.sum` (the new side adds a `replace` to a local directory and one to another module) |
| `go/inventory.go` | `go mod edit -json` for go.mod and a copy of cmd/go's `readGoSum` for go.sum (Go 1.24) |
| `go/versions.go`, `versions.txt` | `golang.org/x/mod/semver` v0.22.0 and `go/version` on 2,809 version pairs |
| `tamper.py` | the 21 tampered and 37 edge-case files under `tests/data/{tampered,edge}`, each a small text edit of a tool-written fixture, with a `cases.tsv` per directory: the signals each tampered file must raise, and what each edge case probes |

The oracle files share one TSV shape (`crates/lockdiff/tests/common/inventory.rs`):
`name version source hosts hashes flags`, one sorted line per package, flags
from `dev`, `optional`, `install` (sdist or build step) and `metadata` (a
go.sum line with only a `/go.mod` hash), then `!direct name version` for
every dependency the project declares, or one `!error` line when the tool
refuses the file. `go mod graph` output for each go.mod fixture is kept as
`oracle/go/gomod-*.graph`.

```
pip install --no-deps --only-binary=:all: -r python/requirements.txt   # in a Python 3.13 venv
python3 -I gen_formats.py              # needs cargo, go 1.24, crates.io, pypi.org, proxy.golang.org, github.com
```

The fixture lockfiles are inputs, not oracle output. On 2026-12-09
`python/generate.sh OUT_DIR` (uv and `uv pip compile` with
`--exclude-newer 2026-12-01`), `cargo generate-lockfile` in `cargo/{old,new}`
and `go mod tidy` in `go/fixtures/{old,new}` rewrote all 14 byte for byte. `make oracle-drift.lockdiff` checks all 178
committed oracle and derived files, npm's included.

## Real lockfile history

`realworld/pairs.tsv` lists 132 changes of `package-lock.json` (parent commit,
commit, sha256 of both files) in 36 repositories: Kong/insomnia,
Leaflet/Leaflet, alpinejs/alpine, apache/echarts, axios/axios, chaijs/chai,
cheeriojs/cheerio, hakimel/reveal.js, highlightjs/highlight.js,
ionic-team/stencil, istanbuljs/nyc, jashkenas/underscore,
jhipster/generator-jhipster, jquery/jquery, jsdom/jsdom, lodash/lodash,
markedjs/marked, microsoft/monaco-editor, mochajs/mocha, mozilla/pdf.js,
nestjs/nest, node-red/node-red, nodemailer/nodemailer, npm/cli,
pixijs/pixijs, puppeteer/puppeteer, rollup/rollup, socketio/socket.io,
stylelint/stylelint, terser/terser, tj/commander.js, twbs/bootstrap,
uuidjs/uuid, webpack/webpack-cli, webpack/webpack-dev-server and
zloirock/core-js. By lockfileVersion: 39 changes v1 to v1, 23 v1 to v2, 1 v1
to v3, 21 v2 to v2, 20 v2 to v3, 28 v3 to v3. `collect.py` chose them from
bare partial clones: every lockfileVersion transition (found by bisection),
then dependency-bot updates and ordinary commits spread over each history, at
most 4 per repository, files up to 2 MB.

```
make -C crates/lockdiff realworld      # fetches ~140 MB once into target/oracle-cache/lockdiff-corpus
```

Result on 2026-12-09:

```
corpus: 132 changes, 262 lockfiles, 138 MB
inventories: 262/262 identical to npm 12 (276297 package instances, 15614 in bundles)
changes: 132/132 pairs identical to node-semver (7500 changes)
signals on the real changes:
  high   new-host             2
  high   sections-disagree    18
  medium install-script       3
  medium non-registry-source  2
  medium range-mismatch       1
```

How the engine got there: the first comparison matched 234 of 262 files. The
rest were Arborist behaviour lockdiff had not ported yet: flags recomputed by
`calcDepFlags` when `#checkRootEdges` distrusts the lockfile, `inBundle`
derived from the graph (`Node#getBundler`) rather than read, workspaces and
stale workspace folders, and the effective type of an edge declared twice. Each
was ported from Arborist's source until all 262 matched.
