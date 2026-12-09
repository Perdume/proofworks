# Which tool reads which pattern file, and how

Each section names the reader, the rule that differs from a plain glob library, the dry run
that shows the truth in a real project, and the evidence. "Recorded" links point to
[research/glob-dialects/results.md](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md),
where `research/glob-dialects/run.mjs` asked the real tool on a small tree (git 2.43,
moby/patternmatcher 0.6.1 + fsutil as pinned by BuildKit, Prettier 3.10.2, ESLint 10.16.0,
TypeScript 6.0.3 and 7.0.2, Jest 30.5.2, npm 10.9.9). Where the reader runs on a vendor's
server (GitHub), the vendor's documentation is linked instead.

## `.gitignore`, `.git/info/exclude`, `core.excludesFile`

- **Reader**: git's wildmatch. globdiff `gitignore` is one line, checked against git 2.56.1;
  `proofkit globdiff list -d gitignore` applies a whole file.
- **Base**: the directory of the `.gitignore`. A pattern with a `/` at the start or in the
  middle is anchored there; one without (a trailing `/` does not count) matches at any depth
  ([git docs](https://git-scm.com/docs/gitignore#_pattern_format); recorded:
  [slashless](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignoreslashless), [leading-slash](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignoreleading-slash), [bare-name](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignorebare-name), [middle-slash](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignoremiddle-slash)).
- `*` matches dotfiles (`.env`); `**/`, `/**` and `/**/` are the only special double stars.
- **Re-include**: the last matching line wins, but a file inside an excluded directory
  cannot be re-included, because git does not read the directory. `build/` + `!build/keep.js`
  keeps `keep.js` ignored; `build/*` + `!build/keep.js` works (recorded:
  [dir-then-reinclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignoredir-then-reinclude), [contents-then-reinclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#gitignorecontents-then-reinclude)).
- Tracked files are not affected; `git rm --cached` first.
- **Dry run**: `git check-ignore -v --no-index PATH...` (file, line and pattern that decide),
  `git ls-files -o -i --exclude-standard` (every ignored untracked file).

## `.dockerignore`

- **Reader**: the `docker build` client and BuildKit: moby/patternmatcher's `ignorefile`
  cleans each line, `patternmatcher` turns it into a Go regular expression (`*`, `?`, `**`,
  bracket expressions passed to Go's regexp), then fsutil walks the context.
  globdiff models it: `proofkit globdiff list -d dockerignore -f .dockerignore PATH...`.
- **Base**: the root of the build context, for every pattern. Leading and trailing `/` are
  dropped. A pattern without `/` therefore matches **at the root only**: `*.log` excludes
  `a.log` and sends `sub/a.log`; `**/*.log` reaches every level (recorded:
  [slashless](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreslashless), [globstar](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreglobstar), [bare-name](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignorebare-name), [slashes-stripped](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreslashes-stripped), [middle-slash](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoremiddle-slash)).
- `*` matches dotfiles: `*` excludes `.env`.
- **Exceptions**: `!` lines re-include, also inside an excluded directory (the walk enters
  it): `build` + `!build/keep.js` sends `keep.js`. The last matching line wins, so an
  exception before the exclusion it should except does nothing (recorded:
  [dir-then-reinclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoredir-then-reinclude), [exception-first](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreexception-first), [exception-last](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreexception-last)).
- An allow-list (`*` then `!src`) re-includes everything under `src/`, `src/.env` and other
  secrets included ([allowlist](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#dockerignoreallowlist)); add `src/**/.env` after it.
- **Which file**: `.dockerignore` at the context root; a Dockerfile-specific
  `<name>.Dockerfile.dockerignore` next to that Dockerfile wins over it. `Dockerfile` and
  `.dockerignore` are always sent but cannot be `COPY`'d when excluded
  ([Docker docs](https://docs.docker.com/build/concepts/context/#dockerignore-files)).
- **Dry run** (needs a daemon): build a throwaway image that lists the context, as in
  SKILL.md. `docker build` prints the size of the transferred context too; a large
  `transferring context` line is a hint that a pattern missed nested files.

## `.prettierignore` (and `.gitignore`)

- **Reader**: Prettier 3, gitignore syntax ([Prettier docs](https://prettier.io/docs/ignore)).
  `build` ignores `lib/build/` too, like git ([prettierignore-bare-name](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#prettierprettierignore-bare-name)).
- **Which files**: `.gitignore` and `.prettierignore` in the directory Prettier runs in
  (`--ignore-path` replaces both); `node_modules` and VCS directories by default. Running in
  a subdirectory skips the root's files ([run-from-subdirectory](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#prettierrun-from-subdirectory)).
- The two files are applied separately: a file ignored by `.gitignore` stays ignored even if
  `.prettierignore` says `!file`; within one file a later `!` line works
  ([reinclude-across-files](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#prettierreinclude-across-files), [reinclude-file-across-files](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#prettierreinclude-file-across-files),
  [reinclude-within-prettierignore](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#prettierreinclude-within-prettierignore)).
- **Dry run**: `prettier --file-info PATH` prints `"ignored": true|false`;
  `prettier --list-different .` lists what it would touch.

## ESLint: `eslint.config.*` `ignores`, `globalIgnores()`, `.eslintignore`

- **Reader**: `@eslint/config-array` with minimatch and `dot: true` (ESLint 10.16: minimatch
  11). globdiff `minimatch11 --dot` gives the glob answer.
- **Base**: the directory of the config file (of the current directory for `--config` and
  `--ignore-pattern`). Patterns are anchored: `build` is `./build` only; write `**/build/`
  for every level; `*.test.js` matches no file below the root, `**/*.test.js` does
  ([ESLint docs](https://eslint.org/docs/latest/use/configure/ignore); recorded:
  [bare-name](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintbare-name), [globstar-dir](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintglobstar-dir), [slashless-file](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintslashless-file), [globstar-file](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintglobstar-file)).
- **Global or not**: an object with only `ignores` (or `globalIgnores([...])`) ignores files
  for the whole run. `ignores` next to `files`, `rules` or other keys only stops that object
  from applying: the files are still linted ([ignores-next-to-rules](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintignores-next-to-rules)).
- **Re-include**: `dir/**` ignores the directory itself and nothing in it can come back;
  `dir/**/*` + `!dir/keep.js` works ([dir-then-reinclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintdir-then-reinclude), [contents-then-reinclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintcontents-then-reinclude)).
- **Defaults**: `**/node_modules/` and `.git/` are ignored; `.gitignore` is not read
  ([gitignore-not-read](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslintgitignore-not-read)); use `includeIgnoreFile` from `eslint/config`.
- **`.eslintignore`** belonged to the eslintrc format, which ESLint 10 removed
  ([migration guide](https://eslint.org/docs/latest/use/migrate-to-10.0.0)): ESLint 10
  prints `ESLintIgnoreWarning: The ".eslintignore" file is no longer supported` and lints
  the files ([eslintignore-file](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#eslinteslintignore-file)). Moving lines over: a slashless line gets `**/` in front (`build` becomes
  `**/build/`, `*.min.js` becomes `**/*.min.js`); a line with a slash keeps its meaning.
- **Dry run**: `eslint --format json .` lists linted files; `eslint PATH` on an ignored file
  warns `File ignored because of a matching ignore pattern`.

## tsconfig.json `include`, `exclude`, `files`

- **Reader**: TypeScript's own matcher. Only `*` (not `/`), `?` (one character, not `/`) and
  `**/` are special ([TS docs](https://www.typescriptlang.org/tsconfig/#include)). No braces:
  `src/**/*.{ts,tsx}` finds nothing and `tsc` stops with `error TS18003: No inputs were
  found` ([braces](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6braces)). TypeScript 6.0.3 and 7.0.2 answered every case alike.
- **Base**: the tsconfig's directory. A last segment without a wildcard or extension is a
  directory: `src` = everything with a supported extension below `src` ([directory](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6directory));
  `src/*` is one level ([star](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6star)). No `include` and no `files` means `**/*`
  ([no-include](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6no-include)). `.js` files only with `allowJs`.
- **Dot names**: `*` and `**/` skip files and directories whose name starts with `.`;
  spell the dot to include them (`src/.cache/*`, `src/.*.ts`) ([globstar](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6globstar), [dot-explicit](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6dot-explicit)).
- **`exclude`** only filters what `include` found. An excluded file that is imported,
  referenced or listed in `files` is still compiled ([exclude](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#tsc-6exclude); TS docs above).
- **Dry run**: `tsc -p tsconfig.json --listFilesOnly` (lib files first; filter by your path).

## Jest: `testMatch`, `testPathIgnorePatterns` and friends

- **Reader**: `testMatch` goes through jest-util's `globsToMatcher`, picomatch 4 with
  `{dot: true}` in Jest 30 (the Jest docs still say micromatch). globdiff
  `picomatch4 --dot`.
- **Base**: the absolute path of each file. `src/**/*.test.js` matches nothing; write
  `**/src/**/*.test.js` or `<rootDir>/src/**/*.test.js` ([relative](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestrelative), [rootdir](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestrootdir)).
- `[!_]` is a class of `!` and `_` in picomatch without `posix`, so `**/[!_]*.test.js` runs
  only the `_` files. `[^_]` means "not `_`" ([bang-bracket](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestbang-bracket), [caret-bracket](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestcaret-bracket);
  [globdiff FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/globdiff/FINDINGS.md#bang-bracket)).
- The default `testMatch` is `**/__tests__/**/*.?([mc])[jt]s?(x)` and
  `**/?(*.)+(spec|test).?([mc])[jt]s?(x)`: helpers and fixtures inside `__tests__/` run as
  test files ([default](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestdefault)). `testMatch` and `testRegex` cannot both be set
  ([Jest docs](https://jestjs.io/docs/configuration#testmatch-arraystring)).
- `testPathIgnorePatterns`, `coveragePathIgnorePatterns`, `modulePathIgnorePatterns`,
  `transformIgnorePatterns`, `watchPathIgnorePatterns` are **regular expressions** searched
  in the absolute path. A glob there either throws (`**/util/**`: `Nothing to repeat`,
  [ignore-is-regex](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#jestignore-is-regex)) or matches more than meant (`.` is any character). Write
  `/util/` or `<rootDir>/build/`.
- **Dry run**: `jest --listTests`.

## GitHub Actions `on.<push|pull_request|pull_request_target>.paths`, `paths-ignore`, `branches`, `tags`

- **Reader**: GitHub's server: the pattern becomes a Go regular expression (`*` →
  `[^/]*`, `**` → `.*`, `**/` → `.*/?`, `?` `+` `[]` `\x` kept, the rest literal,
  anchored `^…$`). `proofkit globdiff -d gha` reproduces the answers recorded on github.com
  (1,247 runs). Rules from the
  [workflow syntax docs](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#onpushpull_requestpull_request_targetpathspaths-ignore)
  and the [filter pattern cheat sheet](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#filter-pattern-cheat-sheet):
- Whole path from the repository root. `*` does not match `/`, `**` matches anything:
  `'*.js'` is root files only, `'**.js'` and `'**/*.js'` are every `.js` file,
  `docs/*` is direct children, `docs/**` the whole tree.
- `?` is "zero or one of the preceding character", `+` "one or more of it"
  (`'*.jsx?'` = `.js` or `.jsx`; `v[12].[0-9]+.[0-9]+` for versions). `[]` holds only
  `a-z`, `A-Z`, `0-9` ranges; anything else inside `[]` (`[!a]`, `[_]`) makes the workflow
  fail to load. To match `?`, `+`, `[` literally, escape them with `\`; `\d`, `\w`, `\s`,
  `\b` keep their regex meaning. A leading `?` makes the start optional (`?a` = ends in
  `a`), `**/x` also matches `ax`, braces are literal.
- `paths`: the workflow runs if at least one changed file matches. Order matters: a `!`
  pattern after a match excludes, a positive pattern after that re-includes. At least one
  pattern must be positive (a list of only `!` patterns loads and never runs).
  `paths-ignore`: the workflow is skipped only when every changed file matches; `!`
  re-includes there too. The two cannot be combined on one event; `branches` and `paths` must both
  pass.
- YAML: quote patterns that start with `*`, `[` or `!` (unquoted `**/README.md` is a parse
  error and the workflow never runs).
- Skipped by a filter, the workflow's required checks stay **Pending** and block the merge.
  Pushes of more than 1,000 commits and diffs that time out always run; when the diff has
  more than 3,000 files, matches beyond the first 3,000 are not seen. Path filters are not
  evaluated for tag pushes.
- **Check**: no dry run. Take the changed file list (`git diff --name-only BASE...HEAD`
  for a pull request, `BEFORE..AFTER` for a push) and run
  `proofkit globdiff list -d gha --filter paths -p PATTERN... FILE...` (exit 0: the workflow runs).
  `--filter branches` / `tags` take ref names (`main`, `v1.2`), one answer each.

## CODEOWNERS

- **Reader**: GitHub. The first of `.github/CODEOWNERS`, `CODEOWNERS`, `docs/CODEOWNERS`
  counts; the last matching line wins; paths are case-sensitive; files over 3 MB are not
  loaded ([GitHub docs](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners#codeowners-syntax)).
- Mostly gitignore rules, except: `!` negation and `\#` do not work, an unescaped `[` or
  `]` makes the line invalid (GitHub's syntax check), and a
  trailing single wildcard is one level: `apps/*` owns `apps/web.js`, not
  `apps/web/index.js`, while gitignore-based tools (the `ignore` npm package,
  `codeowners-utils`, many linters) say it does.
- A line with a pattern and no owner removes ownership for what it matches.
- Invalid lines are skipped silently; GitHub highlights them when the CODEOWNERS file is
  viewed, and `gh api repos/OWNER/REPO/codeowners/errors` lists them.
- **Check**: `proofkit codeowners FILE PATH...` gives GitHub's answer next to the gitignore-based
  one; the `codeowners` crate is checked against
  [hmarr/codeowners](https://github.com/hmarr/codeowners) (5,352 cases).

## package.json `files`, `.npmignore`

- **Reader**: npm-packlist inside npm. `files` lists what to include, gitignore-style;
  without it everything is included except what `.npmignore` (or, if there is none,
  `.gitignore`) excludes ([npm docs](https://docs.npmjs.com/cli/v10/configuring-npm/package-json#files)).
- `"*.js"` packs root files only ([files-star](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#npmfiles-star)); `"lib"` packs the whole directory;
  `"!lib/**/*.test.js"` after it removes the tests ([files-negate](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#npmfiles-negate)).
- `files` beats the root `.gitignore` and `.npmignore`: `files: ["dist"]` publishes a
  git-ignored `dist/`, and a root `.npmignore` line does not remove a file `files` brings
  in; a `.npmignore` inside a subdirectory does ([files-beats-gitignore](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#npmfiles-beats-gitignore),
  [files-and-npmignore](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#npmfiles-and-npmignore)).
- Without `files`, `.env` and other untracked secrets are published unless an ignore file
  names them ([no-files-gitignore](https://github.com/Perdume/proofworks/blob/main/research/glob-dialects/results.md#npmno-files-gitignore)). `package.json`, `README*`, `LICENSE*`/`LICENCE*`, the
  `main` file and `bin` files are always included; `.git`, `node_modules`, `.npmrc` and
  lockfiles never.
- **Dry run**: `npm pack --dry-run` (or `--json`).

## EditorConfig, shells, glob libraries in code

- `.editorconfig` sections: globdiff `editorconfig` (EditorConfig core 0.17). A section
  without `/` matches the file name at any depth; `{a,b}` and `{1..3}` work; see the
  [globdiff FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/globdiff/FINDINGS.md)
  for the forms the Python core reads as regular expressions.
- bash: `**` only crosses directories with `shopt -s globstar` (off by default; globdiff
  `bash` turns it on), and `sh`/dash have no `**` at all; a pattern that matches nothing is
  passed through literally unless `nullglob` is set.
- Code that calls a glob library: check the version in the lockfile and the options passed.
  fast-glob and tinyglobby give picomatch `posix: true`; micromatch, Jest and Rollup/Vite
  `createFilter` do not:

```console
$ proofkit globdiff -d picomatch4,picomatch2 'x[!a]' xb
x[!a]  vs  xb
  no     picomatch4    picomatch 4.0.7
  no     picomatch2    picomatch 2.3.2
  => agree
$ proofkit globdiff -d picomatch4,picomatch2 --posix 'x[!a]' xb
x[!a]  vs  xb
  yes    picomatch4    picomatch 4.0.7
  yes    picomatch2    picomatch 2.3.2
  => agree
```

- minimatch versions differ too (`?` against an emoji is one character in 11 and two in 10,
  minimatch 9 and 10 throw on some POSIX classes): `proofkit globdiff dialects` lists who bundles
  which version, and FINDINGS.md has the cases.
