# lockdiff

What a lockfile change actually does, in ten lines instead of five thousand.

A Dependabot PR or an `npm update` rewrites thousands of lines of
`package-lock.json`, `yarn.lock` or `pnpm-lock.yaml`, and code review shows
them as a wall of text. Reviewers skim it, which is exactly where a tampered
lockfile hides: an `integrity` hash swapped for the same version, a `resolved`
URL that points at another host or at another package's tarball, a second
`"resolved"` key that npm honours and the reviewer never sees. lockdiff reads
both lockfiles the way their package manager does and reports, per package name, what was added, removed, upgraded or downgraded
(with node-semver's level and whether it leaves the old caret range), whether
the package is a direct dependency, duplicate versions gained or lost, and the
security signals a line diff hides.

- `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
  `wasm32-unknown-unknown`. No dependencies outside this workspace: it reuses
  [jsonguard](../jsonguard) (strict JSON, duplicate keys kept),
  [urlguard](../urlguard) (WHATWG URL, the host npm actually fetches from),
  [verdiff](../verdiff) and [semverreq](../semverreq) (node-semver ordering and
  ranges).
- Reads each lockfile **exactly as its package manager does** (see
  Verification: 282 real lockfiles from 44 popular repositories give the same
  package lists, versions, resolved URLs, integrity, flags, links and invalid
  edges as the package manager's own reader):
  - npm `package-lock.json` lockfileVersion 1, 2, 3 and 4,
    `npm-shrinkwrap.json` and `node_modules/.package-lock.json`, as npm 12's
    Arborist (`npm ls --all --package-lock-only`);
  - `yarn.lock` from Yarn 1, as yarn 1.22.22's `--frozen-lockfile` reader,
    and from Yarn 2+ (`__metadata`, Yarn 3 and 4), as Yarn 4.19.0's
    `--immutable` reader;
  - `pnpm-lock.yaml` lockfileVersion 5.4, 6.0 and 9.0 (pnpm 7 to 12), as
    pnpm 8.15.9 (5.x, 6.x) and 10.34.9 (9.x) read them with
    `--frozen-lockfile`.
- One parser module per format behind one model (`src/format/`), so other
  ecosystems (Cargo, Python, Go) attach as modules without touching the
  engine. A diff may cross formats: moving a project from npm to pnpm reports
  only what really changed.

## Use

```
$ lockdiff package-lock.old.json package-lock.json
npm lockfile v3: 35 -> 33 packages (35 -> 33 names)
0 added, 2 removed, 4 upgraded (1 major, 2 minor, 1 patch; 1 outside the old caret range), 0 downgraded; names with several versions 0 -> 0
signals: none
changes (6):
  major      chalk 3.0.0 -> 4.1.2  (direct)
  minor      debug 4.3.1 -> 4.4.3  (direct)
  minor      semver 7.5.0 -> 7.8.6  (direct dev)
  patch      ms 2.1.2 -> 2.1.3  (direct)
  removed    lru-cache 6.0.0
  removed    yallist 4.0.0

$ lockdiff --git origin/main package-lock.json      # the PR's change
npm lockfile v3: 33 -> 33 packages (33 -> 33 names)
0 added, 0 removed, 0 upgraded, 0 downgraded; names with several versions 0 -> 0
signals: 2 high, 0 medium, 0 low
  high   new-host            ms@2.1.3 (node_modules/ms)
         evil.example
  high   duplicate-key       ms@2.1.3 (packages["node_modules/ms"].resolved)
         key "resolved" appears more than once in packages["node_modules/ms"]; npm uses the last value
changes: none
$ echo $?
1
```

```
lockdiff [options] BEFORE AFTER          compare two lockfiles ('-' reads stdin)
lockdiff [options] --git REV[..REV] PATH compare PATH at REV with the working tree (or the second REV)
lockdiff list [--json] FILE              every package as its package manager reads it
lockdiff explain [SIGNAL]                what each security signal means

--json            one JSON line (input, ok, findings, changes; see below)
--top N           list at most N changes, most significant first (default 20; 0 = all)
--fail-on LEVEL   exit 1 when a signal at LEVEL or above is found: high (default), medium, low, never
--format NAME     read both files as NAME instead of detecting it (npm, pnpm, yarn)
--name FILE       file name to detect the format from when reading stdin
```

The format comes from the file name (`package-lock.json`, `yarn.lock`,
`pnpm-lock.yaml`, …) or, for other names, from the content.

Exit status: 0 no signal at the `--fail-on` level, 1 such a signal, 2 a usage
or input error (`lockdiff: <message>` on stderr, plus `Try 'lockdiff --help'.`
for a usage error). The command line follows the repository's conventions
([CLI.md](../../CLI.md)): `--help` and `--version` anywhere, usage on stderr
when run with no arguments on a terminal.

`--json` writes one line in the repository's JSON Lines shape: `input` (the
two files), `ok` (no signal at the `--fail-on` level), `findings` (one per
signal: `rule` such as `lockdiff/integrity-changed`, `severity`, `message`, and
the signal's `kind`, `name`, `version`, `id`, `before`, `after`, `more`), then
`before` / `after` (format, schema, package and name counts), `counts`,
`max_severity`, `changes` (`kind`, `name`, `from`, `to`, `level`, `breaking`,
`direct`, `dev`, `versions_before`, `versions_after`), `changes_total`,
`records_direct` and `notes`. `list --json` writes `input`, `ok`, `format`,
`schema`, `packages` and the file's hazards as `findings`.
In CI, `lockdiff --git "origin/$BASE" package-lock.json` (or `yarn.lock`,
`pnpm-lock.yaml`) fails the job on a high signal and prints the summary for
the log.

Library:

```rust
let before = lockdiff::parse_named("package-lock.json", &old_bytes)?;
let after = lockdiff::parse_named("package-lock.json", &new_bytes)?;
let report = lockdiff::diff(&before, &after);
for s in &report.signals {
    println!("{} {} {}@{}", s.severity().name(), s.kind.name(), s.name, s.version);
}
print!("{}", lockdiff::render::text(&report, 20));
```

## Signals

Every signal reports only what is new in the second lockfile: a host, hazard or
install script already present before is not raised again.

| signal | severity | raised when |
|---|---|---|
| `integrity-changed` | high | the same name@version has a different digest under the same algorithm (a `sha1` to `sha512` upgrade is not a change) |
| `resolved-mismatch` | high | a registry tarball URL (`…/<name>/-/<name>-<version>.tgz`) names another package or version than the entry |
| `new-host` | high | a `resolved` host (WHATWG hostname, so `https://registry.npmjs.org@evil.example/…` is `evil.example`) the old lockfile never used, other than registry.npmjs.org and registry.yarnpkg.com |
| `duplicate-key` | high | a JSON object or `yarn.lock` repeats a key, or two Yarn 2+ entries resolve to one package (the package manager keeps the last; a reviewer reads the first) |
| `sections-disagree` | high | a lockfileVersion 2 file whose `dependencies` section (npm 6) and `packages` section (npm 7+) give a package a different version, integrity or tarball, or list it in only one |
| `install-script` | medium | a package name that had no install script now has one (needs npm v2+ on both sides; npm v1, `yarn.lock` and `pnpm-lock.yaml` do not record it, and the report says so) |
| `non-registry-source` | medium | a package now comes from git, a tarball URL or a local tarball, at a commit or URL the old lockfile did not use for it (the same commit spelled another way is the same source; a local directory, `link:`, `portal:` or `workspace:` is a link, not a source) |
| `integrity-removed` | medium | a registry or tarball entry lost its integrity |
| `range-mismatch` | medium | a version the project (root or a workspace) declares a range for is locked outside that range (`npm ls`: invalid); in a Yarn 1 `yarn.lock`, also an entry locked outside the range in its own key |
| `insecure-url` | low | a new `http:`, `git:` or `git+http:` URL |
| `integrity-missing` | low | a new registry package without integrity in a npm v2+, `yarn.lock` or `pnpm-lock.yaml` file |

At most 20 signals per kind are listed; the rest are counted. Merge-conflict
markers are an input error (npm would merge both sides; lockdiff wants the
resolved file).

## Changes

Per package name, compare the distinct versions of its installed instances
(links count where their target lives). A name only after is *added*, only
before is *removed*. Otherwise each new version is paired with the highest
removed version of the same caret group (same major, or `0.same-minor`, or
`0.0.same-patch`), leftovers pair in precedence order, and what remains is
*added-version* / *removed-version* (a duplicate gained or lost). A pair is
*upgraded* or *downgraded* by `semver.compare`, or *changed* when either side is
not a version (git commits, tarball URLs); its level is `semver.diff` (`major`,
`premajor`, `minor`, …), and an upgrade is *breaking* when
`!semver.satisfies(to, '^' + from)`. npm v1 does not record the version of
directory and link dependencies; such an empty version only marks presence.
A change is *direct* when the root or a workspace declares the name (unknown
when both files are lockfileVersion 1, which does not record it). Changes are
listed direct first, then downgrades, breaking and major upgrades, other
changes, additions, removals, minor, patch and duplicate changes.

## How faithful the npm reading is

lockdiff ports the parts of `@npmcli/arborist` `loadVirtual` that decide what
gets installed where:

- the `packages` map when it is truthy, else the v1 `dependencies` tree migrated
  the way Arborist does (`npm-package-arg` spec resolution, `consistentResolve`
  for hosted git, `version-from-tgz`, directory dependencies as links);
- link targets, workspaces (glob patterns), the dependency graph with npm's
  edge types (later types replace earlier ones, dev only for top-level
  manifests), and `node.resolve` through `node_modules` parents;
- dev / optional / devOptional / peer flags from the lockfile, recomputed with
  `calcDepFlags` when `#checkRootEdges` finds a root edge whose type differs,
  exactly when npm recomputes them;
- `inBundle` from `Node#getBundler`, with npm's own search order and cycle
  guard, and v1's `#assignBundles`;
- npm's JSON reading: a leading BOM is ignored, the last of duplicate keys wins,
  lockfileVersion above 4 is refused (npm 12 refuses it too).

What it does not see: `package.json` itself. A lockfile alone does not record
`overrides` or `resolutions` (so `range-mismatch` can be explained by one, as
its text says),
and npm 8 lockfiles omit the name of a workspace whose name equals its folder.
The oracle reads each lockfile with the manifests the lockfile itself records,
which is what lockdiff can know.

The bundled-dependency search (`Node#getBundler`, once per package) is
skipped when no package bundles and runs only below packages that do (both
exact). For a hostile file (a root that bundles a package everything depends
on) lockdiff stops after 20 million steps, takes the `inBundle` flag the
lockfile records for the remaining packages, and says so in a note. Real
lockfiles need far less: the 65 bundling lockfiles of the corpus below (up to
661 bundled packages) all match npm.

## How yarn and pnpm are read

The same way, by porting the reader the package manager runs with a frozen
lockfile, JavaScript coercions included:

- **YAML** (`src/format/yaml.rs`): js-yaml's loader, line by line, in the
  three configurations the package managers use: pnpm's js-yaml 4 with the
  default schema (duplicate keys refused), Yarn 2+'s `parseSyml` (every
  scalar a string, the last duplicate wins) and yarn 1's js-yaml 3 fallback.
  What lockfiles never contain (anchors, aliases, tags, merge keys,
  timestamps) is refused with "not supported" instead of guessed at.
