---
name: glob-dialects
description: Answers whether a glob pattern selects a path the way the tool that reads it does (.gitignore, .dockerignore, .prettierignore, ESLint ignores and .eslintignore, tsconfig include/exclude, Jest testMatch, GitHub Actions paths and paths-ignore, CODEOWNERS, package.json files and .npmignore, EditorConfig sections, fast-glob/tinyglobby/minimatch/picomatch calls), by running globdiff and the tool's own dry-run listing instead of guessing. Use when writing, reviewing or debugging such a pattern, or when the user asks "why does this pattern not match", "why is this file still ignored", "why is this file in my Docker image", "why does Jest not find my tests", "why did my workflow not run", "who owns this file", "what does npm publish". Also for Korean requests about 글롭 패턴, 무시 파일, 패턴이 왜 안 맞아, 도커 이미지에 파일이 들어가, 테스트 파일을 못 찾아, 워크플로가 안 돌아.
---

# Glob dialects

`*.log` ignores `sub/a.log` in `.gitignore` and does **not** exclude it in `.dockerignore`.
`build` in `.prettierignore` reaches `lib/build/`, in ESLint's `ignores` it does not.
`[!_]` means "not `_`" to git and bash, and "`!` or `_`" to Jest. `?` is "any one character"
in tsconfig and "the previous character is optional" in a GitHub Actions `paths` filter.
The same line selects different files depending on which file it sits in, and the reader
is rarely the glob library people think of.

