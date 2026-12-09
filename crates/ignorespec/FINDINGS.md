# Where gitignore implementations disagree with git

These are cases where widely used gitignore libraries and tools decide
differently from git about whether a path is ignored. They were found by the
differential run in `research/ignorespec/impls/` (9,300 random repositories,
truth = git 2.56.1), shrunk with `minimize.py`, and reduced by hand to the 29
reproducers in `research/ignorespec/findings/repros.txt`.

**Disclosure status: none of these has been reported upstream.** Whether and
how to report them is the repository owner's decision. F1 is a crash that a
repository's own `.gitignore` can trigger in any libgit2-based program that
asks for status or ignore state, so it should go to libgit2 privately first.

The second part, [Glob layer](#glob-layer-where-glob-libraries-disagree-with-bash),
does the same for pathname expansion: 17 configurations of 13 glob libraries
against bash 5.3, with 15 reproducers (G1 to G15).

## How to check

```sh
make -C crates/ignorespec oracles    # research/ignorespec/build-oracles.sh: git 2.56.1 and 2.43.0 from
                                     # source, the pinned libraries, the harnesses (network once)
make -C crates/ignorespec findings   # git still gives every recorded answer, and every library
                                     # still gives the recorded (different) answer quoted below
```

`findings.py check` re-asks git for each reproducer, runs every harness on
them, and compares with `research/ignorespec/findings/expected.json`. Each
reproducer is in the case format of `SPEC.md`: the ignore files, the tree,
and git's `check-ignore -v` answer as `expect`.

## Implementations, pinned

The latest releases on 2026-12-09 unless noted.

| implementation | version | how it is called |
|---|---|---|
| git (reference) | 2.56.1, and 2.43.0 for the legacy cases | `check-ignore -v -n -z --stdin`, cross-checked with `ls-files -o -i --exclude-standard` |
| libgit2 | 1.9.7 (bundled in pygit2 1.21.0; Debian unstable has the same) | `git_ignore_path_is_ignored` (pygit2 `path_is_ignored`), and `git_status_list_new` where noted |
| `ignore` crate (ripgrep, fd) | 0.4.35 | `WalkBuilder` (what ripgrep and fd do), and `Gitignore::matched_path_or_any_parents` (the single-path API) |
| ripgrep | 14.1.0 (Ubuntu package) | `rg --files` |
| gix-ignore (gitoxide) | 0.25.0 | `Search` over each leading directory |
| go-git | v5.19.4 | `plumbing/format/gitignore` matcher, and `Worktree.Status()` |
| git-pkgs/gitignore (Go) | v1.4.0 | `NewFromDirectory` + `MatchPath` |
| sabhiram/go-gitignore | 2021-09-23 (525f6e1, no releases) | `CompileIgnoreLines` + `MatchesPath` |
| dulwich (Python) | 1.2.22 | `IgnoreFilterManager.from_repo` |
| pathspec (Python) | 1.1.1 | `GitIgnoreSpec`, and `PathSpec` with `gitwildmatch` |
| gitignore_parser (Python) | 0.1.13 | `parse_gitignore` |
| node-ignore | 7.0.17 | default options (case-insensitive by design), and `{ ignorecase: false }` |

## How often each one is wrong

Share of random repositories where at least one file gets a different
verdict from git 2.56.1 (`research/ignorespec/impls/compare.py`). `flat`: one
`.gitignore` with 1 to 4 lines; `single`: one line; `prefix`: path patterns
with a literal start; `icase`: `core.ignoreCase=true`; `hsmall`: nested
`.gitignore`, `info/exclude` and `core.excludesFile`. Libraries that only
read one list are scored on the cases that have one list (41 of the icase
and 195 of the hsmall cases). `eN`: N cases raised an error or crashed.

| implementation | flat (3,000) | single (3,000) | prefix (500) | icase (800) | hsmall (2,000) |
|---|---|---|---|---|---|
| **ignorespec** | **0** | **0** | **0** | **0** | **0** |
| gix-ignore 0.25.0 | 0 | 0 | 0 | 2/41 (git's quirk, F11) | 0 |
| node-ignore 7.0.17, `ignorecase: false` | 0 | 0 | 0 | 14.6% (option off) | 0 |
| libgit2 1.9.7 | 1.5% e1 | 0.1% | 0.2% | 6.6% | 1.3% |
| git-pkgs/gitignore v1.4.0 | 1.0% | 0.5% | 0.8% | 25.4% (no ignoreCase) | 1.2% |
| dulwich 1.2.22 | 1.1% | 0.4% | 2.6% | 11.5% | 1.5% |
| `ignore` 0.4.35 `WalkBuilder` | 1.6% | 0.5% | 1.0% | 8.1% | 1.7% |
| `ignore` 0.4.35 `Gitignore` API | 8.9% e171 | 2.5% e51 | 5.4% e17 | 12.2% e3 | 5.6% e9 |
| go-git v5.19.4 matcher | 9.2% | 4.2% | 9.4% | 17.1% | 5.6% |
| go-git v5.19.4 `Status()` | 24.0% e469 | 15.8% e360 | 23.2% e77 | 50.1% e133 | 20.6% e243 |
| node-ignore 7.0.17, default | 13.3% | 5.8% | 10.8% | 4.9% | 7.2% |
| sabhiram/go-gitignore | 14.0% | 5.6% | 18.2% | 22.0% | 7.7% |
| pathspec 1.1.1 `GitIgnoreSpec` | 17.4% e361 | 5.6% e113 | 8.6% e33 | 29.3% e7 | 12.8% e21 |
| gitignore_parser 0.1.13 | 31.3% e187 | 13.8% e50 | 20.8% e23 | 34.1% e3 | 16.9% e7 |

The random tree names include `\`, `[ab]` and other odd bytes on purpose, so
these rates are upper bounds for everyday `.gitignore` files; the findings
below are the mechanisms behind them. go-git `Status()` errors (`invalid
path`) on file names that contain a backslash: that is a deliberate path
check, counted in `eN` but not a finding.

## Summary

| id | implementation | what happens | effect |
|---|---|---|---|
| F1 | libgit2 1.9.7 | NULL read in `does_negate_rule` for `!//`, `!\/` or `!/\/` after a wildcard rule in the top `.gitignore` | crash (SIGSEGV) of `git_ignore_path_is_ignored` and `git_status_*` |
| F2 | libgit2, `ignore` `Gitignore` API, go-git `Status()`, pathspec, sabhiram, gitignore_parser | a negation re-includes a file inside an excluded directory | the library reports files as not ignored that git ignores (`tmp/` + `!**/.gitkeep`) |
| F3 | ripgrep 14.1.0 / `ignore` 0.4.35 `WalkBuilder` (fd) | rules with a slash in `core.excludesFile` are matched relative to the search path, not the repository root | `/secret` hides `sub/secret` when searching from `sub/`, and nothing with an absolute path |
| F4 | `ignore` (both APIs), pathspec, gitignore_parser | backslash escapes inside `[...]` | `[a\-c]` is read as the range a-c; `[\]]` does not match `]` |
| F5 | `ignore` (both APIs) | `\/` (escaped slash) | git matches nothing; the walker hides every file in a subdirectory, the API also every top-level file |
| F6 | dulwich, go-git, `ignore`, pathspec | `***` is not `**` | `***/logs` misses `logs` and `x/y/logs` |
| F7 | go-git, sabhiram | no `[!...]`; go-git also no `[[:digit:]]`, `/B**`, `/**`, and `src//**` matches `src` | wrong verdicts on common glob forms |
| F8 | libgit2, pathspec, dulwich, git-pkgs, `ignore` API, gitignore_parser | line endings: a trailing tab, a trailing `\`, a lone `\` | libgit2 strips the tab and joins `x\` with the next line; others match a file named `x\`; `ignore` API and pathspec reject the whole file |
| F9 | pathspec, gitignore_parser, `ignore` API | lines git accepts raise an error (`!`, `\`, `x\`, `!\/`) | one unusual line disables every rule of the file |
| F10 | dulwich, go-git `Status()`, git-pkgs | `core.ignoreCase` | not applied to `info/exclude` and `core.excludesFile` (dulwich), or not at all |
| F11 | almost all | git's own case-folding quirk: under `core.ignoreCase`, `[A]` and `\A` match nothing | libraries "fix" it and disagree with git; libgit2 and ignorespec agree with git |
| F12 | `ignore` `Gitignore` API | `*/` matches files at the top | the parent walk reaches the root itself (the empty path), which `*/` matches |
| F13 | git-pkgs/gitignore | a `/` inside `[...]` splits the pattern | `[a/b]` does not match `a` |
| F14 | git itself, 2.52.0 | `match_pathname` changed for `**` glued to a literal start | `a**/b` and `foo**` answers differ between git 2.43 and 2.56 (SPEC.md 4.3) |

## F1. libgit2: NULL dereference on an empty negative pattern

```
--- .gitignore
*.o
!\/
--- tree
a.o
--- expect
I a.o ⇐ .gitignore:1:*.o
```

git ignores `a.o`. libgit2 1.9.7 crashes with SIGSEGV in both
`git_ignore_path_is_ignored` and `git_status_list_new` (pygit2
`path_is_ignored`, `status()`): reproducers `lg-crash` (`*` then `!//`) and
`lg-crash2`; `!/\/` crashes too. A rule without wildcards before it (`build`
then `!//`) and the same lines in a nested `.gitignore` do not crash.

Cause, in `src/libgit2/ignore.c` of 1.9.7: for a negative rule without
wildcards, `parse_ignore_file` calls `does_negate_rule`, which builds the
rule's path in a `git_str` and takes it with `path = git_str_detach(&buf)`
(line 124). The pattern is empty once libgit2 drops the leading and trailing
slash, and at the top level there is no `containing_dir`, so nothing was ever
allocated and `git_str_detach` returns NULL (`src/util/str.c:633`). The loop
then passes that NULL as the text to `wildmatch(git_str_cstr(&buf), path, ...)`
(line 155) for every earlier rule with a wildcard. gdb: `dowild+39`, the
text pointer register is 0, `si_addr` 0x0; the stack goes up through
`parse_ignore_file`, `git_attr_file__load`, `git_attr_cache__get`,
`push_one_ignore`, `git_fs_path_walk_up`, `git_ignore__for_path`.

Effect: a repository that ships such a `.gitignore` crashes any libgit2-based
program (pygit2, git2-rs, nodegit, libgit2sharp, rugged bindings) when it
asks for the status or ignore state of a path. git accepts the file and
ignores the odd line. A libgit2 2.0.0 release candidate exists (Debian
tracker, 2026-10-18) and was not tested.

## F2. A negation re-includes a file inside an excluded directory

git never looks inside an excluded directory, so no rule can re-include a
file below it (`gitignore(5)`: "It is not possible to re-include a file if a
parent directory of that file is excluded"). Several implementations decide
each path on its own and let a later negation win.

```
--- .gitignore
tmp/
!**/.gitkeep
--- tree
tmp/.gitkeep
tmp/a
--- expect
I tmp/ ⇐ .gitignore:1:tmp/
I tmp/.gitkeep ⇐ .gitignore:1:tmp/
I tmp/a ⇐ .gitignore:1:tmp/
```

| implementation | ignored | mechanism |
|---|---|---|
| git, ignorespec, `ignore` `WalkBuilder`, gix-ignore (walked), git-pkgs, dulwich, node-ignore | `tmp/.gitkeep`, `tmp/a` | |
| libgit2 `git_ignore_path_is_ignored` | `tmp/a` only | it checks the path itself first and then each parent, and stops at the first rule that matches at any level, so a negation on the file beats the excluded parent. A negation without wildcards is dropped at parse time unless it textually "negates" an earlier rule, which is why `build/` + `!build/keep.txt` happens to agree with git. libgit2's own `git_status_list_new` gets this case right: the two APIs of one library disagree |
| `ignore` `Gitignore::matched_path_or_any_parents` | `tmp/a` only | same bottom-up walk (documented as "path or any of its parents") |
| go-git `Status()`, pathspec, sabhiram, gitignore_parser | `tmp/a` only | each path matched alone |

Also `negate-in-excluded-dir` (`build/` + `!build/keep.txt`: go-git
`Status()`, `ignore` API, pathspec, sabhiram, gitignore_parser),
`negate-dir-in-excluded-dir` (`/out/` + `!logs/`), and
`nested-wildcard-negate` (`out/` with `!*` in `out/.gitignore`: libgit2
reports `out/keep` and `out/.gitignore` not ignored; git never reads a
`.gitignore` inside an excluded directory).

## F3. ripgrep and fd: `core.excludesFile` rules are anchored to the search path

```
--- core.excludesFile
/secret
--- tree
secret
sub/secret
--- expect
I secret ⇐ core.excludesFile:1:/secret
```

`findings.py` also runs the `rg` binary with this global excludes file (set
in `~/.gitconfig`):

| command | files listed | git lists |
|---|---|---|
| `rg --files` at the top | `sub/secret` | `sub/secret` |
| `rg --files` in `sub/` | nothing (it hides `sub/secret`) | `sub/secret` |
| `rg --files /abs/path/to/repo` | `secret`, `sub/secret` | `sub/secret` |

The `ignore` crate builds the global matcher with an empty root
(`GitignoreBuilder::new("")`), so a rule with a slash is matched against the
path as ripgrep holds it: relative to the current directory, or absolute.
`excludesfile-relative` (`sub/secret`) fails the same way. The walker
harness (absolute root, like fd with an absolute path) misses both. ripgrep
also reads `core.excludesFile` only from the global git config, not from the
repository's `.git/config`; that is documented behavior.

## F4. Backslash escapes inside brackets

```
--- .gitignore
[a\-c]
--- tree
-
b
--- expect
I - ⇐ .gitignore:1:[a\-c]
```

git's wildmatch reads `\-` as a literal `-`, so the set is `a`, `-`, `c`.
The `ignore` crate (API and walker), pathspec and gitignore_parser read the
range `a-c` and ignore `b` instead of `-`. With `[\]]` (git: matches `]`)
the same libraries ignore nothing.

## F5. `\/`

git: `\/` is a pattern with a slash, anchored, that matches nothing. The
`ignore` walker hides `d/b`; the `ignore` API also reports `a` and
`.gitignore` as ignored. pathspec and gitignore_parser raise an error.

## F6. `***`

```
--- .gitignore
***/logs
--- tree
logs
x/y/logs
--- expect
I logs ⇐ .gitignore:1:***/logs
I x/y/logs ⇐ .gitignore:1:***/logs
```

wildmatch treats any run of stars that fills a whole path segment as `**`.
dulwich, go-git (both), the `ignore` crate (both) and pathspec ignore
neither file.

## F7. go-git and sabhiram glob gaps

| reproducer | git ignores | go-git (matcher and `Status()`) | sabhiram |
|---|---|---|---|
| `negated-class`: `[!a]`, tree `a b` | `b` | `a` | `a` |
| `posix-class`: `[[:digit:]]`, tree `7 x` | `7` | nothing | |
| `glued-starstar`: `/B**`, tree `B Bx` | `B`, `Bx` | nothing | |
| `starstar-root`: `/**`, tree `a` | `a`, `.gitignore` | nothing | nothing |
| `double-slash`: `src//**`, tree `src` (a file) | nothing | `src` | |

## F8. Line endings: trailing tab, trailing backslash, lone backslash

git strips trailing spaces only, not tabs; a trailing unescaped `\` leaves a
pattern that matches nothing.

| reproducer | git | differs |
|---|---|---|
| `trailing-tab`: `build⟨tab⟩`, tree `build` | not ignored | libgit2, pathspec: ignored |
| `trailing-backslash-next-line`: `x\` then `secret` | `secret` ignored | libgit2: `secret` not ignored (the two lines are joined); dulwich, git-pkgs, gitignore_parser: also `x\` ignored; `ignore` API, pathspec: error |
| `lone-backslash`: `\`, tree `\ a/\` | nothing | dulwich, git-pkgs: both ignored; `ignore` API, pathspec, gitignore_parser: error |

## F9. Valid lines that make a library reject the file

`!` alone, `\` alone, `build/\` and `!\/` are lines git reads without
complaint (they match nothing). pathspec raises `GitIgnorePatternError`,
the `ignore` crate's `GitignoreBuilder` returns "dangling '\'", and
gitignore_parser raises `IndexError` (also on `**` and `/**`). A program
that loads the whole file through these libraries then has no rules at all,
or stops (`bang-alone`, `dangling-backslash-line`, `lone-backslash`).
In the random run this was 361 of 3,000 flat cases for pathspec.

## F10. `core.ignoreCase`

| reproducer (`config ignorecase`, rule `*.LOG`, file `a.log`) | git | differs |
|---|---|---|
| `icase-gitignore` | ignored | go-git (both), git-pkgs, pathspec, sabhiram, gitignore_parser: not ignored |
| `icase-info-exclude` | ignored | dulwich, go-git `Status()`, git-pkgs |
| `icase-excludesfile` | ignored | dulwich, go-git `Status()`, git-pkgs |

dulwich folds case for `.gitignore` but not for the other two sources;
go-git and git-pkgs have no ignoreCase support. node-ignore folds case by
default, which differs from git on case-sensitive file systems (by design).

## F11. git's case-folding quirk

```
config ignorecase
--- .gitignore
[A]
\B
--- tree
A
a
B
b
--- expect
```

Under `core.ignoreCase`, git's wildmatch lowercases the text but compares a
single bracket member and an escaped byte as written, so `[A]` and `\B`
match nothing (`SPEC.md` 6). Every library except libgit2 (which carries the
same wildmatch) ignores some of these files. This is git's behavior, not
theirs to fix, but a tool that wants git's answer has to copy it.

## F12. `ignore` API: `*/` and the root

```
--- .gitignore
*/
--- tree
a
d/b
--- expect
I d/ ⇐ .gitignore:1:*/
I d/b ⇐ .gitignore:1:*/
```

`matched_path_or_any_parents("a", false)` walks up to the root directory
itself, the empty path, which `*/` matches as a directory, so it reports
`a` and `.gitignore` as ignored. gitignore_parser does the same.

## F13. git-pkgs/gitignore: `/` inside brackets

`[a/b]` is one bracket expression to git (any of `a`, `/`, `b`; the slash
makes the pattern anchored), so it ignores the top-level `a`. git-pkgs
splits patterns at every `/` before parsing brackets and ignores nothing;
go-git and pathspec also miss it.

## F14. git 2.52 changed `match_pathname`

Not a library bug: git itself answers differently since 2.52.0
(`jk/match-pathname-fix`, "foo**/bar matched foobar"). `match_pathname` now
keeps the last byte of a literal prefix when it hands the rest to wildmatch,
so `**` glued to the prefix (`a**`, `foo**/bar`) no longer counts as a
whole segment. 7 of the first 2,000 recorded cases changed between git
2.43.0 and 2.56.1. ignorespec follows 2.52 and later by default and offers
`Dialect::Before2_52`; `spec/cases/legacy/` holds 600 cases with git
2.43.0's answers.

## Not counted as findings

- node-ignore's default case-insensitivity: documented.
- go-git `Status()` refusing file names with a backslash: a deliberate path check.
- ripgrep re-including `.git` with a rule like `!*/`
  ([discussion #2800](https://github.com/BurntSushi/ripgrep/discussions/2800)):
  ripgrep applies rules as written, git never looks inside `.git`; the
  maintainer called it expected.
- Andrew Nesbitt's survey [The many flavors of ignore files](https://nesbitt.io/2026/02/12/the-many-flavors-of-ignore-files)
  (2026-02-12) describes the go-git nested-pattern bug and proposes a shared
  conformance suite; git-pkgs/gitignore is his git-compatible Go library,
  tested against git's `t3070` wildmatch tests and a random check-ignore
  comparison. `SPEC.md` and `spec/cases/` are such a suite.

# Glob layer: where glob libraries disagree with bash

`ignorespec::glob` (GLOB.md) reproduces bash 5.3's pathname expansion. The
same random trees were given to the glob libraries that say they follow
bash or the shell. The differential run is `research/ignorespec/glob/diff.py`,
over the 3,996 cases of `spec/glob/portable.txt`: ASCII names, no escapes,
default options (`globstar`, `nullglob`, no `dotglob`). The reference is
bash 5.3 with its 20 patches, in the C locale. The 15 reproducers are in
`research/ignorespec/glob/findings/repros.txt`.

**Disclosure status: none of these has been reported upstream either.**
That is the owner's decision. G6 is already known upstream
([mrmlnc/fast-glob#380](https://github.com/mrmlnc/fast-glob/issues/380)).
For the others, only a short web search was done for existing reports.

G9 makes Node's `fs.globSync` spend 3 to 4 seconds and then throw
`RangeError` on a nine-byte pattern. A program that globs patterns from
untrusted input should treat it as a resource-exhaustion issue. Only Node
22 was tested, so check a current Node release before reporting it.

## How to check

```sh
make -C crates/ignorespec oracles        # also builds bash 5.3 + patches and installs the glob libraries
make -C crates/ignorespec glob-findings  # bash and every library still give the recorded answers
make -C crates/ignorespec glob-diff      # reprints the table below (about 2 minutes)
```

`findings/check.py` lays out each reproducer on disk and asks bash and every
library. It then compares their answers with
`research/ignorespec/glob/findings/expected.json`, which holds 36 recorded
library answers. `glob-recheck` re-asks bash for the expect sections.

## Implementations, pinned

| implementation | version | how it is called |
|---|---|---|
| bash (reference) | 5.3 + patches 001 to 020 (5.3.20), C locale | `shopt -s globstar nullglob; for f in WORD; do printf '%s\0' "$f"; done` |
| picomatch | 4.0.7 | `picomatch(pattern)(path)` over every path of the tree, default and `{ posix: true }` |
| micromatch | 4.0.8 (with picomatch 2.3.2) | `micromatch.isMatch(path, pattern)`, default and `{ posix: true }` |
| minimatch | 11.0.12 | `minimatch(path, pattern)` over every path |
| fast-glob | 3.3.3 | `fg.sync(pattern, { cwd, onlyFiles: false })` |
| tinyglobby | 0.2.17 | `globSync([pattern], { cwd, onlyFiles: false, expandDirectories: false })` |
| glob | 15.0.3 | `globSync(pattern, { cwd })` |
| Node.js `fs.globSync` | v22.23.5 | `fs.globSync(pattern, { cwd })` |
| Python `glob` | 3.13.18 | `glob.glob(pattern, root_dir=..., recursive=True)` |
| Python `pathlib` | 3.13.18 | `Path(root).glob(pattern)` |
| wcmatch | 13.0 | `glob.glob(pattern, flags=GLOBSTAR \| BRACE, root_dir=...)` |
| doublestar (Go) | v4.10.7 | `doublestar.Glob(os.DirFS(root), pattern)`, default and `WithNoHidden()` |
| Go `path/filepath` | go1.24.7 | `filepath.Glob(filepath.Join(root, pattern))` |
| glob (Rust) | 0.3.4 | `glob_with` with `require_literal_separator` and `require_literal_leading_dot` |
| globset (Rust) | 0.4.22 | `GlobBuilder::new(pattern).literal_separator(true)` over every path |

The harnesses are in `research/ignorespec/glob/impls/`. Matchers that only
test strings (picomatch, micromatch, minimatch, globset) are given every
path of the tree, and a directory is also tried with a trailing `/` when the
pattern ends in `/`.

## How often each one is wrong

The share of the 3,996 cases where the set of paths differs from bash's.
Order, duplicates, a trailing `/` and a leading `./` are not differences.
A pattern the library rejects counts as a difference. The columns on the
right are the most common features of the differing cases. `dotfiles`
marks a difference made only of paths with a hidden component.

| implementation | differs | main categories (cases) |
|---|---|---|
| **ignorespec** | **0** | |
| wcmatch.glob | 3 (0.1%) | `[=equiv=]` `[.sym.]` 3, `**` 2 |
| glob | 8 (0.2%) | `**` 5, `{}` 3, `[=equiv=]` `[.sym.]` 3 |
| Node `fs.globSync` | 80 (2.0%) | rejects the pattern 55, `[:class:]` 47, `{}` 45, `**` 31 |
| minimatch | 105 (2.6%) | `**` 101 (`a/**` does not match `a`), `{}` 19, `[:class:]` 17 |
| picomatch `{posix:true}` | 190 (4.8%) | dotfiles 127, `**` 76, `{}` 57, `[:class:]` 51, `[!` 47 |
| micromatch `{posix:true}` | 197 (4.9%) | dotfiles 124, `**` 77, `[:class:]` 57, `{}` 56, `[!` 51 |
| picomatch | 367 (9.2%) | `[!` 224, dotfiles 115, `**` 107, `{}` 87 |
| micromatch | 370 (9.3%) | `[!` 224, dotfiles 113, `**` 107, `{}` 87 |
| fast-glob | 374 (9.4%) | dotfiles 130, `**` 94, plain 82, `{}` 80, trailing `/` 76 |
| tinyglobby | 460 (11.5%) | trailing `/` 276, dotfiles 170, `**` 149, `{}` 84 |
| doublestar `WithNoHidden` | 563 (14.1%) | `[:class:]` 311, rejects the pattern 198, `{}` 140, `**` 122 |
| Python `glob` | 603 (15.1%) | `{}` 257, `[:class:]` 256, `[^` 176, `**` 115 |
| globset | 930 (23.3%) | dotfiles 559, `**` 444, rejects the pattern 223 |
| doublestar | 1,034 (25.9%) | dotfiles 572, `**` 390, `[:class:]` 311 |
| Python `pathlib` | 1,076 (26.9%) | dotfiles 560, `**` 374, `{}` 258, `[:class:]` 256 |
| rust glob | 1,360 (34.0%) | `**` 706, rejects the pattern 480, `{}` 410 |
| Go `filepath.Glob` | 1,655 (41.4%) | `**` 581, dotfiles 346, rejects the pattern 340, `{}` 320 |

Most of the large rates are documented design choices, listed under
"Documented differences" below. The findings are the cases where a
library's own documentation says it follows bash, the shell or POSIX on
the point in question.

## Summary

| id | implementation | pattern and tree | bash 5.3 | library |
|---|---|---|---|---|
| G1 | picomatch, micromatch (default) | `[!a]` on `!`, `a`, `b` | `!` `b` | `!` `a` |
| G2 | picomatch, micromatch (default) | `[!]a]` on `]`, `a`, `b` | `b` | nothing |
| G3 | picomatch and micromatch `{posix:true}`, fast-glob, tinyglobby | `[!x]?` on `.h`, `ab` | `ab` | `.h` `ab` |
| G4 | tinyglobby | `*/` on `d/x`, `f` | `d/` | `d` `f` |
| G5 | tinyglobby, glob | `[.]` on `a` | nothing | `.` |
| G6 | fast-glob | `?/*` on `d/x` | `d/x` | nothing |
| G7 | fast-glob | `f/*` on the file `f` | nothing | throws `ENOTDIR` |
| G8 | glob, Node `fs.globSync`, tinyglobby | `f/**` on the file `f` | nothing | `f` |
| G9 | Node `fs.globSync` | `{1..2..0}` on `1`, `2` | `1` `2` | 3 to 4 s, then `RangeError: Invalid array length` |
| G10 | Node `fs.globSync` | `[[:alpha:]]-x` on `a-x` | `a-x` | throws `SyntaxError: Invalid regular expression` |
| G11 | Node `fs.globSync`; tinyglobby, rust glob | `**/.?` on `.h/.A` | `.h` | `.h` `.h/.A`; nothing |
| G12 | Node `fs.globSync` | `[[:print:]]` on `a`, `b` | `a` `b` | nothing |
| G13 | minimatch, glob | `[^][[:graph:]]` on `]`, `a`, `b` | nothing | `a` `b` |
| G14 | bash 5.3 itself | `[[.bogus.]]` on the byte `0xFF`, `a` | `⟨ff⟩` | (bash 5.2: nothing) |
| G15 | bash 5.2 itself | `[[=a=]]` on `[a]`, `a` | `a` | (bash 5.2: `[a]` `a`) |

## G1. picomatch and micromatch: `[!a]` is not negation by default

picomatch's README says "full support for standard and extended Bash glob
features, including braces, extglobs, POSIX brackets". The POSIX `[!...]`
negation is only turned on by the `posix` option, which the README
describes as "Support POSIX character classes". In `lib/parse.js` (line
751 in 4.0.7, line 722 in the picomatch 2.3.2 that micromatch uses), `!`
after `[` becomes `^` only when `opts.posix === true`. Without it, `[!a]`
is the regular-expression class `[!a]` and matches `!` or `a`, which is the
opposite of what was asked. A build glob like `src/[!_]*.ts` silently
selects the wrong files. In the table, 224 of
picomatch's 367 differences involve `[!`. `{ posix: true }` fixes these (G1
and G2), and minimatch, glob and Node get them right.

## G2. picomatch and micromatch: `[!]a]`

A `]` right after `[!` is a literal in POSIX and bash, so `[!]a]` means
"not `]` and not `a`". picomatch and micromatch match nothing. With
`{ posix: true }`, picomatch gives bash's answer.

## G3. A negated bracket matches a leading period

POSIX (2.13.3) says that a leading period in a file name must not be
matched by a bracket expression with a non-matching list, such as `[!x]`.
bash, glob and wcmatch follow this. picomatch and micromatch with
`{ posix: true }`, fast-glob and tinyglobby list `.h` for `[!x]?`, so a
pattern without a dot selects hidden files.

## G4. tinyglobby: `*/` lists files

A trailing `/` restricts a glob to directories. tinyglobby 0.2.17 returns
the file `f` too. fast-glob returns only `d`. This accounts
for 276 of tinyglobby's 460 differences.

## G5. `[.]` matches the starting directory

`[.]` on a tree without dotfiles gives nothing in bash, because `.` and `..`
are never matched by a pattern. tinyglobby and glob 15 return `.`, the
directory the search started from. glob's README lists its known
differences from bash, and this is not among them.

## G6. fast-glob: `?/*` finds nothing

The directory `d` matches `?`, so bash gives `d/x`. fast-glob 3.3.3 gives
nothing. This is a known issue,
[mrmlnc/fast-glob#380](https://github.com/mrmlnc/fast-glob/issues/380).
tinyglobby, which replaces fast-glob in many projects, gets it right.

## G7. fast-glob: a file used as a directory throws

`f/*` where `f` is a file has no matches in bash. fast-glob throws `ENOTDIR`
instead of returning an empty list. In the random run, `?/` threw the same
error.

## G8. `f/**` lists the file `f`

`**` matches zero or more directories, so `f/**` lists `f/` and everything
under it when `f` is a directory, and nothing when `f` is a file. glob 15,
Node's `fs.globSync` and tinyglobby return the file `f`. wcmatch agrees with
bash.

## G9. Node `fs.globSync`: a brace step of 0

bash treats a step of 0 in `{1..2..0}` as 1, which gives `1 2`. Node
22.23.5's `fs.globSync` runs for 3 to 4 seconds on this nine-byte pattern
and then throws `RangeError: Invalid array length`. The `glob` 15 package,
with its current brace expansion, gives `1 2`. See the disclosure note at
the top of this part.

## G10. Node `fs.globSync`: a class followed by `-`

`[[:alpha:]]-x` makes Node 22.23.5's `fs.globSync` throw `SyntaxError:
Invalid regular expression: /^(?!\.)[\p{L}\p{Nl}]\-x$/u: Invalid escape`.
The `-` after the class is escaped as `\-`, which a regular expression
with the `u` flag does not accept outside a class. The `glob` 15 package matches `a-x`. 55 of Node's
80 differences are patterns it rejects.

## G11. `**` and hidden directories

Without `dotglob`, `**` never enters a hidden directory, but `**/.?` still
matches the hidden directory `.h` itself, because the last segment starts
with a `.`. Node's `fs.globSync` also enters `.h` and lists `.h/.A`.
tinyglobby and rust glob list nothing.

## G12. Node `fs.globSync`: `[[:print:]]` matches nothing

`[:print:]` is every printable byte. Node 22.23.5's `fs.globSync` matches
no file with it. The `glob` 15 package matches `a` and `b`.

## G13. minimatch and glob: `[^][[:graph:]]`

The `]` right after `[^` is literal, so this is "not `]`, not `[`, and not
a graphic character". No name in the tree matches. minimatch and glob 15
match `a` and `b`. wcmatch agrees with bash.

## G14. bash 5.3: an unknown collating symbol matches byte 0xFF

In bash 5.3, `[[.bogus.]]` matches a file whose name is the single byte
`0xFF`, in pathname expansion and in `[[ ... == ... ]]`. bash 5.2 matches
nothing. POSIX leaves an invalid collating symbol undefined. The cause is
visible in `lib/glob/sm_loop.c` (line 522): `collsym` returns `INVALID`
(-1) for an unknown name, and the unibyte matcher stores it in an
`unsigned char`, which makes it 0xFF.
ignorespec follows 5.3 and records the case in `spec/glob/basics.txt`.

## G15. bash 5.2: `[[=a=]]` also matches `[a]`

In bash 5.2, `[[=a=]]` also matches the name `[a]`: when the equivalence
class fails to match, the `[` is taken literally and the rest of the
pattern is matched against the name. bash 5.3 matches only `a`. This is
the only difference between 5.2 and 5.3 found on the recorded cases,
together with G14 (5 of 9,007 cases).

## Documented differences

These make up most of the large rates above. They are documented, so they
are not counted as findings.

- **Dotfiles:** Python `pathlib`, doublestar (default), globset and
  `filepath.Glob` match names that start with `.` with `*` and `?`.
  doublestar's `WithNoHidden()` is its shell-like mode.
- **Python `glob`:** `[^...]` is not negation (only `[!...]` is), and
  there are no braces or `[:class:]`.
- **doublestar:** no `[:class:]`.
- **rust glob:** `**` alone lists only directories, and `a**` is rejected.
- **Go `filepath.Glob`:** no `**`, no braces, no classes.
- **minimatch and glob:** `[=c=]` and `[.sym.]` are not supported (glob's
  README says so). minimatch's `a/**` does not match `a` itself, while
  bash lists `a/` (101 of its 105 differences).

## Not counted

- glob, Node and doublestar list `.` (the starting directory) for `**`.
  This is by design, so `.` is left out of every comparison. G5 is
  different: a bracket that matches `.`.
- String matchers (picomatch, micromatch, minimatch, globset) cannot know
  whether a path is a file or a directory. For a pattern that ends in `/`,
  each directory is also tried with the slash, as described under
  "Implementations, pinned".
- bash prints a word without pattern characters even when no such file
  exists. Such a word is counted only when it names an existing path.