- **Yarn 1** (`src/format/yarn.rs`): `src/lockfile/parse.js` (its own
  tokenizer, `a, b:` keys sharing one entry, the last duplicate winning, the
  js-yaml 3 fallback) and `Lockfile#getLocked`. Integrity is the `integrity`
  field or the sha1 in the `resolved` URL's fragment, which Yarn checks when
  the field is missing.
- **Yarn 2+**: `Project#setupResolutions` with the parts of `Manifest#load`,
  `structUtils` and `normalizeDependency` it needs: locators, `cacheKey`
  checksum prefixes, descriptor normalization for lockfile versions up to 6,
  Yarn's own package identity, `__archiveUrl`, `dependenciesMeta` and
  `conditions` (a package installed only on some platforms has no checksum,
  so losing one there is not `integrity-removed`). Workspaces carry the
  placeholder version `0.0.0-use.local`, read as no version.
- **pnpm** (`src/format/pnpm.rs`): `readWantedLockfile` (v9 `packages` merged
  into `snapshots`, v6 inline specifiers, v5 `/name/version` paths), registry
  tarball URLs computed like `get-npm-tarball-url`, and pnpm 10's refusal of
  inconsistent registry paths. `requiresBuild` is kept in `list` but never
  compared: pnpm 7 and 8 also set it on every package that was optional when
  they resolved it.

