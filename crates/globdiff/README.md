# globdiff

Does this glob pattern match this path? **The answer of each tool that reads
globs**, ported from its source and checked against the real program:
minimatch 9.0.9 / 10.2.6 / 11.0.12, picomatch 4.0.7 / 4.0.3 / 2.3.2, bash 5.3
(`globstar`), one `.gitignore` line (git 2.56) and an EditorConfig section
name (EditorConfig core 0.17). Zero dependencies outside this workspace,
`no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32`.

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
  => DIFFER
```

(picomatch with its default options reads `[!a]` as the JavaScript class
"`!` or `a`"; fast-glob and tinyglobby pass `posix: true`, which globdiff
models as `--posix`. [FINDINGS.md](FINDINGS.md) has 21 such cases, each
answered by the real tools.)

## Library

```rust
use globdiff::{compare, matches, Dialect, Options, PatternList};

let o = Options::default();
assert_eq!(matches(Dialect::Minimatch10, "a/**", "a", &o), Ok(false));
assert_eq!(matches(Dialect::Picomatch4, "a/**", "a", &o), Ok(true));

for (dialect, answer) in compare("**/*.js", "a.js", &o) {
    println!("{}: {answer:?}", dialect.id()); // Ok(true) for all nine
}

// A pattern list with the dialect's list rule: gitignore's last matching
// line wins and `!` re-includes; for the others any line matches.
let list = PatternList::new(Dialect::Gitignore, &["*.log", "!keep.log"]);
assert!(!list.decide("keep.log", &o).unwrap().selected);
```

`matches` returns `Err(PatternError::Rejected(_))` where the tool itself
throws or refuses (minimatch 9/10 throw on `[[:alpha:]]#`), and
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
[`ignorespec`](../ignorespec), EditorConfig reuses [`ecfg`](../ecfg).

### Not modelled (answers `Unsupported`)

- bash extglob operators (`@(a|b)` and friends).
- EditorConfig bracket expressions that core-py turns into Python regex
  syntax (`[*]`, `[a,b]`, `[]a]`, a `[` cut by a `/` with regex characters
  in between): their meaning is up to Python's `re`.
- picomatch patterns on which its parser runs past the end of the input.
- EditorConfig paths that are absolute or contain `.` / `..` components.

## CLI

```
globdiff [compare] [OPTIONS] PATTERN PATH...    every dialect; exit 0 when they agree
globdiff match -d DIALECT [OPTIONS] PATTERN PATH...   exit 0 when every PATH matches
globdiff list -d DIALECT (-f FILE | -p PATTERN...) PATH...   pattern-file semantics
globdiff dialects [--json]
```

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
(`research/globdiff/build-oracles.sh`), and PyPI editorconfig 0.17.1.

| Corpus | Groups | Recorded answers | globdiff differs |
|---|---:|---:|---:|
| random patterns × paths (seeded) | 2,400 | 398,302 | 0 |
| cases from minimatch v10.2.6's and picomatch 4.0.7's test files | 1,296 | 76,703 | 0 |
| FINDINGS.md | 21 | 411 | 0 |

The counts include 2,158 EditorConfig answers globdiff declines (above) and
4,253 on which core-py raises `re.error`; every other answer is equal.
minimatch 11's path prefilter is checked against its full matcher on 44,117
of them. `tests/robust.rs` runs 20,000 random patterns through every dialect
(no panic, same answer when asked twice).

## Gates

```sh
make verify.globdiff        # hygiene, wasm32 build, tests (about 20 s)
make verify-full.globdiff   # + oracle-drift: re-record the corpora, diff
```

`scripts/oracle-drift.sh globdiff` checks out the pinned test-suite commits
(`scripts/oracle-pins.env`), re-extracts the cases, builds bash and git,
re-runs every oracle and requires the committed corpus files to be
byte-identical; without the network or a toolchain it reports UNVERIFIED
(exit 2) instead of passing.
