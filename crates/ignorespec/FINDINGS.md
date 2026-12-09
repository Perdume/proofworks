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
