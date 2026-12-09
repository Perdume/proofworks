# globdiff

Does this glob pattern match this path? **The answer of each tool that reads
globs**, ported from its source and checked against the real program:
minimatch 9.0.9 / 10.2.6 / 11.0.12, picomatch 4.0.7 / 4.0.3 / 2.3.2, bash 5.3
(`globstar`), one `.gitignore` line (git 2.56), an EditorConfig section name
(EditorConfig core 0.17), Python's `fnmatch`, `PurePath.match` (3.11, 3.12
and 3.13+ differ), `PurePath.full_match` and `glob.glob(recursive=True)`,
Go's `path.Match` and `filepath.Match`, one `.dockerignore` line as
BuildKit applies it, and on GitHub a workflow's `paths` / `branches` /
`tags` filter and a CODEOWNERS line, both recorded on github.com itself.
Zero dependencies outside this workspace, `no_std` +
`alloc`, `forbid(unsafe_code)`, builds for `wasm32`.

```console
$ globdiff 'x[!a]' xa
x[!a]  vs  xa
  no     minimatch9    minimatch 9.0.9
  no     minimatch10   minimatch 10.2.6
  no     minimatch11   minimatch 11.0.12
  yes    picomatch4    picomatch 4.0.7
  yes    picomatch403  picomatch 4.0.3
  yes    picomatch2    picomatch 2.3.2
  no     bash          bash 5.3 (globstar, extglob)
  no     gitignore     gitignore (git 2.56)
  no     editorconfig  EditorConfig section
  no     fnmatch       Python fnmatch.fnmatchcase
  no     pathlib311    Python PurePath.match (3.11)
  no     pathlib312    Python PurePath.match (3.12)
  no     pathlib313    Python PurePath.match (3.13+)
  no     fullmatch     Python PurePath.full_match
  no     pyglob        Python glob.glob (recursive)
  yes    gopath        Go path.Match
  yes    gofilepath    Go filepath.Match (Unix)
  yes    dockerignore  .dockerignore (BuildKit)
  throws gha           GitHub Actions filter: GitHub refuses the workflow: `!` inside `[]` (only ASCII letters and digits)
  throws codeowners    CODEOWNERS (GitHub): codeowners: GitHub refuses an unescaped `[` or `]`
  => DIFFER
```

(picomatch with its default options reads `[!a]` as the JavaScript class
"`!` or `a`", and Go has no `[!...]` negation at all, so `.dockerignore`
reads it the same way; fast-glob and tinyglobby pass picomatch
`posix: true`, which globdiff models as `--posix`. GitHub refuses the
workflow file outright. [FINDINGS.md](FINDINGS.md) has 25 such cases, each
answered by the real tools, and 21 rows recorded on github.com.)

```console
$ globdiff list -d gha --filter paths -p '**/README.md' xREADME.md
included	xREADME.md	line 1: **/README.md
=> runs (paths)
```

## Library

```rust
use globdiff::{compare, matches, Dialect, Options, PatternList};

let o = Options::default();
assert_eq!(matches(Dialect::Minimatch10, "a/**", "a", &o), Ok(false));
assert_eq!(matches(Dialect::Picomatch4, "a/**", "a", &o), Ok(true));

for (dialect, answer) in compare("**/*.js", "a.js", &o) {
    // Ok(false) for fnmatch, PurePath.match and Go, which need a `/`
    println!("{}: {answer:?}", dialect.id());
}

// A pattern list with the dialect's list rule: for gitignore and
// dockerignore the last matching line wins and `!` re-includes; for the
// others any line matches.
let list = PatternList::new(Dialect::Gitignore, &["*.log", "!keep.log"]);
assert!(!list.decide("keep.log", &o).unwrap().selected);

// Does a workflow with this `paths:` filter run for a push that changed
// these files? (`paths-ignore`: pass `true`.)
let paths = ["sub-project/**".to_string(), "!sub-project/docs/**".to_string()];
assert_eq!(globdiff::dialect::gha::triggers(&paths, false, &["sub-project/docs/a.md"]), Ok(false));
```

`matches` returns `Err(PatternError::Rejected(_))` where the tool itself
throws or refuses (minimatch 9/10 throw on `[[:alpha:]]#`, Go returns
`ErrBadPattern`, CPython raises `re.error`), and
`Err(PatternError::Unsupported(_))` where globdiff does not model the case
instead of guessing (below).

