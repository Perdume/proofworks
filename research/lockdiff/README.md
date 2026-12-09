# lockdiff oracles

Everything lockdiff is tested against comes from the package managers
themselves, pinned in `package.json` + `package-lock.json` here and installed
with `npm ci --ignore-scripts` (Node 22, scripts/oracle-pins.env):

| package manager | what is run |
|---|---|
| npm 12.2.3 | `@npmcli/arborist` `loadVirtual` and the bundled node-semver 7.8.6 |
| yarn 1.22.22 | the `Lockfile` class (`src/lockfile/parse.js`, `getLocked`) behind `yarn install --frozen-lockfile` |
| Yarn 4.19.0 (`@yarnpkg/cli-dist`) | `Project#setupResolutions` behind `yarn install --immutable`, and `parseSyml` |
| pnpm 10.34.9 and 8.15.9 | `readWantedLockfile` behind `pnpm install --frozen-lockfile`: pnpm 10 for lockfile 9.x, pnpm 8 (the last that reads them) for 5.x and 6.x |

| file | what it does |
|---|---|
| `inventory.js` | npm's reading of a lockfile: `Arborist.loadVirtual`, the code behind `npm ls --all --package-lock-only`. One TSV line per node (location, name, version, resolved, integrity, flags, link target) plus every invalid or missing edge. The lockfile is copied alone into a scratch project, with the `package.json` files the lockfile itself records (root and workspaces), as an in-sync checkout would have them |
| `changes.js` | the change list between two inventories, computed with npm's node-semver (the spec is in its header and in crates/lockdiff/README.md) |
| `semver.js` | `semver.compare`, `semver.diff` and `satisfies(b, '^' + a)` for version pairs |
| `semver-pairs.txt` | 8,852 version pairs: versions from the real lockfile changes below, node-semver's own `diff` tests, and edge cases (build metadata, prereleases, `v` prefixes, `Number.MAX_SAFE_INTEGER`) |
| `inventory-yarn.js` | yarn 1's reading of a `yarn.lock`: one TSV line per distinct entry, then every key whose range the entry's version does not satisfy (`!edge`) |
| `inventory-berry.cjs` | Yarn 4's reading of a `yarn.lock` (`!note` when Yarn 4 does not claim the file, which then goes to yarn 1): one line per package, plus every workspace dependency locked outside its range |
| `inventory-pnpm.js` | pnpm's reading of a `pnpm-lock.yaml` (pnpm 10 or 8 by lockfileVersion): one line per snapshot, plus every importer dependency outside its range |
| `yaml-corpus.js` | 1,000 seeded lockfile-shaped YAML documents and how pnpm's js-yaml 4, yarn 1's js-yaml 3 fallback and Yarn 4's `parseSyml` load each (crates/lockdiff/tests/data/yaml/corpus.jsonl) |
| `fuzz-lockfiles.py` | differential fuzzing of the yarn and pnpm readers against the three inventories above (not part of the committed data) |
| `attacks.py` | the 33 tampered lockfiles in crates/lockdiff/tests/data/signals (12 `package-lock.json`, 9 yarn 1, 6 Yarn 4, 6 pnpm), each a small text edit of a generated fixture, and `cases.tsv` with the signals each must raise |
| `gen.py` | runs all of the above (except the fuzzer) and writes the committed oracle data under crates/lockdiff/tests/data |
| `fixtures/` | the fixture projects; `generate.sh` writes their `package-lock.json` with npm 6.14.18 (v1), 8.19.4 (v2) and 12.2.3 (v3); `generate-yarn-pnpm.sh` writes their `yarn.lock` with yarn 1.22.22, Yarn 3.8.7 and 4.19.0 and their `pnpm-lock.yaml` with pnpm 7.33.7, 8.15.9, 10.34.9 and 12.28.0 |
| `realworld/` | the real-history corpus: `pairs.tsv`, `collect.py` (how the npm pairs were chosen) and `realworld.py` (the comparison) |

## Regenerate

```
cd research/lockdiff
npm ci --ignore-scripts
python3 -I gen.py                      # rewrites crates/lockdiff/tests/data/{oracle,signals,changes.tsv,semver.tsv,yaml/corpus.jsonl}
```

