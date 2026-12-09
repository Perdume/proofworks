# lockdiff oracles

Everything lockdiff is tested against comes from npm itself: npm 12.2.3
(pinned in `package.json` + `package-lock.json` here, installed with
`npm ci --ignore-scripts`), its `@npmcli/arborist` and its bundled
node-semver 7.8.6. Node 22 (scripts/oracle-pins.env).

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
committed files: 40 files on 2026-12-09.

The fixture lockfiles themselves are inputs, not oracle output, because the
registry moves. `fixtures/generate.sh OUT_DIR` reproduced all 13 byte for byte
on 2026-12-09. npm 12 refuses git and remote tarball dependencies unless
`--allow-git=all --allow-remote=all` is given (its new `allow-git=none` and
`allow-remote=none` defaults), so the `sources` fixture needs them.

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

## Finding while building the oracle

- **npm's bundled-dependency search** (`Node#getBundler`, run once per node
  with a fresh cycle guard, behind `node.inBundle`) is quadratic, and it runs
  even when nothing is bundled. Measured with npm 12.2.3 on synthetic v3
  lockfiles (4 dependencies per package, no bundling): 2.7 s for 2,000
  packages, 9.5 s for 4,000. A straight port behaved the same. lockdiff
  answers `false` at once when no package bundles, searches only below
  packages that do (both exact), and stops at a step budget with a note: it
  reads and diffs 16,000 such packages in about half a second.