Who claims a `yarn.lock` is decided as the two Yarns decide it (a truthy
`__metadata` means Yarn 2+). A file the package manager refuses, or one with
git conflict markers, is an input error.

## Verification

`make verify` (from the root: `make verify.lockdiff`), no network, under a
minute:

* **hygiene**: `no_std`, `forbid(unsafe_code)`, no external dependencies, wasm
  build;
* **yaml corpus**: 1,000 lockfile-shaped YAML documents (quoting, flow and
  block collections, CRLF, BOM, duplicate keys, YAML 1.1 lookalikes, random
  byte edits) load exactly as pnpm's, yarn 1's and Yarn 4's YAML readers load
  them (research/lockdiff/yaml-corpus.js; 16 documents use a feature lockdiff
  refuses, as designed);
* **oracle**: 81 committed lockfiles read identically to their package
  manager: 13 written by npm 6, 8 and 12, 15 `yarn.lock` by yarn 1.22.22,
  Yarn 3.8.7 and 4.19.0, 20 `pnpm-lock.yaml` by pnpm 7, 8, 10 and 12 (from the
  fixture projects in research/lockdiff/fixtures, covering registry, alias,
  git, tarball URL, file tarball, directory link, workspace and peer
  dependencies), and 33 tampered copies. 227 changes between 36 fixture pairs
  (upgrades, lockfile versions, project switches, package-manager switches)
  equal node-semver's (tests/data/oracle, tests/data/changes.tsv);
