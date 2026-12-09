# globdiff findings

Where the tools that read glob patterns give different answers for the same
pattern and path. Every answer in the table was produced by the real program,
not by globdiff: `research/globdiff/gen.py` runs the cases of
`research/globdiff/findings.json` through

- Node 22 with the pinned npm packages of `research/globdiff/package.json`
  (minimatch 9.0.9, 10.2.6, 11.0.12; picomatch 4.0.7, 4.0.3, 2.3.2),
  `minimatch(path, pattern, opts)` and `picomatch(pattern, opts)(path)`;
- bash 5.3 (patches 001-020) with `shopt -s globstar extglob nullglob`,
  `LC_ALL=C`, expanding the pattern in a directory tree laid out on disk;
- git 2.56.1 `git check-ignore` with the pattern as the only `.gitignore`
  line, `LC_ALL=C`;
- the EditorConfig Python core 0.17.1 with the pattern as the only section of
  an `.editorconfig` at the root of the tree;
- CPython 3.13 (`fnmatch.fnmatchcase`, `PurePosixPath.match` and
  `.full_match`, `glob.glob(pattern, root_dir=tree, recursive=True)`) and
  CPython 3.11.15 / 3.12.13 (`PurePosixPath.match`), `research/globdiff/pyprobe.py`;
- Go 1.27.5 (`path.Match`, `filepath.Match`) and, for `.dockerignore`, the
  pattern as the only line of a `.dockerignore` read by moby/patternmatcher
  0.6.1 and the tree walked by fsutil's filter as BuildKit v0.35 sends a
  build context (`research/globdiff/go`),