| Dialect | id | Options read |
|---|---|---|
| minimatch 9.0.9 (npm 10's bundled copy) | `minimatch9` | `dot`, `nocase`, `matchBase` |
| minimatch 10.2.6 | `minimatch10` | same |
| minimatch 11.0.12 | `minimatch11` | same |
| picomatch 4.0.7 | `picomatch4` | `dot`, `nocase`, `matchBase`, `posix` |
| picomatch 4.0.3 (npm 10's bundled copy) | `picomatch403` | same |
| picomatch 2.3.2 (micromatch 4) | `picomatch2` | same |
| bash 5.3, `shopt -s globstar extglob` | `bash` | `dot` (dotglob), `nocase` (nocaseglob) |
| one `.gitignore` line, git 2.56 | `gitignore` | `nocase` (core.ignoreCase) |
| EditorConfig section name, core 0.17 | `editorconfig` | – |
| Python `fnmatch.fnmatchcase` (CPython 3.11-3.15; `fnmatch.fnmatch` on POSIX) | `fnmatch` | – |
| Python `PurePosixPath.match`, CPython 3.11 and earlier | `pathlib311` | – |
| Python `PurePosixPath.match`, CPython 3.12 | `pathlib312` | `nocase` (`case_sensitive=False`) |
| Python `PurePosixPath.match`, CPython 3.13-3.15 | `pathlib313` | same |
| Python `PurePosixPath.full_match`, CPython 3.13-3.15 | `fullmatch` | same |
| Python `glob.glob(pattern, root_dir=..., recursive=True)`, 3.11-3.15 | `pyglob` | `dot` (`include_hidden`) |
| Go `path.Match` (Go 1.16+) | `gopath` | – |
| Go `filepath.Match` on Unix (Go 1.16+) | `gofilepath` | – |
| `.dockerignore`, BuildKit v0.35 (moby/patternmatcher 0.6.1 + fsutil) | `dockerignore` | – |
| GitHub Actions `paths`, `paths-ignore`, `branches`, `tags` filters (github.com) | `gha` | – |
| CODEOWNERS on GitHub | `codeowners` | – |

Each dialect is one module, `src/dialect/<name>.rs`, plus one row of the
table in `src/dialect/mod.rs`. minimatch and picomatch are ported from their
JavaScript sources; the regular expressions they build run on `jsre`, a
JavaScript-compatible regex engine (V8 semantics, `u`/`i` flags, Unicode 17
tables, matching on UTF-16 like JavaScript does). It is also what
[textmeasure](../textmeasure) runs twitter-text's URL and emoji expressions
on: an alternation of four or more branches dispatches on the next unit
(branches that cannot start with it are skipped; order and captures are
unchanged), which makes twitter-text's 1,800-way TLD list cheap. minimatch 11
has no RegExp and is ported with its matcher. bash and gitignore reuse
[`ignorespec`](../ignorespec), EditorConfig reuses [`ecfg`](../ecfg),
CODEOWNERS reuses [`codeowners`](../codeowners) (a port of
hmarr/codeowners) behind GitHub's own syntax check. The GitHub Actions
matcher is closed source; what it does was recorded (below) and `gha` is a
small regular-expression matcher that reproduces it: GitHub checks the
pattern, turns `*` into `[^/]*`, `**` into `.*`, `**/` into `.*/?`, keeps
`?`, `+`, `[…]` and `\x` as Go `regexp` syntax, quotes every other
character, and searches the path with `^…$`. A `paths:` list is read in
order and the last match decides (`!` excludes); `paths-ignore` reads its
list the same way.

The Python dialects are ported from CPython's `fnmatch`, `pathlib` and
`glob` and run on a small backtracking engine with the semantics of the
`re` features those modules emit (atomic groups, `IGNORECASE` case folding,
`MULTILINE` anchors for 3.12's `match`). `pyglob` answers "does
`glob.glob` list this path" for a tree where the path exists: it walks the
pattern component by component the way `glob` does (hidden names, `**`
only as a whole component, a trailing `/` lists only directories).
`dockerignore` follows `patternmatcher.New` / `Pattern.compile` (exact,
prefix, suffix or a Go regular expression, run here on a Thompson NFA with
RE2's syntax) and fsutil's walk, which decides a path from its parent
directories: a path inside an excluded directory is excluded unless a `!`
line could re-include something below it.

### Not modelled (answers `Unsupported`)

- bash extglob operators (`@(a|b)` and friends).
- EditorConfig bracket expressions that core-py turns into Python regex
  syntax (`[*]`, `[a,b]`, `[]a]`, a `[` cut by a `/` with regex characters
  in between): their meaning is up to Python's `re`.
- picomatch patterns on which its parser runs past the end of the input.
- EditorConfig paths that are absolute or contain `.` / `..` components.
- `pyglob` and `dockerignore`: paths that are absolute or contain empty,
  `.` or `..` components (the tools never produce them), and `pyglob`
  patterns that leave `root_dir` (absolute, or a `..` component).
- Python: a class that `fnmatch` builds and `re` would close early, and
  alphanumeric `\` escapes inside a class.
- `dockerignore`: Go regexp `\p{...}` Unicode classes and `(?flags)`, a
  pattern line longer than 64 KiB (Go's line scanner stops) and a pattern
  that still starts with U+FEFF after the first line's byte-order mark is
  removed.
- GitHub Actions: `\Q…\E` and `\pL` / `\p{Greek}` Unicode classes (GitHub
  accepts them; their matching was not recorded), a `\` before a carriage
  return, and an empty path.
- CODEOWNERS: `\#`, `\[`, `\]`, and characters GitHub accepts but the
  reference implementation refuses (`!`, `~`, `{`, `,`, non-ASCII letters).

## CLI

```
globdiff [compare] [OPTIONS] PATTERN PATH...    every dialect; exit 0 when they agree
globdiff match -d DIALECT [OPTIONS] PATTERN PATH...   exit 0 when every PATH matches
globdiff list -d DIALECT (-f FILE | -p PATTERN...) PATH...   pattern-file semantics
globdiff list -d gha --filter KEY (-f FILE | -p PATTERN...) PATH...
globdiff dialects [--json]
```

`list -d gha --filter KEY` answers for a workflow filter: with `paths` or
`paths-ignore` the PATHs are the files one push changed and the answer is
whether the workflow runs (exit 0) or not (1); with `branches`, `tags` and
their `-ignore` forms each PATH is a ref name (`main`, `v1.2`), one answer
each. `-f` reads the list one pattern per line, blank lines skipped.

Options: `--dot`, `--nocase`, `--match-base`, `--posix`, `--dir`, `--json`
(JSON Lines, one object per path: `input`, `ok`, then the answers). With no
PATH operand the paths are read from standard input, one per line (`--stdin`
adds them to the operands). Exit status 0 yes / agree, 1 no / differ, 2 usage
error or a pattern a dialect cannot model; errors are `globdiff: <message>`
and `Try 'globdiff --help'.` on stderr. The conventions are the repository's
(CLI.md, `make cli`).

## Verified against the real programs

`tests/corpus.rs` replays answers recorded from the programs themselves
(`research/globdiff/gen.py`): Node 22 with the pinned npm packages, bash 5.3
with patches 001-020 and git 2.56.1 built from the release tarballs
(`research/globdiff/build-oracles.sh`), PyPI editorconfig 0.17.1, CPython
3.13 (`fnmatch`, `pathlib313`, `fullmatch`, `pyglob`) and 3.11.15 / 3.12.13
(`pathlib311`, `pathlib312`) running `research/globdiff/pyprobe.py`, and
`research/globdiff/go` on Go 1.27.5 with moby/patternmatcher 0.6.1 and the
fsutil commit BuildKit v0.35.1 pins (`go.mod`, `go.sum`). For
`dockerignore` the probe writes the pattern as the only line of a
`.dockerignore`, walks the laid-out tree with fsutil's filter the way
BuildKit sends a build context, and records which paths are left out;
`pyglob` runs `glob.glob` over the same tree.

| Corpus | Groups | Recorded answers | globdiff differs |
|---|---:|---:|---:|
| random patterns × paths (seeded) | 2,400 | 788,037 | 0 |
| cases from minimatch v10.2.6's and picomatch 4.0.7's test files | 1,296 | 151,105 | 0 |
| FINDINGS.md | 25 | 1,003 | 0 |

464,628 of the answers are from the Python, Go and `.dockerignore` oracles.
The counts include 2,158 EditorConfig answers globdiff declines (above) and
4,255 on which core-py raises `re.error`; every other answer is equal.
minimatch 11's path prefilter is checked against its full matcher on 44,122
of them. CPython 3.14.6 and 3.15.0b4 give the 3.13 answer for every
`fnmatch`, `match`, `full_match` and `glob` case of the corpora
(`gen.py --compare-python`, part of oracle-drift), so `pathlib313`,
`fullmatch`, `fnmatch` and `pyglob` stand for them too. `tests/robust.rs`
runs 20,000 random patterns through every dialect (no panic, same answer
when asked twice).

GitHub's matchers run on github.com, so the oracle is GitHub itself
([research/globdiff/github](../../research/globdiff/github/README.md)):
420 workflows, one per case, pushed on throwaway branches of this
repository, and a case matched when GitHub created a run (1,247 runs, jobs
`if: false` so no runner time). `tests/github.rs` replays them; a Go
`regexp` model of the matcher that reproduces every recorded answer then
answers a seeded random corpus, and globdiff gives the model's answer on all
of it.

| Corpus (`tests/github.rs`) | Patterns | Recorded answers | globdiff differs |
|---|---:|---:|---:|
| workflows GitHub loaded or refused | 420 | 413 | 0 |
| pushes: did the workflow run? | 420 | 8,195 | 0 |
| Go-regexp model, seeded random patterns × paths | 3,000 | 36,000 | 0 |
| CODEOWNERS lines through GitHub's syntax check | 62 | 62 | 0 |

The 7 workflows and 1,212 model answers with `\Q` or `\p` escapes are
declined (`Unsupported`, above).

## Gates

```sh
make verify.globdiff        # hygiene, wasm32 build, tests (about 30 s)
make verify-full.globdiff   # + oracle-drift: re-record the corpora, diff
```

`scripts/oracle-drift.sh globdiff` rebuilds the GitHub corpora from the
stored API answers, requires the Go model (Go 1.24) to agree with every
recorded run and to re-derive `github-model.txt`, checks out the pinned
test-suite commits
(`scripts/oracle-pins.env`), re-extracts the cases, builds bash and git,
installs the pinned CPython interpreters (`research/globdiff/pins.env`,
with uv) and the Go 1.27.5 toolchain, re-runs every oracle and requires the
committed corpus files to be byte-identical; without the network or a toolchain it reports UNVERIFIED
(exit 2) instead of passing.
