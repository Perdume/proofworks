---
name: dependency-update-review
description: Reviews dependency update pull requests (Dependabot, Renovate, npm update, hand-edited lockfiles) by summarising the lockfile change with lockdiff (or the lockfile_diff tool of `proofkit mcp`) instead of reading thousands of lockfile lines, so the review sees which packages were added, removed, upgraded or downgraded and by which semver level, which of them are direct, and the tampering signals a line diff hides (same version with a new integrity hash, a resolved URL on another host or for another package, a new install script, a duplicate JSON key). It then digs only into signals, major changes and new transitive packages, links the official changelog of each major change, and ends with a merge verdict. Use when reviewing a Dependabot or Renovate PR or any "bump X from A to B" PR, or when the user asks "is this lockfile change OK", "what changed in package-lock.json", "is this dependency update safe to merge". Also for Korean requests about 의존성 업데이트 PR 리뷰, 디펜다봇 PR 검토, lockfile 변경 괜찮아, package-lock 변경 확인.
---

# Dependency update review

A dependency PR says "Bump express from 4.22.3 to 5.3.0" and rewrites 500 lines of
`package-lock.json`: 33 packages change, 17 of them by a major version, and the title names
one. A PR that says "Bump dotenv from 16.4.7 to 16.6.1" can change ten lines, two of which
swap the bytes of another package. Reviewers skim lockfile diffs, and that is exactly where a
tampered lockfile hides.

**Never review a lockfile by reading its diff, and never judge an update by the PR title or
the bot's description.** Summarise the change with a tool, then spend the review on the few
lines that matter: signals, major changes, new packages.

## Tools, in order of preference