and records the answers in `tests/corpus/findings.txt`. The test
`findings()` checks that globdiff gives every one of them, and
`findings_table()` checks that the two tables below are that file. The same
tests run over 2,400 generated groups (788,037 recorded answers) and 1,296
groups taken from minimatch's and picomatch's own test suites (151,105):
globdiff gives every recorded answer, apart from the EditorConfig forms it
declines to guess and the sections on which core-py raises (both under "Not
in the table").

`yes` the pattern matches the path, `no` it does not, `throws` the tool
raises an error, `–` not asked (bash: the pattern is not a plain shell word or
uses extglob; git, EditorConfig: the path cannot be a file in a tree). git's
`yes` means the path is ignored by that one line. Options are the
minimatch/picomatch options of the same name; bash gets `dotglob` /
`nocaseglob` for `dot` / `nocase` and ignores the others.

<!-- findings-table:begin -->
| case | pattern | options | path | mm 9 | mm 10 | mm 11 | pm 4.0.7 | pm 4.0.3 | pm 2.3.2 | bash | git | EC |
|---|---|---|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `src/a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `src/lib/a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `.a.js` | no | no | no | no | no | no | no | yes | yes |
| [slashless](#slashless) | `*.js` |  | `a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [slashless](#slashless) | `*.js` |  | `src/a.js` | no | no | no | no | no | no | no | yes | yes |
| [slashless](#slashless) | `*.js` |  | `lib.js/a.txt` | no | no | no | no | no | no | no | yes | no |
| [dotfiles](#dotfiles) | `*` |  | `.env` | no | no | no | no | no | no | no | yes | yes |
| [dotfiles](#dotfiles) | `*` |  | `src/.env` | no | no | no | no | no | no | no | yes | yes |
| [dir-itself](#dir-itself) | `a/**` |  | `a` | no | no | no | yes | yes | yes | yes | no | no |
| [dir-itself](#dir-itself) | `a/**` |  | `a/` | yes | yes | yes | yes | yes | yes | yes | no | – |
| [dir-itself](#dir-itself) | `a/**` |  | `a/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `xa` | no | no | no | yes | yes | yes | no | no | no |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `x!` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `xb` | yes | yes | yes | no | no | no | yes | yes | yes |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `xa` | no | no | no | no | no | no | no | no | no |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `x!` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `xb` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [slash-in-class](#slash-in-class) | `a[/]b` |  | `a/b` | no | no | no | yes | yes | yes | no | no | no |
| [leading-slash](#leading-slash) | `*/*` |  | `/c` | no | no | no | yes | yes | yes | – | – | – |
| [leading-slash](#leading-slash) | `*/*` |  | `a/c` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [hash](#hash) | `#*` |  | `#a` | no | no | no | yes | yes | yes | – | no | – |
| [leading-bang](#leading-bang) | `!*.js` |  | `a.ts` | yes | yes | yes | yes | yes | yes | no | no | no |
| [leading-bang](#leading-bang) | `!*.js` |  | `a.js` | no | no | no | no | no | no | no | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `a` | yes | yes | yes | no | no | no | – | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `b` | yes | yes | yes | yes | yes | yes | – | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `(a)` | no | no | no | yes | yes | yes | – | no | no |
| [matchbase-slash](#matchbase-slash) | `src/**` | matchBase | `src/b` | yes | yes | yes | no | no | no | yes | yes | yes |
| [matchbase-slash](#matchbase-slash) | `src/**` | matchBase | `src/c/d` | yes | yes | yes | no | no | no | yes | yes | yes |
| [qmark-unicode](#qmark-unicode) | `a?c` |  | `abc` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [qmark-unicode](#qmark-unicode) | `a?c` |  | `aéc` | yes | yes | yes | yes | yes | yes | no | no | yes |
| [qmark-astral](#qmark-astral) | `?` |  | `😀` | no | no | yes | no | no | no | no | no | yes |
| [qmark2-astral](#qmark2-astral) | `??` |  | `😀` | yes | yes | no | yes | yes | yes | no | no | no |
| [braces](#braces) | `{a,b}.js` |  | `a.js` | yes | yes | yes | yes | yes | yes | yes | no | yes |
| [braces](#braces) | `{a,b}.js` |  | `{a,b}.js` | no | no | no | yes | yes | yes | no | yes | no |
| [ranges](#ranges) | `x{1..3}` |  | `x2` | yes | yes | yes | yes | yes | yes | yes | no | yes |
| [ranges](#ranges) | `x{1..3}` |  | `x{1..3}` | no | no | no | yes | yes | yes | no | yes | no |
| [reversed-range](#reversed-range) | `[z-a]*` |  | `z.a` | no | no | no | no | no | no | no | yes | throws |
| [reversed-range](#reversed-range) | `[z-a]*` |  | `a.a` | no | no | no | no | no | no | no | no | throws |
| [posix-hash](#posix-hash) | `[[:alnum:]]#` |  | `a#` | throws | throws | yes | yes | yes | yes | yes | yes | – |
| [proto-class](#proto-class) | `[[:constructor:]]` |  | `f }]` | no | no | no | no | yes | no | no | no | no |
| [proto-class](#proto-class) | `[[:constructor:]]` |  | `f` | no | no | no | no | no | no | no | no | no |
| [escaped-bracket](#escaped-bracket) | `a\[*` |  | `a[b` | yes | yes | yes | yes | yes | yes | yes | yes | no |
| [escaped-bracket](#escaped-bracket) | `a\[*` |  | `a[` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/x/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/x/y/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-from-right](#match-from-right) | `src` |  | `src` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-from-right](#match-from-right) | `src` |  | `a/src` | no | no | no | no | no | no | no | yes | yes |
| [match-from-right](#match-from-right) | `src` |  | `src/a.txt` | no | no | no | no | no | no | no | yes | no |
| [match-anchor](#match-anchor) | `**/*.py` |  | `/a.py` | yes | yes | yes | yes | yes | yes | – | – | – |
| [match-anchor](#match-anchor) | `**/*.py` |  | `a.py` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-anchor](#match-anchor) | `**/*.py` |  | `src/a.py` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [go-rest-of-pattern](#go-rest-of-pattern) | `a*[` |  | `b` | no | no | no | no | no | no | no | no | throws |
| [go-rest-of-pattern](#go-rest-of-pattern) | `a*[` |  | `a[` | yes | yes | yes | yes | yes | yes | yes | no | throws |
<!-- findings-table:end -->

The same cases for Python, Go and `.dockerignore`. `fnmatch` is
`fnmatch.fnmatchcase(path, pattern)`; `match 3.11`, `3.12`, `3.13+` are
`PurePosixPath(path).match(pattern)` on those CPython versions (3.14 and
3.15 answer like 3.13); `full_match` is `PurePosixPath(path).full_match(pattern)`;
`glob` is yes when `glob.glob(pattern, root_dir=tree, recursive=True)`
lists the path; `docker` is yes when the path is left out of the build
context. `–`: the path cannot be in a tree (absolute). None of these tools
reads the `posix` or `matchBase` options.

<!-- findings-table-py-go:begin -->
| case | pattern | options | path | fnmatch | match 3.11 | match 3.12 | match 3.13+ | full_match | glob | Go path | Go filepath | docker |
|---|---|---|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `a.js` | no | no | no | no | yes | yes | no | no | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `src/a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `src/lib/a.js` | yes | yes | yes | yes | yes | yes | no | no | yes |
| [globstar-zero](#globstar-zero) | `**/*.js` |  | `.a.js` | no | no | no | no | yes | no | no | no | yes |
| [slashless](#slashless) | `*.js` |  | `a.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [slashless](#slashless) | `*.js` |  | `src/a.js` | yes | yes | yes | yes | no | no | no | no | no |
| [slashless](#slashless) | `*.js` |  | `lib.js/a.txt` | no | no | no | no | no | no | no | no | yes |
| [dotfiles](#dotfiles) | `*` |  | `.env` | yes | yes | yes | yes | yes | no | yes | yes | yes |
| [dotfiles](#dotfiles) | `*` |  | `src/.env` | yes | yes | yes | yes | no | no | no | no | yes |
| [dir-itself](#dir-itself) | `a/**` |  | `a` | no | no | no | no | no | yes | no | no | no |
| [dir-itself](#dir-itself) | `a/**` |  | `a/` | yes | no | no | no | no | yes | yes | yes | no |
| [dir-itself](#dir-itself) | `a/**` |  | `a/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `xa` | no | no | no | no | no | no | yes | yes | yes |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `x!` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket](#bang-bracket) | `x[!a]` |  | `xb` | yes | yes | yes | yes | yes | yes | no | no | no |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `xa` | no | no | no | no | no | no | yes | yes | yes |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `x!` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [bang-bracket-posix](#bang-bracket-posix) | `x[!a]` | posix | `xb` | yes | yes | yes | yes | yes | yes | no | no | no |
| [slash-in-class](#slash-in-class) | `a[/]b` |  | `a/b` | yes | no | no | no | no | no | yes | yes | yes |
| [leading-slash](#leading-slash) | `*/*` |  | `/c` | yes | yes | no | no | no | – | yes | yes | – |
| [leading-slash](#leading-slash) | `*/*` |  | `a/c` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [hash](#hash) | `#*` |  | `#a` | yes | yes | yes | yes | yes | yes | yes | yes | no |
| [leading-bang](#leading-bang) | `!*.js` |  | `a.ts` | no | no | no | no | no | no | no | no | no |
| [leading-bang](#leading-bang) | `!*.js` |  | `a.js` | no | no | no | no | no | no | no | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `a` | no | no | no | no | no | no | no | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `b` | no | no | no | no | no | no | no | no | no |
| [bang-paren](#bang-paren) | `!(a)` |  | `(a)` | no | no | no | no | no | no | no | no | no |
| [matchbase-slash](#matchbase-slash) | `src/**` | matchBase | `src/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [matchbase-slash](#matchbase-slash) | `src/**` | matchBase | `src/c/d` | yes | no | no | no | yes | yes | no | no | yes |
| [qmark-unicode](#qmark-unicode) | `a?c` |  | `abc` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [qmark-unicode](#qmark-unicode) | `a?c` |  | `aéc` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [qmark-astral](#qmark-astral) | `?` |  | `😀` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [qmark2-astral](#qmark2-astral) | `??` |  | `😀` | no | no | no | no | no | no | no | no | no |
| [braces](#braces) | `{a,b}.js` |  | `a.js` | no | no | no | no | no | no | no | no | no |
| [braces](#braces) | `{a,b}.js` |  | `{a,b}.js` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [ranges](#ranges) | `x{1..3}` |  | `x2` | no | no | no | no | no | no | no | no | no |
| [ranges](#ranges) | `x{1..3}` |  | `x{1..3}` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [reversed-range](#reversed-range) | `[z-a]*` |  | `z.a` | no | no | no | no | no | no | no | no | throws |
| [reversed-range](#reversed-range) | `[z-a]*` |  | `a.a` | no | no | no | no | no | no | no | no | throws |
| [posix-hash](#posix-hash) | `[[:alnum:]]#` |  | `a#` | no | no | no | no | no | no | no | no | yes |
| [proto-class](#proto-class) | `[[:constructor:]]` |  | `f }]` | no | no | no | no | no | no | no | no | throws |
| [proto-class](#proto-class) | `[[:constructor:]]` |  | `f` | no | no | no | no | no | no | no | no | throws |
| [escaped-bracket](#escaped-bracket) | `a\[*` |  | `a[b` | no | no | no | no | no | no | yes | yes | yes |
| [escaped-bracket](#escaped-bracket) | `a\[*` |  | `a[` | no | no | no | no | no | no | yes | yes | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/b` | no | no | no | no | yes | yes | no | no | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/x/b` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-globstar](#match-globstar) | `a/**/b` |  | `a/x/y/b` | yes | no | no | no | yes | yes | no | no | yes |
| [match-from-right](#match-from-right) | `src` |  | `src` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [match-from-right](#match-from-right) | `src` |  | `a/src` | no | yes | yes | yes | no | no | no | no | no |
| [match-from-right](#match-from-right) | `src` |  | `src/a.txt` | no | no | no | no | no | no | no | no | yes |
| [match-anchor](#match-anchor) | `**/*.py` |  | `/a.py` | yes | yes | yes | no | no | – | yes | yes | – |
| [match-anchor](#match-anchor) | `**/*.py` |  | `a.py` | no | no | no | no | yes | yes | no | no | yes |
| [match-anchor](#match-anchor) | `**/*.py` |  | `src/a.py` | yes | yes | yes | yes | yes | yes | yes | yes | yes |
| [go-rest-of-pattern](#go-rest-of-pattern) | `a*[` |  | `b` | no | no | no | no | no | no | throws | no | throws |
| [go-rest-of-pattern](#go-rest-of-pattern) | `a*[` |  | `a[` | yes | yes | yes | yes | yes | yes | throws | throws | throws |
<!-- findings-table-py-go:end -->

## Notes per case

### globstar-zero

The example from the brief: `**/*.js` against `a.js`. All nine of the
first table answer yes: bash's `globstar`, minimatch, picomatch and git all
let `**/` match zero directories. They split on `.a.js` instead: git and
EditorConfig have no dotfile rule, the others need `dot`.

Python's `fnmatch` and `PurePath.match` and Go's `path.Match` have no `**`
(it is `*` twice), so `**/*.js` needs a `/` and does not match `a.js`;
`full_match`, `glob` and `.dockerignore` let `**/` match zero directories.
Go's `*` also stops at `/`, so `src/lib/a.js` is out of reach for it, while
`fnmatch`'s `*` crosses `/`.

### slashless

A pattern without `/` means "the file name, at any depth" to git and
EditorConfig, and "a path of one component" to minimatch, picomatch and
bash (minimatch/picomatch `matchBase` switch to the first reading). git also
ignores everything below a matched directory, so `*.js` ignores
`lib.js/a.txt`.

Python's `fnmatch` (`*` matches `/`) and `PurePath.match` (relative
patterns match from the right) take `*.js` to match `src/a.js`;
`full_match`, `glob`, Go and `.dockerignore` anchor it to the top. Like
git, `.dockerignore` leaves out everything below an excluded directory.

### dotfiles

`*` matches `.env` in git and EditorConfig, and in no other tool of the
first table without `dot` / `dotglob`. Python's `fnmatch` and `pathlib` and
Go have no dotfile rule; `glob.glob` skips hidden names unless
`include_hidden=True`. `.dockerignore` leaves out `src/.env` because `*`
excludes the directory `src`.

### dir-itself

`a/**` against the directory `a`: picomatch says yes (its `/**` suffix is
optional), minimatch says no for `a` and yes for `a/`, git says no (the
pattern only matches what is inside `a`), and bash lists `a/` itself among
the expansions of `a/**`. `glob.glob('a/**', recursive=True)` lists `a/`
too.

### bang-bracket

picomatch, all three versions, with its default options reads `[!a]` as the
JavaScript character class `[!a]`: one character that is `!` or `a`. So
`x[!a]` matches `xa` and `x!` and does not match `xb`, the opposite of POSIX,
bash, git, minimatch and EditorConfig, where `[!a]` is "any character but
`a`". The compiled regex is `^(?:x(?:\[!a\]|[!a])\/?)$`. The only place that
turns `[!` into `[^` is `lib/parse.js`
`if (opts.posix === true && value === '!' && prev.value === '[')` (line 751
in 4.0.7, 722 in 2.3.2). picomatch's README does not mention `[!...]`, and it
describes `posix` as "Support POSIX character classes", which are on without
it.

Who passes `posix: true`: fast-glob 3.3.3 (`out/providers/provider.js`,
`_getMicromatchOptions`) and tinyglobby 0.2.17 (`dist/index.mjs`). Who does
not: Jest 30's `globsToMatcher` in jest-util 30.5.1 (picomatch ^4.0.3,
options `{dot}` only), `createFilter` in @rollup/pluginutils 5.6.0 (picomatch
^4.0.2, `{dot: true}`), and `micromatch.isMatch` from micromatch 4.0.8 unless
the caller adds it. A `testMatch` or `include` glob written with `[!_]`
therefore selects different files in Jest or a Rollup/Vite filter than the
same glob in fast-glob or tinyglobby. globdiff models both readings
(`--posix`, `Options::posix`).

Go has no `[!...]` either: in `path.Match`, `filepath.Match` and so in
`.dockerignore`, `[!a]` is "`!` or `a`", with or without picomatch's
`posix` option. Negation is `[^a]` there.

### bang-bracket-posix

The same pattern with `posix: true`: every tool agrees.

### slash-in-class

picomatch lets a bracket expression match the path separator: `a[/]b`
matches `a/b`. minimatch splits the pattern at `/` first, bash and git never
match `/` with a bracket expression.

### leading-slash

picomatch's `*` may match the empty first component of `/c`; minimatch
requires every component to be non-empty for `*`. `PurePath.match` on
CPython 3.11 lets `*` match the root `/` of `/c`; from 3.12 on it does not
(see [match-anchor](#match-anchor)).

### hash

A leading `#` makes the pattern a comment in minimatch (and in `.gitignore`
and `.dockerignore`) so it matches nothing; picomatch, Python and Go treat
`#` as a literal.

### leading-bang

A leading `!` negates the whole pattern in minimatch and picomatch, so
`!*.js` matches `a.ts`. In bash it is a literal `!`; in `.gitignore` it is a
re-include line, which never ignores anything by itself; in EditorConfig it
is literal text.

### bang-paren

`!(a)` is an extglob in picomatch (anything but `a`), but a negated pattern
in minimatch 9, 10 and 11: the leading `!` is taken off first, so minimatch
answers "not `(a)`" and matches `a` and `b`. (bash and git: not an extglob
reader here.)

### matchbase-slash

picomatch applies `matchBase` / `basename` to every pattern, also to those
with a `/`, and then matches the pattern against the path's last component
only: `src/**` with `matchBase` matches neither `src/b` nor `src/c/d`.
picomatch's README says the option is for "patterns without slashes", which
is what minimatch does.

### qmark-unicode

bash under `LC_ALL=C` and git compare bytes, so `?` is one byte and does not
match `é` (two bytes in UTF-8). The JavaScript tools and Python compare
characters.

### qmark-astral

`?` against 😀 (one code point, two UTF-16 units, four UTF-8 bytes):
minimatch 11 and EditorConfig count code points, minimatch 9/10 and
picomatch count UTF-16 units, bash (C locale) and git count bytes.

### qmark2-astral

The same with `??`: now only minimatch 9/10 and picomatch say yes. minimatch
11 changed the answer for every non-BMP character compared with 10.

### braces

git has no brace expansion. picomatch matches the expanded words and the
literal text `{a,b}.js` too.

### ranges

The same for numeric ranges: picomatch also matches the literal `x{1..3}`.

### reversed-range

`[z-a]`: git's wildmatch tests `z` on its own before it sees the `-`, so the
class matches `z`; bash matches nothing; minimatch compiles the class to a
never-matching `$.` and picomatch falls back to `/$^/` when its `RegExp` is
invalid, so both answer no instead of throwing; the EditorConfig
Python core passes `[z-a]` to `re` and raises `re.error` ("bad character
range") while matching, so one such section breaks every lookup that reaches
it.

Python and Go's `Match` answer no. `.dockerignore` throws: Go's regexp
rejects the range when the line is compiled, and the build context cannot
be sent while that line is in the file.

### posix-hash

minimatch 9 and 10 throw `SyntaxError: Invalid regular expression:
/^(?!\.)[\p{L}\p{Nl}\p{Nd}]\#$/u: Invalid escape`: a POSIX class makes them
compile with the `u` flag, and they escape `#` (and other punctuation) as
`\#`, which `u` forbids. minimatch 11 has no RegExp and matches.

`.dockerignore` hands bracket expressions to Go's regexp package, which
knows `[:alnum:]`, so it matches too; Python and Go's `Match` have no POSIX
classes and read `[[:alnum:]` as a class followed by a literal `]#`.

### proto-class

picomatch 4.0.3 looks POSIX class names up in a plain object, so
`[[:constructor:]]` finds `Object.prototype.constructor` and pastes its
source text `function Object() { [native code] }` into the class: the
pattern matches `f }]` (one character of that text followed by ` }]`).
picomatch 4.0.7 and 2.3.2 create the table with `__proto__: null`.
`.dockerignore` throws, because Go's regexp has no class named
`constructor`.

### escaped-bracket

The EditorConfig Python core turns the escape `\[` into a bare `[` in the
regex it builds, so `a\[*` becomes `a[[^/]*` (a class), matches `a[` and not
`a[b`. Every other tool of the first table reads `\[` as a literal `[`, and
so does Go. Python's `fnmatch` has no escape character: `\` is a literal
backslash, so `a\[*` matches neither path.

### match-globstar

`a/**/b`: `PurePath.match` does not let `**` span directories on any
version from 3.11 to 3.15, while `full_match` and `glob` let it stand for
zero or more directories. `fnmatch` has no `/` rule, so `**` matches `x/y` but the
`/` around it still has to be there (`a/b` does not match). Go's `**` is
`*` twice, one component.

### match-from-right

`src` against `a/src`: `PurePath.match` with a relative pattern compares
the last components only, so it says yes where `full_match`, `glob` and
`fnmatch` say no; git and EditorConfig say yes for the same reason as in
[slashless](#slashless). `src/a.txt` is left out of a Docker build
context because the directory `src` is, and git ignores it for the same
reason; every other tool says no.

### match-anchor

`**/*.py` against `/a.py`: on CPython 3.11 and 3.12 the `**` component
matches the root `/`, so `PurePath('/a.py').match('**/*.py')` is true; from
3.13 on no wildcard matches the root and the answer is false. The
same call against `a.py` is false on every version (the pattern has more
components than the path), while `full_match('**/*.py')` is true. Code that
filters absolute paths with `match()` changes its answer when it moves from
3.12 to 3.13.

### go-rest-of-pattern

`a*[` against `b`: both Go functions stop matching at `a`, but
`path.Match` then checks the rest of the pattern and returns
`ErrBadPattern`, while `filepath.Match` returns false without an error. On
`a[` both reach the `[` and return the error. In `.dockerignore` the line
becomes a Go regular expression with an unclosed `[`, which does not
compile, so the line is an error for every path. The Python functions read an unclosed
`[` as a literal.

## GitHub Actions filters (recorded on github.com)

`on.push` / `on.pull_request` `paths`, `paths-ignore`, `branches` and `tags`
are matched on GitHub's servers, so these answers come from github.com
itself: one workflow per case, pushed on throwaway branches of this
repository, and a case matched when GitHub created a run for the push
(`research/globdiff/github`, 1,247 runs). GitHub checks the pattern with
rules of its own, turns it into a Go regular expression and lets Go's
`regexp` search the path with the pattern anchored as `^…$`:
`*` becomes `[^/]*`, `**` `.*`, `**/` `.*/?`, `?` and `+` stay regex
quantifiers, `[…]` and `\x` stay regex syntax, and every other character is
literal. Each row is one recorded answer (the test `findings_github_table`
checks the table against `tests/corpus/github.txt`); on the rows marked †
no tool outside GitHub in this crate (minimatch, picomatch, bash,
gitignore, EditorConfig, Python, Go, `.dockerignore`) gives GitHub's
answer.

<!-- github-table:begin -->
| case | filter | patterns | push changes | GitHub | why it matters |
|---|---|---|---|---|---|
| q2-ds-readme | paths | `**/README.md` | `xREADME.md` | runs † | `**/` may match nothing *before the name*, not just nothing before a `/` |
| q2-ds-b | paths | `**/b` | `ab` | runs † | same: `**/b` is "ends in `b`", not "a file named `b`" |
| q-lead | paths | `?a` | `a` | runs † | a leading `?` makes `^` optional: `?a` matches every path ending in `a` |
| esc-plain | paths | `a\b` | `a` | runs | `\b` is a regex word boundary, not an escaped `b` (picomatch reads it the same way) |
| esc-plain | paths | `a\b` | `a\b` | no run | so the backslash never matches itself |
| re-bs-d | paths | `\d` | `1` | runs | `\d`, `\w`, `\s` are regex classes, ASCII only (picomatch: the same) |
| re-braces | paths | `{a,b}` | `a` | no run | braces are literal: `*.{js,ts}` matches neither `x.js` nor `x.ts` |
| re-dot | paths | `a.b` | `axb` | no run | `.` is literal (most regex-converting tools get this right) |
| lead-slash | paths | `/docs/**` | `docs/README.md` | no run | changed files have no leading `/`: this filter never matches |
| trail-slash | paths | `docs/` | `docs/README.md` | no run | a trailing `/` matches no file either; write `docs/**` |
| case-name | paths | `README.MD` | `README.md` | no run | case-sensitive |
| ignore-neg | paths-ignore | `docs/**` `!docs/hello.md` | `docs/hello.md` | runs | `!` re-includes in `paths-ignore` too (the docs describe it for `paths`) |
| ignore-neg-first | paths-ignore | `!docs/hello.md` `docs/**` | `docs/hello.md` | no run | the last matching pattern decides, as in `paths` |
| neg-only | paths | `!README.md` | `src/js/app.js` | no run | a list of only `!` patterns never runs |
| cls-underscore | paths | `[_]b` | – | refused † | inside `[]` only ASCII letters and digits load |
| cls-bang | paths | `[!a]b` | – | refused † | so `[!…]` is refused, not negated (`[^a]` negates) |
| cls-a-Z | paths | `[a-Z]b` | – | refused | ranges must stay within lower case, upper case or digits (`.dockerignore`, also Go `regexp`, refuses it too) |
| cls-star | paths | `[*]` | – | refused † | |
| ds-triple | paths | `a/***` | – | refused † | three or more `*` in a row |
| q-after-star | paths | `a*?` | – | refused † | `?` or `+` right after `*`, `**`, `?` or `+` |
| esc-trailing | paths | `a\` | – | refused | a trailing `\` (Go's `path.Match` and `.dockerignore` refuse it too) |
<!-- github-table:end -->

A refused pattern makes the whole workflow file fail to load: the workflow
runs for nothing, and GitHub reports a workflow-file error instead (in our
pushes it did not always show even that). What the table does not show: `**` does not match a path
containing a newline (Go's `.` stops there) while `*` does, `?` and `+`
apply to a whole character (`xé?` matches `x`), and refs are matched as
`main` / `v1.2`, without `refs/heads/`. The escapes GitHub accepts are
exactly those Go's `regexp/syntax` accepts (every `\` + letter and digit was
pushed), which is how the engine was identified.

Other implementations of the same filters read them differently. From its
source (`pkg/workflowpattern`, not run here), nektos/act, which Gitea and
Forgejo Actions use, turns `**/` into `(.+/)?` (so `**/README.md` does not
match `xREADME.md`), treats `\` as a literal-escape, accepts `[_]`, and
lets the first matching `paths-ignore` pattern decide.

### CODEOWNERS (GitHub)

GitHub's own syntax check (`GET /repos/{owner}/{repo}/codeowners/errors`,
62 patterns, `tests/corpus/codeowners.txt`) refuses three `*` in a row, an
unescaped `[` or `]`, and a `\` before anything but a tab, a space, `#`,
`[`, `]` or `\`. It accepts many characters the widely used Go
implementation (hmarr/codeowners, which the `codeowners` crate ports)
rejects, such as `!`, `~`, `{`, `,` and non-ASCII letters; how GitHub matches
those is not recorded, so globdiff answers `Unsupported` there.

## Not in the table

These depend on more than one pattern and one path, or globdiff refuses to
guess them; each is covered by the corpus tests.

- **EditorConfig sections without `/` see the directories above the
  `.editorconfig`.** core-py matches `**/` + the section name against the
  file's absolute path, so a `**` or `*` in such a section can match the
  name of a directory that contains the `.editorconfig`: the section `[a**]`
  in `/home/u/app/.editorconfig` matches every file below it. The corpus
  puts the `.editorconfig` at the filesystem root to keep the answers
  independent of where the tests run.
- **EditorConfig bracket expressions are Python regex classes.** Inside a
  bracket core-py emits regex syntax for `*`, `?`, `{`, `}` and `,`, keeps
  `]` right after `[` as Python's literal `]`, and a `[` cut by a `/` is
  pasted into the regex unchanged. What those match is up to Python's `re`;
  globdiff answers `Unsupported` for them (2,158 recorded answers) rather
  than guess. The `ecfg` crate it reuses gives a different answer from
  core-py on some of these forms; that is a follow-up for `ecfg`.
- **core-py raises `re.error`** on 4,255 recorded answers (sections such as
  `[z-a]` or an unclosed `[` inside a class); globdiff gives `ecfg`'s
  answer there.
- **minimatch 11 answers from a path prefilter** that remembers the
  previous call. globdiff ports both paths and checks on every recorded
  answer that they agree (44,122 checks, no difference found).
- **bash extglob** (`@(a|b)` etc.) is not modelled; globdiff answers
  `Unsupported` for patterns that use it.
- **`.dockerignore` decides a path from its parent directories.** fsutil
  does not descend into an excluded directory unless a later `!` line could
  re-include something below it, and a path's answer starts from its
  parent's. `globdiff list -d dockerignore` models whole files (`#`
  comments, a byte-order mark on the first line, trimmed lines, `!` lines);
  the corpus tests check one-line files.
- **Python `glob` and `.dockerignore` only see paths that exist in a
  tree.** globdiff answers `Unsupported` for absolute paths and paths with
  empty, `.` or `..` components, which neither tool can produce.

## Security review

None of the cases above is a memory-safety, injection or resource issue in
the tools; they are differences in meaning. The ones that can matter for
access decisions are noted for whoever writes allow/deny lists: picomatch's
`[!a]` (bang-bracket) and `a[/]b` (slash-in-class), and the EditorConfig
`re.error` (reversed-range), which makes core-py fail on the whole file.
A `.dockerignore` line that Go's regexp rejects (reversed-range,
proto-class, go-rest-of-pattern) makes the build fail rather than send
files, and `PurePath.match` answers absolute paths differently from 3.13
on (match-anchor), which matters to code that filters paths with it.