* **across package managers**: the same project's lockfiles from npm, yarn 1,
  Yarn 3/4 and pnpm 7/8/10/12, compared pairwise (280 pairs), raise no signal
  except `non-registry-source` in the project whose git and tarball sources
  each package manager records in its own way;
* **semver**: `compare`, `diff` and caret satisfaction equal node-semver 7.8.6
  on 8,852 version pairs from real lockfile changes and node-semver's own tests;
* **signals**: each of 33 attacks (12 npm, 9 yarn 1, 6 Yarn 4, 6 pnpm;
  research/lockdiff/attacks.py) raises exactly its signals and every signal
  kind is covered; honest upgrades, identical files and the same project
  rewritten by another npm version or another package manager raise none;
* **robustness**: 6,000 mutated npm lockfiles and 3,360 mutated `yarn.lock` /
  `pnpm-lock.yaml` files never panic (400,000 more npm mutations ran during
  development, and 13,000 mutated yarn and pnpm files were compared with the
  package managers by research/lockdiff/fuzz-lockfiles.py until none
  differed); 200,000-level JSON and YAML nesting is an error; a 400-level `node_modules` chain is read; 4x the
  packages costs about 4x the time in every format (16,000 packages read and
  diffed in about half a second);
* **cli**: help, version, exit codes, one JSON line per input, stdin, `--git`.

`make verify-full` adds

* **oracle-drift** (`scripts/oracle-drift.sh lockdiff`): npm 12.2.3, yarn
  1.22.22, Yarn 4.19.0 and pnpm 8.15.9 / 10.34.9, pinned in
  research/lockdiff/package-lock.json, re-derive all 118 committed oracle
  files (inventories, attacks, change lists, semver answers, the YAML corpus)
  in a scratch directory; any byte difference fails;
* **realworld** (`research/lockdiff/realworld/realworld.py`): 282 lockfiles
  from 144 changes in 44 popular repositories, fetched once from
  raw.githubusercontent.com (about 150 MB, sha256-pinned in pairs.tsv):
  - 262 `package-lock.json` from 132 commits of 36 repositories
    (lockfileVersion 1, 2 and 3; every version transition, Dependabot and
    Renovate updates);
  - 10 `yarn.lock` and 10 `pnpm-lock.yaml` from 12 release-to-release changes
    of React, typescript-eslint, Babel, Jest, Storybook, Next.js, Vite and Vue
    (Yarn 1, Yarn 2+, one move from Yarn 1 to Yarn 2+; pnpm lockfile 5.4, 6.0
    and 9.0).

  Result: 282/282 lockfiles read identically to their package manager
  (312,263 package instances, 15,614 in npm bundles) and 144/144 change lists
  identical to node-semver (14,509 changes).

The real changes raise 29 signals. Every one is a true observation; none is
a parsing artifact:

| signal | count | what it was |
|---|---|---|
| `sections-disagree` | 18 | one v2 lockfile of a well-known linter whose npm 6 and npm 7+ sections installed different versions (for example `@stylelint/remark-preset` 2.0.0 vs 1.0.0) |
| `new-host` | 3 | a project switching to the registry.npmmirror.com mirror; a jQuery prerelease taken from a github.com tarball; Next.js taking two Turbopack packages from gitpkg.vercel.app |
| `install-script` | 3 | `es5-ext` 0.10.53 → 0.10.62 gaining a postinstall script (the 2022 protestware release); `fsevents` 2.3.2 newly recorded with one; `@nestjs/core` added with one |
| `non-registry-source` | 3 | the jQuery tarball above; the two Turbopack tarballs from gitpkg.vercel.app |
| `range-mismatch` | 2 | a monorepo workspace still declaring `@pixi/utils@5.2.1` with 6.0.1 linked; React 18's `yarn.lock` mapping `react-is@^16.8.1` to 17.0.2, which the project forces with a `resolutions` entry |

## Generating test lockfiles with npm 12

npm 12 refuses git and remote-tarball dependencies by default
(`allow-git=none`, `allow-remote=none`); the `sources` fixture was generated
with `npm install --package-lock-only --allow-git=all --allow-remote=all`.
research/lockdiff/README.md lists the exact commands.

## License

MIT or Apache-2.0.