`make oracle-drift.lockdiff` (or `scripts/oracle-drift.sh lockdiff`) does the
same in a scratch directory and fails on any byte difference with the
committed files: 118 files on 2026-12-09.

The fixture lockfiles themselves are inputs, not oracle output, because the
registry moves. On 2026-12-09 `fixtures/generate.sh OUT_DIR` reproduced all 13
`package-lock.json` files and `fixtures/generate-yarn-pnpm.sh OUT_DIR` all 15
`yarn.lock` and 20 `pnpm-lock.yaml` files byte for byte. npm 12 refuses git
and remote tarball dependencies unless `--allow-git=all --allow-remote=all` is
given (its new `allow-git=none` and `allow-remote=none` defaults), so the
`sources` fixture needs them. Yarn 4 asks before cloning a git dependency
(`YARN_APPROVED_GIT_REPOSITORIES`), which Yarn 3 does not know, and yarn 1
cannot fetch the `github:` shorthand without ssh, so its copy of `sources`
names the same tag as a `git+https` URL.

```
python3 -I fuzz-lockfiles.py pnpm 3000 1     # or yarn / berry; add `gentle` for value-only edits
```

ran 13,000 cases (pnpm 3,000 + 2,000 gentle, yarn 3,000, berry 3,000 + 2,000
gentle) with no mismatch on 2026-12-09; every earlier mismatch was fixed in the
reader and the case's shape kept in the robustness tests.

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

It also lists 12 changes of `yarn.lock` and `pnpm-lock.yaml` between release
tags, picked by hand to cover each format: facebook/react v17.0.2 → v18.2.0
(Yarn 1), typescript-eslint v6.0.0 → v6.10.0 (Yarn 1 → Yarn 2+, lockfile
version 6), babel/babel v7.22.0 → v7.23.0 and jestjs/jest v29.6.0 → v29.7.0
(Yarn 2+, version 6), storybookjs/storybook v8.0.0 → v8.1.0
(`code/yarn.lock`, version 8), vercel/next.js v13.0.0 → v13.4.0 (pnpm
lockfile 5.4), vitejs/vite v4.4.0 → v4.5.0 → v5.0.0 → v5.4.0 → v6.0.0 and
vuejs/core v3.3.4 → v3.4.0 → v3.5.0 (pnpm lockfile 6.0, two moves to 9.0).

```
make -C crates/lockdiff realworld      # fetches ~150 MB once into target/oracle-cache/lockdiff-corpus
```

Result on 2026-12-09:

```
corpus: 144 changes, 282 lockfiles, 151 MB
inventories: 282/282 identical to the package managers (262 package-lock.json, 10 yarn.lock, 10 pnpm-lock.yaml; 312263 package instances, 15614 in bundles)
changes: 144/144 pairs identical to node-semver (14509 changes)
signals on the real changes:
  high   new-host             3
  high   sections-disagree    18
  medium install-script       3
  medium non-registry-source  3
  medium range-mismatch       2
```

How the engine got there: the first comparison matched 234 of 262 files. The
rest were Arborist behaviour lockdiff had not ported yet: flags recomputed by
`calcDepFlags` when `#checkRootEdges` distrusts the lockfile, `inBundle`
derived from the graph (`Node#getBundler`) rather than read, workspaces and
stale workspace folders, and the effective type of an edge declared twice. Each
was ported from Arborist's source until all 262 matched. For yarn and pnpm
the reading was settled on the fixtures and by the fuzzer above; the real
files and the cross-package-manager test then changed the signals: comparing one project across package managers
first raised false `integrity-removed` (Yarn 2+ records no checksum for a
platform-conditional package), `install-script` (pnpm 7 and 8 set
`requiresBuild` on every package that was optional when resolved),
`non-registry-source` (the same git commit spelled differently, local
directories) and a downgrade to Yarn's workspace placeholder version. Each
rule was corrected, which also stopped one npm signal (`uWebSockets.js`, the
same commit spelled differently by npm v1 and v2).