**Never decide from memory whether a pattern matches a path.** Find which tool reads the
file, then ask globdiff (for the glob libraries it models) or the tool's own dry-run listing
(for the tool's own rules), and report what they printed.

## Tools, in order of preference

1. **MCP tools of the proofkit server** (`proofkit mcp`), if it is connected (the plugin registers it). For a
   real checkout, `gitignore_check` (`paths`) gives git's verdict, the deciding file and
   line, whether the path is tracked and rules that never apply; `gitignore_whatif` previews
   a `.gitignore` edit; `codeowners_lookup` (`paths`) gives GitHub's owners and the deciding
   line; `editorconfig_resolve` the effective `.editorconfig` properties. A `glob_match`
   tool (patterns × paths × dialects) is planned; until it is listed, use the CLI below for
   everything else.
2. **`proofkit globdiff`**, and **`proofkit codeowners`** for CODEOWNERS. Both are in the one
   `proofkit` binary, without dependencies. If it is missing and `cargo` is available:

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit globdiff [-d IDS] PATTERN PATH...` compares dialects,
   `proofkit globdiff match -d ID PATTERN PATH...` answers for one,
   `proofkit globdiff list -d gitignore -f FILE PATH...` (or `-d dockerignore`) applies a
   whole pattern file (last match wins, `!` re-includes), `proofkit globdiff dialects` lists
   the ids. Options `--dot`, `--nocase`, `--match-base`, `--posix`, `--dir`, `--json`.
   `proofkit globdiff list -d gha --filter paths -p PATTERN... CHANGED_FILE...` says whether
   a workflow with that `paths:` list runs for a push of those files (also `paths-ignore`,
   `branches`, `tags`; GitHub's answers were recorded on github.com).
   `proofkit codeowners FILE PATH...` prints each path's owners as GitHub and as
   gitignore-based tools read the file. Standalone `globdiff` and `codeowners` binaries from
   an earlier install behave the same.
3. **The tool itself**, always the last word for the user's project, because it adds rules
   no glob library has (base directory, which ignore files count, defaults). Each has a
   dry run that lists what it selects; they are in the table below. globdiff also models
   `.dockerignore` (BuildKit), Python's `fnmatch`, `PurePath.match` (3.11, 3.12, 3.13+),
   `full_match` and `glob.glob`, Go's `path.Match` / `filepath.Match`, and GitHub's
   workflow filters (`-d gha`, recorded on github.com); for anything else, use the dry run
   or the documentation linked in
   [reference/dialects.md](reference/dialects.md), and say that the answer is not
   tool-checked when you could not run anything.

## Procedure

### 1. Find the file and the tool that reads it

```console
$ find . -name .gitignore -o -name .dockerignore -o -name '*.Dockerfile.dockerignore' -o -name .prettierignore -o -name .eslintignore -o -name '.npmignore' -o -name CODEOWNERS -o -name 'eslint.config.*' -o -name 'tsconfig*.json' -o -name 'jest.config.*' | sort
./.dockerignore
./.github/CODEOWNERS
./.gitignore
./eslint.config.mjs
./tsconfig.json
$ grep -nE '"(files|testMatch|testPathIgnorePatterns)"|paths(-ignore)?:' package.json .github/workflows/*.yml
package.json:4:  "files": ["dist", "*.js"],
package.json:6:    "testMatch": ["**/[!_]*.test.js"]
.github/workflows/ci.yml:3:    paths:
```

| File or setting | Read by | Anchored at | A pattern without `/` | Dry run that lists the truth |
|---|---|---|---|---|
| `.gitignore`, `.git/info/exclude` | git | the file's directory | any depth | `git check-ignore -v PATH`, `git ls-files -o -i --exclude-standard` |
| `.dockerignore` (context root), `NAME.Dockerfile.dockerignore` | `docker build` (BuildKit: Go `filepath.Match` + `**`) | context root, always | **root only** | build a context listing ([below](#dockerignore-anchored-at-the-context-root-and-exceptions-work)) |
| `.prettierignore`, plus `.gitignore` | Prettier 3 (gitignore syntax) | the directory Prettier runs in | any depth | `prettier --list-different .`, `prettier --file-info PATH` |
| `eslint.config.*` `ignores` / `globalIgnores()` | ESLint 9-10 flat config (minimatch, `dot: true`) | the config file's directory | **root only** | `eslint --format json .`, or lint one file: a warning says it is ignored |
| `.eslintignore` | nothing since ESLint 10 (eslintrc only) | – | – | ESLint 10 warns `ESLintIgnoreWarning` and lints the files |
| tsconfig `include` / `exclude` | TypeScript's own matcher: `*`, `?`, `**/` only | the tsconfig's directory | root only | `tsc -p tsconfig.json --listFilesOnly` |
| Jest `testMatch` | picomatch 4 (Jest 30), `dot: true` | **absolute** path | matches nothing | `jest --listTests` |
| Jest `testPathIgnorePatterns`, `coveragePathIgnorePatterns`, `modulePathIgnorePatterns` | **regular expressions**, not globs | absolute path, substring | – | `jest --listTests` |
| GitHub Actions `on.<push\|pull_request>.paths`, `paths-ignore` | GitHub's own filter (Go regexp) | repository root, whole path | root only | `proofkit globdiff list -d gha --filter paths -p PATTERN... FILE...` |
| `CODEOWNERS` (`.github/`, root, `docs/`) | GitHub (gitignore-like, no `!`, `[ ]` is an error) | repository root | any depth | `proofkit codeowners FILE PATH` |
| `package.json` `files`, `.npmignore` | npm (npm-packlist) | package root | root only | `npm pack --dry-run` |
| `.editorconfig` `[section]` | EditorConfig cores | the file's directory | any depth | `proofkit globdiff -d editorconfig` |
| fast-glob, tinyglobby, globby, Vite/Rollup filters, micromatch, minimatch in code | the library and version in the lockfile | the `cwd` option | root only | `proofkit globdiff -d minimatch10,picomatch4 --posix ...` |

Every row is backed by a run of the tool or by its documentation:
[reference/dialects.md](reference/dialects.md) has the rules per file, the evidence, and the
traps not repeated below.

### 2. Ask with the paths that matter, including the ones that should NOT match

Take the user's pattern and the paths from their bug report, then add the neighbours that
separate the dialects: the same name one directory deeper, a dotfile, the directory itself,
a name with `_` or `!`, a file under an excluded directory.

```console
$ proofkit globdiff -d gitignore,minimatch10,picomatch4,bash '*.log' a.log sub/a.log
*.log  vs  a.log
  yes    minimatch10   minimatch 10.2.6
  yes    picomatch4    picomatch 4.0.7
  yes    bash          bash 5.3 (globstar, extglob)
  yes    gitignore     gitignore (git 2.56)
  => agree
*.log  vs  sub/a.log
  no     minimatch10   minimatch 10.2.6
  no     picomatch4    picomatch 4.0.7
  no     bash          bash 5.3 (globstar, extglob)
  yes    gitignore     gitignore (git 2.56)
  => DIFFER
```

Exit status: 0 the dialects agree (or, for `match`/`list`, every path is selected), 1 they
differ (or a path is not selected), 2 a usage error or a pattern a dialect cannot model.

### 3. When the tool has its own rules, run its dry run too

globdiff answers for the glob library; the tool decides what is compared with what. Jest
matches `testMatch` against absolute paths, ESLint and Docker anchor every pattern, Prettier
only reads ignore files in the directory it runs in. When the project is available, run the
dry run from the table and quote it. When it is not, say which rule you are relying on and
link the row of [reference/dialects.md](reference/dialects.md).

### 4. Fix, then ask again

Prefer a pattern every reader of that file agrees on (`**/*.log` instead of `*.log` where a
file may be read by more than one tool), re-run the same command on the fixed pattern and
on the neighbour paths, and show both results.

### 5. Report

Name the file, the tool that reads it and its version when it matters, the path the user
asked about, what that tool does with it (with the command output), why (the rule, one
sentence), and the fixed pattern with its re-run.

## Traps, each shown by running it

### `.gitignore`: a `!` line cannot reach into an ignored directory

```console
$ cat .gitignore
build/
!build/keep.js
*.log
$ proofkit globdiff list -d gitignore -f .gitignore build/keep.js sub/a.log
yes	build/keep.js	parent directory build/ excluded by line 1: build/
yes	sub/a.log	line 3: *.log
```

git never looks inside `build/`, so line 2 never runs. Ignore the directory's contents
instead of the directory:

```console
$ proofkit globdiff list -d gitignore -p 'build/*' -p '!build/keep.js' build/keep.js build/out.js
no	build/keep.js	line 2: !build/keep.js
yes	build/out.js	line 1: build/*
```

(`yes` means ignored.) In a real checkout, `git check-ignore -v --no-index PATH` names the
file and line that decides, and a path that is already tracked is not affected by
`.gitignore` at all: `git rm --cached PATH` first.

### `.dockerignore`: anchored at the context root, and exceptions work

Recorded with the matcher `docker build` uses (moby/patternmatcher 0.6.1 through fsutil, the
versions BuildKit pins; the cases are in
[results.md](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md);
`proofkit globdiff list -d dockerignore -f .dockerignore PATH...` gives the same answers and names
the deciding line):

| `.dockerignore` | excluded from the context |
|---|---|
| `*.log` | `a.log` only; `sub/a.log` is sent |
| `**/*.log` | `a.log`, `sub/a.log`, `sub/deep/a.log` |
| `build` or `/build/` | `build/**`; `lib/build/gen.js` is sent |
| `build` then `!build/keep.js` | `build/out.js` only: `keep.js` is sent |
| `!README.md` then `*.md` | `README.md`: the last matching line wins |
| `*` then `!src` | everything outside `src/`; **`src/.env` is sent** |

So a `.gitignore` copied to `.dockerignore` leaks every nested match into the image. Use
`**/` for "at any depth", and put exceptions after the lines they except. The file must be
at the root of the build context (not next to a Dockerfile elsewhere, unless it is named
`<Dockerfile name>.dockerignore`), and `Dockerfile` and `.dockerignore` are always sent
([Docker docs](https://docs.docker.com/build/concepts/context/#dockerignore-files)). To see
the real context of the user's build (needs a Docker daemon):

```sh
printf 'FROM busybox\nCOPY . /ctx\nRUN find /ctx -type f | sort\n' |
  docker build --no-cache --progress=plain -f- .
```

### Jest `testMatch`: `[!_]` is "`!` or `_`", and relative patterns match nothing

Jest 30 matches `testMatch` with picomatch 4 against absolute paths:

```console
$ proofkit globdiff match -d picomatch4 --dot '**/[!_]*.test.js' /home/me/app/src/_helper.test.js /home/me/app/src/app.test.js
yes	/home/me/app/src/_helper.test.js
no	/home/me/app/src/app.test.js
$ proofkit globdiff match -d picomatch4 --dot '**/[^_]*.test.js' /home/me/app/src/_helper.test.js /home/me/app/src/app.test.js
no	/home/me/app/src/_helper.test.js
yes	/home/me/app/src/app.test.js
$ proofkit globdiff match -d picomatch4 --dot 'src/**/*.test.js' /home/me/app/src/app.test.js
no	/home/me/app/src/app.test.js
```

`jest --listTests` agrees on all three (recorded with Jest 30.5.2). Write `[^_]` in Jest,
start patterns with `**/` or `<rootDir>/`, and remember that the default `testMatch` runs
every JavaScript and TypeScript file under `__tests__/`, fixtures and helpers included. fast-glob and
tinyglobby pass picomatch `posix: true`, where `[!_]` means "not `_`" (globdiff `--posix`).
`testPathIgnorePatterns` takes regular expressions: `**/util/**` makes Jest stop with
`Invalid regular expression ... Nothing to repeat`; write `/util/`.

### ESLint flat config: anchored, and `.eslintignore` is gone

ESLint's flat config (ESLint 9 and 10; 10.16 uses minimatch 11) matches `ignores` with
`dot: true`, relative to the config file, and a slashless pattern is not "any depth":

```console
$ proofkit globdiff match -d minimatch11 --dot '*.test.js' src/app.test.js
no	src/app.test.js
$ proofkit globdiff match -d minimatch11 --dot '**/*.test.js' src/app.test.js
yes	src/app.test.js
```

Recorded with ESLint 10.16.0: `ignores: ["build"]` ignores `build/` but lints
`lib/build/gen.js` (`**/build/` reaches both); `ignores` in an object that also has `rules`
or `files` only limits that object, the files are still linted; `build/**` followed by
`!build/keep.js` keeps `keep.js` ignored (use `build/**/*`); `.eslintignore` and
`.gitignore` are not read (ESLint 10 prints `ESLintIgnoreWarning: The ".eslintignore" file
is no longer supported`). Move `.eslintignore` lines into a global `ignores`, adding `**/`
to slashless ones, or load a gitignore-style file with `includeIgnoreFile` from
`eslint/config` ([ESLint docs](https://eslint.org/docs/latest/use/configure/ignore#include-gitignore-files)).

### GitHub Actions `paths`: `?` and `+` repeat the previous character

GitHub runs the filter on its servers; `proofkit globdiff -d gha` reproduces its answers, which were
recorded on github.com (1,247 workflow runs), and the
[filter pattern cheat sheet](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#filter-pattern-cheat-sheet)
gives the documented rules. For the fixture's `ci.yml` (`'src/**'`, `'*.md'`):

```console
$ proofkit globdiff list -d gha --filter paths -p 'src/**' -p '*.md' docs/guide.md README.md; echo "exit=$?"
not included	docs/guide.md
included	README.md	line 2: *.md
=> runs (paths)
exit=0
$ proofkit globdiff match -d gha '**/README.md' xREADME.md
yes	xREADME.md
$ proofkit globdiff match -d gha '[!a]b' xb
throws	xb	GitHub refuses the workflow: `!` inside `[]` (only ASCII letters and digits)
```


- `*` does not match `/`: `'*.md'` is the root only; `'**.md'` or `'**/*.md'` is every
  directory. Patterns are matched against the whole path from the repository root.
- `?` means "zero or one of the preceding character" and `+` "one or more of it":
  `'*.jsx?'` matches `page.js` and `page.jsx`. GitHub turns the pattern into a regular
  expression, so a `?` first in the pattern makes the start optional (`'?a'` matches every
  path ending in `a`), `**/README.md` also matches `xREADME.md`, `\d` and `\b` are regex
  escapes, and braces are literal (`'*.{js,ts}'` matches neither).
- `[]` takes only letters, digits and `a-z`-style ranges; `[!a]`, `[_]`, `[.]` and
  `a/***` make the **whole workflow file fail to load** (it never runs). Write `[^a]` to
  negate.
- `/docs/**` and `docs/` match nothing: changed files have no leading `/` and are files,
  not directories. Write `docs/**`.
- Order matters: a `!` pattern after a match excludes, a later positive pattern
  re-includes, in `paths-ignore` too. A list of only `!` patterns loads but never runs;
  `paths` and `paths-ignore` cannot be combined on one event. Quote patterns that start
  with `*`, `[` or `!` in YAML.
- A workflow skipped by a path filter leaves its required checks **Pending**, which blocks
  merging. Pushes of more than 1,000 commits always run; a diff of more than 3,000 files
  may not. Tag pushes ignore path filters.

### CODEOWNERS: `dir/*` is one level on GitHub, and `!` does nothing

```console
$ proofkit codeowners .github/CODEOWNERS apps/web.js apps/web/index.js sub/a.log docs/guide/x.md; echo "exit=$?"
apps/web.js	@acme/apps	@acme/apps	ok
apps/web/index.js	(none)	@acme/apps	github-unowned
sub/a.log	@acme/ops	@acme/ops	ok
docs/guide/x.md	@acme/docs	@acme/docs	ok
exit=1
```

The columns are GitHub's answer and a gitignore-based linter's. Use `/apps/` for the whole
tree under the root's `apps`, `apps/` for every `apps` directory at any depth. `!` is not negation in CODEOWNERS and an unescaped `[ ]` makes the line an error that GitHub skips, the last
matching line wins, and paths are case-sensitive
([GitHub docs](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners#codeowners-syntax)).

### tsconfig `include`, `package.json` `files`, Prettier

Recorded runs, details and links in [reference/dialects.md](reference/dialects.md):

- tsconfig (TypeScript 6.0.3 and 7.0.2 answer alike): braces are not supported,
  `"src/**/*.{ts,tsx}"` finds nothing (`error TS18003: No inputs were found`); `*` and `**/`
  skip names starting with `.` unless the pattern spells the dot; `exclude` only filters
  what `include` found, an imported file is still compiled.
- npm `files`: `"*.js"` packs root files only; without `files`, a root `.gitignore` decides
  and `.env` is published unless something ignores it; a root `.npmignore` does not remove
  what `files` lists. `npm pack --dry-run` is the only reliable check.
- Prettier 3 reads `.gitignore` as well as `.prettierignore`, from the directory it runs in
  only: running it in a subdirectory skips the root's ignore files. The two files are
  applied separately, so a `!` line in `.prettierignore` does not un-ignore what
  `.gitignore` ignores (it does work against an earlier line of the same file).
