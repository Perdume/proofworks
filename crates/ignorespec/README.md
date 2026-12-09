# ignorespec

gitignore matching that gives git's answer for every path, a written
specification of what that answer is, and a test suite that checks it
against git itself.

Almost every tool that reads `.gitignore` reimplements git's rules, and
almost every reimplementation is wrong somewhere: a negation that
re-includes a file inside an excluded directory, `[a\-c]` read as a range,
`***` not taken as `**`, a trailing tab stripped, `core.ignoreCase` applied
to one source but not another. [FINDINGS.md](FINDINGS.md) has the
reproducers for 13 libraries and tools, including a crash in libgit2 that a
repository's own `.gitignore` can trigger. ignorespec answers like git on
all of them.

- `no_std` + `alloc`, zero dependencies, `#![forbid(unsafe_code)]`, builds
  for `wasm32-unknown-unknown`. The `std` feature (default) adds repository
  discovery, git config reading, the index reader and a working-tree walk.
- A line-for-line port of git's `wildmatch.c` and the exclude logic of
  `dir.c`, git's quirks included, with git 2.52's change to `match_pathname`
  and the older behavior as `Dialect::Before2_52`.
- Faster than the `ignore` crate (ripgrep, fd) on the Linux kernel's 398
  `.gitignore` files: 1.15x on single-list matching, 1.55x on whole-tree
  decisions (100,000 paths, same answers as git).
- A glob layer, `ignorespec::glob`, with bash 5.3's pathname expansion as
  its reference: braces, `**`, dotfiles, a trailing `/`, and bash's order.
  It agrees with bash on 9,007 recorded cases, where the popular glob
  libraries differ on 0.1% to 41% ([GLOB.md](GLOB.md)).

## Library

```rust
use ignorespec::Ignore;

let mut ig = Ignore::new();
ig.add_gitignore(b"", b"build/\n!build/keep.txt\n*.o\n");
ig.add_gitignore(b"src", b"!keep.o\n");
ig.set_info_exclude(b"*.swp\n");
ig.set_excludes_file("~/.config/git/ignore", b".DS_Store\n");

assert!(ig.is_ignored(b"src/x.o", false));
assert!(!ig.is_ignored(b"src/keep.o", false));
// git never looks inside an excluded directory, so the negation is moot:
let d = ig.decide(b"build/keep.txt", false);
assert!(d.is_ignored());
assert_eq!(d.excluded_dir, Some(5));                 // decided at "build"
let m = d.matched.unwrap();
assert_eq!((m.source(), m.line()), (".gitignore", 1));
```

Paths are relative to the top of the working tree, `/`-separated, as bytes.
`decide` returns the rule git would print with `check-ignore -v`;
`explain` also lists every rule that matched along the way and the ones git
never applies. `set_ignore_case(true)` is `core.ignoreCase`.

With `std`, `fs::Repo::discover(dir)` finds the repository (including
`.git` files of worktrees and submodules), reads `core.excludesFile` and
`core.ignoreCase` from the system, global and repository config (with
`include.path`), and `Repo::walk` lists the working tree in git's order,
skipping excluded directories the way git does.

## Command line

```
ignorespec [-C DIR] [--plain] [--before-2.52] [--[no-]ignore-case] <command>
  why [--json] PATH...        why each path is or is not ignored
  check [-v] [-n] [-z] [--stdin] [--no-index] PATH...
                              byte-identical to git check-ignore
  ls [-i] [-z] [--directory]  git ls-files -o [-i] --exclude-standard
  glob [--dotglob] [--nocaseglob] [--no-globstar] [-z] [--exclude-standard | --ignored] WORD...
                              what bash prints for each WORD
  conform FILE...             run conformance case files
  conform-glob FILE...        run glob conformance case files
```

`why` is the command git does not have:

```
$ ignorespec why build/keep.txt
build/keep.txt: ignored
  the directory build/ is excluded by .gitignore:1: build/
  git does not look inside an excluded directory, so everything below it is ignored;
  these rules match the path but are never applied:
    .gitignore:2: !build/keep.txt
  to re-include something inside build/, exclude its contents instead of the directory:
    change `build/` to `build/*` (and re-include any subdirectory on the way down)
```

It also says when a path is tracked (ignore rules do not apply), when a
rule sits in a `.gitignore` git never reads, and which rules a match
overrides. `--json` gives the same as one object per path.

## Glob

`ignorespec::glob` answers what bash prints for
`for f in WORD; do printf '%s\n' "$f"; done` with `globstar` and
`nullglob`, in the C locale. It is a port of bash 5.3's `glob.c`,
`sm_loop.c` and `braces.c`.

```rust
use ignorespec::glob::{expand, Glob, MemTree, Options};

let tree = MemTree::new([(&b"src/a.c"[..], false), (b"src/.hidden.c", false), (b"docs", true)]);
let opts = Options::default();
assert_eq!(expand(b"**/*.{c,h}", opts, &tree), [b"src/a.c".to_vec()]);
assert!(Glob::new(b"src/**/*.c", opts).matches(b"src/a.c", false));
```

```
$ ignorespec glob --exclude-standard '**/*.rs'
```

This prints bash's answer without the files git ignores. `--ignored`
keeps only those. `spec/glob/` holds 9,007 cases with bash 5.3's answers.
The same random trees given to 13 glob libraries (picomatch, micromatch,
minimatch, fast-glob, tinyglobby, glob, Node's `fs.globSync`, Python's
`glob` and `pathlib`, wcmatch, doublestar, Go's `filepath.Glob`, and the
Rust `glob` and `globset` crates) differ from bash on 0.1% to 41% of
3,996 patterns. For example, picomatch and micromatch read `[!a]` as "`!`
or `a`" unless `posix: true` is set. [GLOB.md](GLOB.md) has the rules and
the API, and FINDINGS.md part 2 has 15 reproducers.

## The specification and the suite

[SPEC.md](SPEC.md) states the rules in prose, with 32 examples whose
answers come from git. `spec/cases/` holds 2,929 cases in the same format
(ignore files, a tree, git's `check-ignore -v` output): one-file patterns,
hierarchies with `info/exclude` and `core.excludesFile`, `core.ignoreCase`,
odd bytes (CRLF, BOM, tabs, trailing backslashes, UTF-8), the 2.52 prefix
rule, 600 cases with git 2.43.0's answers, and the FINDINGS reproducers.
Another implementation can run the suite through its own harness; the
format is described at the top of `SPEC.md`.

## Gate

```sh
make verify          # hygiene, wasm32 build, unit + conformance + on-disk CLI tests (~9 s warm),
                     # including the 9,007 glob cases and 946 of them on disk
make verify-full     # builds git 2.56.1 and 2.43.0, bash 5.3 and the other implementations, then:
                     # every recorded answer re-asked from git and bash, 20,000 fresh random
                     # gitignore cases and 6,000 glob cases, 1,500 fresh repositories and 1,000
                     # glob trees through the CLI, FINDINGS reproducers, kernel benchmark
```

The oracles are installed by `research/ignorespec/build-oracles.sh` into
`/tmp/ignorespec-oracles` (`ORACLES=...` to move it); nothing outside the
research scripts depends on them. See `research/ignorespec/README.md`.

## Not covered

Tracked files are never ignored; the library leaves that to the caller (the
CLI reads the index, v2 to v4, SHA-1 and SHA-256). Symlinked `.gitignore`
files are not followed, as in git. Sparse-checkout cone patterns,
`--exclude` options of other commands, and git's 100 MiB limit on ignore
files (since 2.45.3) are out of scope (SPEC.md section 7).
