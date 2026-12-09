# lockdiff

What a lockfile change actually does, in ten lines instead of five thousand.

A Dependabot PR or an `npm update` rewrites thousands of lines of
`package-lock.json`, and code review shows them as a wall of JSON. Reviewers
skim it, which is exactly where a tampered lockfile hides: an `integrity` hash
swapped for the same version, a `resolved` URL that points at another host or
at another package's tarball, a second `"resolved"` key that npm honours and
the reviewer never sees. lockdiff reads both lockfiles the way npm does and
reports, per package name, what was added, removed, upgraded or downgraded
(with node-semver's level and whether it leaves the old caret range), whether
the package is a direct dependency, duplicate versions gained or lost, and the
security signals a line diff hides.

- `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
  `wasm32-unknown-unknown`. No dependencies outside this workspace: it reuses
  [jsonguard](../jsonguard) (strict JSON, duplicate keys kept),
  [urlguard](../urlguard) (WHATWG URL, the host npm actually fetches from),
  [verdiff](../verdiff) and [semverreq](../semverreq) (node-semver ordering and
  ranges).
- Reads npm `package-lock.json` lockfileVersion 1, 2, 3 and 4,
  `npm-shrinkwrap.json` and `node_modules/.package-lock.json` **exactly as npm
  12's Arborist does**: on 262 real lockfiles from 36 popular repositories the
  package lists, locations, versions, resolved URLs, integrity, dev / optional /
  peer / bundled flags, links and invalid root edges are identical to
  `npm ls --all --package-lock-only` (see Verification).
- One parser module per format behind one model, so other ecosystems (yarn,
  pnpm, Cargo, Python, Go) attach as modules without touching the engine.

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
lockdiff list [--json] FILE              every package as npm reads it
lockdiff explain [SIGNAL]                what each security signal means

--json            one JSON line (input, ok, findings, changes; see below)
--top N           list at most N changes, most significant first (default 20; 0 = all)
--fail-on LEVEL   exit 1 when a signal at LEVEL or above is found: high (default), medium, low, never
--format NAME     read both files as NAME instead of detecting it (npm)
--name FILE       file name to detect the format from when reading stdin
```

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
In CI, `lockdiff --git "origin/$BASE" package-lock.json` fails the job on a
high signal and prints the summary for the log.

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
| `duplicate-key` | high | a JSON object repeats a key (npm keeps the last value; a reviewer reads the first) |
| `sections-disagree` | high | a lockfileVersion 2 file whose `dependencies` section (npm 6) and `packages` section (npm 7+) give a package a different version, integrity or tarball, or list it in only one |
| `install-script` | medium | a package name that had no install script now has one (needs v2+ on both sides; v1 does not record it, and the report says so) |
| `non-registry-source` | medium | a package now comes from git, a tarball URL or a local path |
| `integrity-removed` | medium | a registry or tarball entry lost its integrity |
| `range-mismatch` | medium | a version the project (root or a workspace) declares a range for is locked outside that range (`npm ls`: invalid) |
| `insecure-url` | low | a new `http:`, `git:` or `git+http:` URL |
| `integrity-missing` | low | a new registry package without integrity in a v2+ lockfile |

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
`overrides` (so `range-mismatch` can be explained by one, as its text says),
and npm 8 lockfiles omit the name of a workspace whose name equals its folder.
The oracle reads each lockfile with the manifests the lockfile itself records,
which is what lockdiff can know.

npm's bundled-dependency search (`Node#getBundler`) is quadratic and runs even
when nothing is bundled: npm 12 takes 9.5 s to read a synthetic 4,000-package
lockfile, lockdiff 40 ms. lockdiff skips the search when no package bundles
and searches only below packages that do (both exact). For a hostile file (a
root that bundles a package everything depends on) it stops after 20 million
steps, takes the `inBundle` flag the lockfile records for the remaining
packages, and says so in a note. Real lockfiles need far less: the 65 bundling
lockfiles of the corpus below (up to 661 bundled packages) all match npm.

## Verification

`make verify` (from the root: `make verify.lockdiff`), no network, about ten
seconds:

* **hygiene**: `no_std`, `forbid(unsafe_code)`, no external dependencies, wasm
  build;
* **oracle**: 25 committed lockfiles (13 generated by npm 6, 8 and 12 from the
  fixture projects in research/lockdiff/fixtures, covering registry, alias,
  git, tarball URL, file tarball, directory link, workspace and peer
  dependencies; 12 tampered copies) read identically to npm 12.2.3's Arborist,
  and 172 changes between 18 fixture pairs identical to node-semver's
  (tests/data/oracle, tests/data/changes.tsv);
* **semver**: `compare`, `diff` and caret satisfaction equal node-semver 7.8.6
  on 8,852 version pairs from real lockfile changes and node-semver's own tests;
* **signals**: each of 12 attacks (research/lockdiff/attacks.py) raises exactly
  its signals and every signal kind is covered; honest upgrades, identical
  files and the same project rewritten by another npm version raise none;
* **robustness**: 6,000 mutated lockfiles (byte edits, value swaps, repeated
  slices) never panic (400,000 more ran during development, after which two
  UTF-8 slicing bugs were fixed); 200,000-level JSON nesting is an error; a
  400-level `node_modules` chain is read; 4x the packages costs about 4x the
  time (16,000 packages read and diffed in about half a second);
* **cli**: help, version, exit codes, one JSON line per input, stdin, `--git`.

`make verify-full` adds

* **oracle-drift** (`scripts/oracle-drift.sh lockdiff`): npm 12.2.3, pinned
  in research/lockdiff/package-lock.json, re-derives all 40 committed oracle
  files in a scratch directory; any byte difference fails;
* **realworld** (`research/lockdiff/realworld/realworld.py`): 262 lockfiles
  from 132 commits of 36 popular repositories (lockfileVersion 1, 2 and 3; every
  version transition, Dependabot and Renovate updates; fetched once from
  raw.githubusercontent.com, about 140 MB, sha256-pinned in pairs.tsv). Result:
  262/262 lockfiles read identically to npm 12 (276,297 package instances,
  15,614 in bundles) and 132/132 change lists identical to node-semver (7,500
  changes), in about 40 seconds.

The real changes raise 26 signals. Every one is a true observation; none is
a parsing artifact:

| signal | count | what it was |
|---|---|---|
| `sections-disagree` | 18 | one v2 lockfile of a well-known linter whose npm 6 and npm 7+ sections installed different versions (for example `@stylelint/remark-preset` 2.0.0 vs 1.0.0) |
| `new-host` | 2 | a project switching to the registry.npmmirror.com mirror; a jQuery prerelease taken from a github.com tarball |
| `install-script` | 3 | `es5-ext` 0.10.53 → 0.10.62 gaining a postinstall script (the 2022 protestware release); `fsevents` 2.3.2 newly recorded with one; `@nestjs/core` added with one |
| `non-registry-source` | 2 | the jQuery tarball above; `uWebSockets.js` from git |
| `range-mismatch` | 1 | a monorepo workspace still declaring `@pixi/utils@5.2.1` with 6.0.1 linked |

## Generating test lockfiles with npm 12

npm 12 refuses git and remote-tarball dependencies by default
(`allow-git=none`, `allow-remote=none`); the `sources` fixture was generated
with `npm install --package-lock-only --allow-git=all --allow-remote=all`.
research/lockdiff/README.md lists the exact commands.

## License

MIT or Apache-2.0.