1. **MCP tool `lockfile_diff`** of the proofkit server (`proofkit mcp`), if it is connected: the same engine as below in one
   call, with nothing to install or parse. Pick the arguments by situation:

   | situation | arguments |
   |---|---|
   | reviewing a PR in its checkout | `{"base_ref": "origin/main", "merge_base": true}` |
   | your own uncommitted change (after `npm update`) | `{}` |
   | two revisions, nothing checked out | `{"base_ref": "origin/main", "head_ref": "pr-branch", "merge_base": true}` |
   | two files on disk | `{"before_path": "old/package-lock.json", "path": "package-lock.json"}` |
   | lockfile texts the user pasted | `{"before": "...", "after": "..."}` (add `format` if the text does not say) |

   Without `path` the tool asks git which lockfile changed; when several did (a monorepo, or
   `go.mod` and `go.sum` in a Go update) it names them and wants one `path` per call.
   `merge_base: true` compares from where the PR branched, as the PR's own diff does; without
   it, commits that landed on `main` since then show up reverted, and the result's `notes` say
   so. `top` (default 20, `0` = all) limits the change list; `changes_total` counts all.

   Read the `summary` sentence first: counts, the direct changes, and the signals, ending in
   "do not merge until each high signal is explained" when there is a high one. Then
   `signals` (each with `severity`, `id`, `before` / `after` and `meaning`), `changes`
   (`level`, `breaking` = outside the old caret range, `direct`: `prod`, `dev`, ... or `null`
   for transitive) and `notes` (a new or deleted lockfile, other lockfiles that changed in a
   format the tool does not read). It only reads git, never fetches: fetch the base branch
   first. The same answer from the command line, here on the tampered PR of the
   [traps](#same-version-new-bytes-and-a-host-hidden-in-the-url) below:

   ```console
   $ sh pr-checkout.sh dotenv
   $ proofkit mcp call --summary lockfile_diff '{"base_ref":"origin/main","merge_base":true}'
   package-lock.json, origin/main...HEAD -> the working tree: npm lockfile v3, 66 -> 66 packages; 0 added, 0 removed, 1 upgraded (1 minor), 0 downgraded; names with several versions 0 -> 0. Direct: dotenv 16.4.7 -> 16.6.1 (minor). Signals: 2 high, 0 medium, 0 low (integrity-changed ms@2.1.3; new-host debug@4.4.3 (evil.example)); do not merge until each high signal is explained.
   ```

   Install and register it once (`cargo install --git https://github.com/Perdume/proofworks proofkit`,
   then `claude mcp add proofkit -- proofkit mcp`; the `proofworks` plugin registers the
   server for you).
2. **`proofkit lockdiff`** (same engine, on the command line). If `proofkit` is not on `PATH`
   and `cargo` is, install it (one binary with every tool of this workspace, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit lockdiff --git REV PATH` compares PATH at REV with the working tree,
   `proofkit lockdiff BEFORE AFTER` compares two files, `proofkit lockdiff list FILE` lists every package as
   the package manager reads it, `proofkit lockdiff explain [SIGNAL]` says what a signal means.
   `--top N` (default 20, `0` = all), `--json` (one line), `--fail-on high|medium|low|never`.
   Exit status: 0 no signal at the `--fail-on` level (default `high`), 1 such a signal,
   2 a usage or input error. The `formats` list of `proofkit lockdiff --help` names the lockfiles this
   build reads: npm `package-lock.json` v1-v4, `npm-shrinkwrap.json` and
   `node_modules/.package-lock.json`, `Cargo.lock`, `uv.lock`, `poetry.lock`, `pdm.lock`,
   hash-pinned `requirements*.txt`, `go.mod` and `go.sum` today (not yet `yarn.lock` or
   `pnpm-lock.yaml`). Both tools read the same formats.
3. **Neither is available, or lockdiff does not read the format**: say plainly that the
   summary is unverified. Use the package manager's own read-only views
   (`npm ls --all --package-lock-only`, `cargo tree --locked`, `go mod graph`) and a diff
   restricted to the version, source and hash lines, and do not tell the user the lockfile
   is free of tampering: that needs a tool that reads it as the installer does.

## Procedure

The examples run in a stand-in checkout made by `sh pr-checkout.sh <scenario>` (its main
branch is `origin/main`, the PR branch is checked out). In a real review you are already in
the checkout of the PR: skip that line.

### 1. See what the PR touches, without opening the lockfile

```console
$ sh pr-checkout.sh express
$ git log --format=%s origin/main..HEAD
Bump express from 4.22.3 to 5.3.0
$ git diff --stat origin/main
 package-lock.json | 500 ++++++++++++++++++++++++++++--------------------------
 package.json      |   2 +-
 2 files changed, 264 insertions(+), 238 deletions(-)
$ git diff origin/main -- package.json | grep '^[-+] '
-    "express": "^4.22.3"
+    "express": "^5.3.0"
```

The manifest diff is small: read it. The lockfile diff is not: summarise it (step 2). A
monorepo can change several lockfiles; list them with
`git diff --name-only origin/main | grep -E '(^|/)(package-lock|npm-shrinkwrap)\.json$'`
and summarise each. A lockfile that changes while no manifest does is normal for a
lockfile-only update (Dependabot security updates of transitive packages, Renovate lock file
maintenance), and is also what a hand-edited lockfile looks like, so the signals matter even
more there.

Check who opened the PR (`gh pr view --json author`, or the PR page): a "Bump X from A to
B" title from an account that is not `dependabot[bot]` or `renovate[bot]` is not a bot
update, whatever it looks like.

### 2. Summarise the lockfile change

```console
$ sh pr-checkout.sh express
$ proofkit lockdiff --git origin/main package-lock.json
npm lockfile v3: 69 -> 66 packages (68 -> 66 names)
4 added, 6 removed, 22 upgraded (17 major, 5 minor; 18 outside the old caret range), 0 downgraded; names with several versions 1 -> 0
signals: none
changes (20 of 33, most significant first):
  major      express 4.22.3 -> 5.3.0  (direct)
  major      accepts 1.3.9 -> 2.0.0
  major      body-parser 1.20.9 -> 2.4.0
  major      content-disposition 0.5.4 -> 2.0.1
  major      content-type 1.0.5 -> 2.1.0
  major      debug 2.6.9 -> 4.4.3
  major      finalhandler 1.3.2 -> 2.1.1
  major      fresh 0.5.2 -> 2.0.0
  minor      iconv-lite 0.4.24 -> 0.7.3  (outside ^0.4.24)
  major      media-typer 0.3.0 -> 1.1.1
  major      merge-descriptors 1.0.3 -> 2.0.0
  major      mime-types 2.1.35 -> 3.0.2
  major      negotiator 0.6.5 -> 1.1.0
  major      path-to-regexp 0.1.13 -> 8.4.2
  major      raw-body 2.5.3 -> 3.0.2
  major      send 0.19.2 -> 1.2.1
  major      serve-static 1.16.3 -> 2.2.1
  major      type-is 1.6.18 -> 2.1.0
  added      is-promise 4.0.0
  added      once 1.4.0
  ... 13 more (--top 0 lists all)
```

How to read it:

- **Header**: format and schema, package and name counts before and after, then the counts
  per kind. "outside the old caret range" counts upgrades that `^old` would not have
  allowed: every major, and a minor of a `0.x` package such as `iconv-lite 0.4 -> 0.7`,
  which semver treats as breaking.
- **signals**: tampering and supply-chain signals, most severe first (step 3). `none` means
  none of the [signal kinds](reference/signals.md) was found; it does not vouch for the code
  inside the new versions.
- **changes**: one line per package name, direct dependencies first, then downgrades,
  breaking and major upgrades, other changes, additions, removals, minor, patch and
  duplicate changes. `(direct)` marks a name the project's manifest declares (`direct dev`
  for a devDependency); everything else came in through another package. `-version` and
  `+version` lines are a duplicate copy lost or gained.
- Only 20 changes are listed; `--top 0` lists all. `--json` gives the same report as one
  JSON line for a script.

### 3. Signals decide first

If the summary lists a signal, review it before anything else: one high signal makes the
verdict "do not merge until explained", whatever the version changes look like.
[reference/signals.md](reference/signals.md) says, per signal, what it means, how to confirm
it against the registry and what to ask the author for. The tampered PR of the
[traps](#same-version-new-bytes-and-a-host-hidden-in-the-url) below shows two at once.

### 4. Dig into major changes, and only there

- **Direct majors** (`major ... (direct)`): read the package's own changelog or migration
  guide for that range and list what it breaks. Find it from the registry metadata, not from
  memory and not from a link in the PR description: see
  [reference/changelogs.md](reference/changelogs.md). For express 5 that is the
  [migration guide](https://expressjs.com/en/guide/migrating-5.html) and
  [History.md](https://github.com/expressjs/express/blob/master/History.md).
- **Transitive majors**: they are the parent's business while your code does not import
  them. Check whether it does. Code often imports a package it never declared, because an
  older parent installed it at the top of `node_modules`:

```console
$ sh pr-checkout.sh express
$ grep -rhoE "require\('[^'.][^']*'\)|from '[^'.][^']*'" src | sort -u
require('body-parser')
require('dotenv')
require('express')
$ grep -cE '"body-parser"' package.json
0
```

  `body-parser` is imported but not declared: the code gets whatever express installs, and
  this PR moves it from 1.20.9 to 2.4.0. Its
  [HISTORY.md](https://github.com/expressjs/body-parser/blob/master/HISTORY.md) lists the
  2.0.0 breaking changes (`req.body` left `undefined` when no body is parsed, the combined
  `bodyParser()` middleware removed, Node.js 18 required). Recommend declaring it, or using
  `express.json()` / `express.urlencoded()`.
- **Then grep the code for each breaking change the changelog lists.** For express 5, route
  paths with `*` or `?` stop working (a wildcard must be named, `/exports/*splat`; an
  optional parameter is written with braces, `/orders{/:id}`):

```console
$ sh pr-checkout.sh express
$ grep -nE "\.(get|post|put|patch|delete|all|use)\('[^']*[*?]" src/*.js
src/server.js:10:app.get('/orders/:id?', async (req, res) => {
src/server.js:18:app.get('/exports/*', (req, res) => {
```

- **Added packages** that no manifest declares: find which parent brought them
  (`npm ls <name> --package-lock-only`, needs npm) and whether they run an install script
  (lockdiff's `install-script` signal). A new package with an install script is worth a
  look at its source on the registry before the merge.
- **Minor, patch and duplicate changes**: no per-package reading. Count them in the report.
- **Engines**: a major often raises the minimum runtime (express 5 and body-parser 2 need
  Node.js 18); compare with the project's `engines` and CI matrix.

### 5. Verdict

Lead with the verdict, then the evidence, short:

```text
Verdict: request changes. express 5 is a major upgrade and this code uses two route
patterns and one undeclared package that it breaks.

- Lockfile (lockdiff): 33 changes, 17 majors, all brought by express 4.22.3 -> 5.3.0; no
  security signals.
- Breaking for this repository:
  - src/server.js:10 '/orders/:id?' and :18 '/exports/*' use path syntax express 5 rejects
    (migration guide: https://expressjs.com/en/guide/migrating-5.html).
  - body-parser is imported but not declared; this PR moves it from 1.20.9 to 2.4.0
    (https://github.com/expressjs/body-parser/blob/master/HISTORY.md).
- Needs Node.js 18+: package.json engines already says >=18.
- To merge: rewrite the two routes, declare body-parser ^2 or switch to express.json().
```

Say which checks were not run (no network for the changelog, no npm for `npm ls`) instead
of filling the gap from memory.

## Traps, each shown by running it

### Same version, new bytes, and a host hidden in the URL

A ten-line lockfile change with a one-package title. lockdiff exits 1 on a high signal:

```console
$ sh pr-checkout.sh dotenv
$ git diff --stat origin/main
 package-lock.json | 10 +++++-----
 1 file changed, 5 insertions(+), 5 deletions(-)
$ proofkit lockdiff --git origin/main package-lock.json; echo "exit=$?"
npm lockfile v3: 66 -> 66 packages (66 -> 66 names)
0 added, 0 removed, 1 upgraded (1 minor), 0 downgraded; names with several versions 0 -> 0
signals: 2 high, 0 medium, 0 low
  high   integrity-changed   ms@2.1.3 (node_modules/ms)
         sha512-6FlzubTLZG3J2a/NVCAleEhjzq5oxgHyaCU9yYXvcLsvoVaHJq/s5xXI6/XXP6tz7R9xAOtHnSO/tXtF3WRTlA== -> sha512-sGkPx+VjMtmA6MX27oA4FBFELFCZZ4S4XqeGOXCv68tT+jb3vk/RyaKWP0PTKyWtmLSM0b+adUTEvbs1PEaH2w==
  high   new-host            debug@4.4.3 (node_modules/debug)
         evil.example
changes (1):
  minor      dotenv 16.4.7 -> 16.6.1  (direct)
exit=1
```

- `integrity-changed`: `ms` is still 2.1.3, but the lockfile now expects other bytes. The
  registry publishes one tarball per version; `npm view ms@2.1.3 dist.integrity` prints the
  hash it serves, and the old one matches it. Nothing in the title mentions `ms`.
- `new-host`: `https://registry.npmjs.org@evil.example/debug/-/debug-4.4.3.tgz` reads as the
  npm registry, but everything before `@` is a user name: npm downloads from `evil.example`.

Do not merge; ask where the edit came from, and have the lockfile regenerated by the
package manager from the base branch (`npm install --package-lock-only` on a clean checkout)
rather than patched.

### A patch release that starts running code on install

```console
$ sh pr-checkout.sh es5-ext
$ git log --format=%s origin/main..HEAD
Update dependency es5-ext to v0.10.62
$ proofkit lockdiff --git origin/main package-lock.json; echo "exit=$?"
npm lockfile v3: 8 -> 8 packages (7 -> 7 names)
0 added, 0 removed, 2 upgraded (1 minor, 1 patch), 0 downgraded; names with several versions 1 -> 1
signals: 0 high, 1 medium, 0 low
  medium install-script      es5-ext@0.10.62 (node_modules/es5-ext)
         es5-ext 0.10.53 without one
changes (2):
  patch      es5-ext 0.10.53 -> 0.10.62  (direct)
  minor      next-tick 1.0.0 -> 1.1.0
exit=0
$ proofkit lockdiff --fail-on medium --git origin/main package-lock.json > /dev/null; echo "exit=$?"
exit=1
```

A patch bump, and from now on `npm install` runs a `postinstall` script of this package on
every developer machine and CI runner. Medium signals do not fail the default exit status,
so read the `signals:` line rather than trusting `exit=0`, and use `--fail-on medium` in CI
if new install scripts must be approved. See what the script runs before the merge
(`npm view es5-ext@0.10.62 scripts.postinstall`, then the file it loads, in the package's
source on the registry). The script arrived in 0.10.54, whose
[changelog](https://github.com/medikoo/es5-ext/blob/main/CHANGELOG.md) entry says only "Give
Peace a Chance": the registry metadata, not the changelog, is where to look.

### Other things a line diff gets wrong

- **Duplicate keys**: npm keeps the last of two `"resolved"` keys in one entry, a reviewer
  reads the first (`duplicate-key`).
- **lockfileVersion 2** keeps two copies of the tree: npm 6 installs from `dependencies`,
  npm 7+ from `packages`. A diff can show one honest copy while the other differs
  (`sections-disagree`).
- **lockfileVersion 1** records neither install scripts nor which packages are direct; the
  report says so in its notes, and `install-script` cannot be raised for it.
- **Merge-conflict markers**: lockdiff refuses the file. Resolve a lockfile conflict by
  regenerating it with the package manager, never by picking hunks.
