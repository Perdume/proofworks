# git's ignore rules, with examples

The rules as git 2.52 and later apply them. Each example runs `ignorespec` in the example
repository of [SKILL.md](../SKILL.md) (`sh make-example-repo.sh` builds it). The same rules
are written as a specification with 2,929 test cases whose answers come from git itself:
[ignorespec SPEC.md](https://github.com/Perdume/proofworks/blob/main/crates/ignorespec/SPEC.md).

## Where rules come from

git asks these sources in order and stops at the first one that has a matching line, even
when that line is a negation:

| Order | Source | Who it affects | How to find it |
|---|---|---|---|
| 1 | the `.gitignore` in the path's own directory, then each parent's, up to the top | everyone (committed) | `proofkit ignorespec why` names the file |
| 2 | `.git/info/exclude` | this clone only | `git rev-parse --git-path info/exclude` (in a linked worktree it is the main repository's) |
| 3 | the global excludes file: `core.excludesFile`, or when unset `$XDG_CONFIG_HOME/git/ignore`, else `~/.config/git/ignore` | this user, every repository | `git config --show-origin --get core.excludesFile` |

Within one file, the **last** matching line wins. A deeper `.gitignore` therefore beats the
top-level one:

```console
$ sh make-example-repo.sh
$ printf '*.map\n' >> .gitignore
$ printf '!index.js.map\n' >> packages/web/.gitignore
$ touch packages/web/index.js.map packages/web/app.js.map
$ proofkit ignorespec why packages/web/index.js.map packages/web/app.js.map
packages/web/index.js.map: not ignored
  re-included by packages/web/.gitignore:2: !index.js.map
    overrides .gitignore:16: *.map for packages/web/index.js.map
packages/web/app.js.map: ignored
  matched by .gitignore:16: *.map
```

and a negation in `.gitignore` re-includes what `.git/info/exclude` or the global file
excludes:

```console
$ sh make-example-repo.sh
$ printf '!notes.swp\n' >> .gitignore
$ proofkit ignorespec why notes.swp
notes.swp: not ignored
  re-included by .gitignore:16: !notes.swp
    overrides .git/info/exclude:1: *.swp for notes.swp
```

Also:

- A `.gitignore` inside an excluded directory is never read (`why` marks its rules
  `(this file is never read)`).
- A `.gitignore` that is a symbolic link is not read (git 2.32 and later).
- An ignore file of 100 MiB or more is skipped (git 2.45.3, 2.46.0 and later).
- Patterns passed with `--exclude` to `git ls-files` come before all of these.

## Directories

- **An excluded directory excludes everything below it.** git does not walk into it, so no
  negation for a path inside it is ever applied, and its own `.gitignore` is not read. To
  keep something inside, exclude the contents (`build/*`) and re-include each directory on
  the way down (`!build/assets/`, `build/assets/*`, `!build/assets/logo.svg`).
- **A trailing `/` matches directories only.** `logs2/` does not match a file named
  `logs2`; one trailing slash is removed before matching, so `a//` matches nothing.
- **Without a trailing `/`, a pattern matches files and directories alike**: `build`
  excludes a directory `build/` and everything in it.
- `git status` shows an untracked directory as one line (`?? logs/`); `git status -uall`
  lists the files in it.

```console
$ sh make-example-repo.sh
$ touch logs2
$ printf 'logs2/\n' >> .gitignore
$ proofkit ignorespec why logs2
logs2: not ignored
  no pattern matches it.
$ git status --short -uall
 M .env
 M .gitignore
?? cache.tmp
?? logs/.gitkeep
?? logs2
?? packages/web/config/local.json
```

## Reading the file

- Lines end at LF. One CR before the LF is removed, so CRLF files work. A UTF-8 byte order
  mark at the start is skipped.
- A line is a comment only when its **first** byte is `#`. There are no inline comments:
  `*.bak # editor backups` is a single pattern that matches a name ending in
  `.bak # editor backups`. `\#` starts a pattern with a literal `#`.
- Trailing spaces are removed unless escaped (`\ `). Trailing tabs are **not** removed.
  Leading spaces are kept. A line of only spaces matches nothing.
- A pattern ending in a single backslash matches nothing.
- The file is read as bytes. A UTF-16 file (what Windows PowerShell 5 writes for
  `echo x > .gitignore` and `Out-File`) matches nothing.

```console
$ sh make-example-repo.sh
$ printf '*.bak # editor backups\n' >> .gitignore
$ touch config.bak
$ proofkit ignorespec why config.bak
config.bak: not ignored
  no pattern matches it.
```

A UTF-16 `.gitignore` starts with the bytes `ff fe` (or `fe ff`); convert it to UTF-8:

```console
$ sh make-example-repo.sh
$ printf '\xff\xfe*\x00.\x00t\x00m\x00p\x00\r\x00\n\x00' > .gitignore
$ proofkit ignorespec why cache.tmp
cache.tmp: not ignored
  no pattern matches it.
$ head -c 2 .gitignore | od -An -tx1
 ff fe
$ iconv -f UTF-16 -t UTF-8 .gitignore > .git/gitignore.utf8 && mv .git/gitignore.utf8 .gitignore
$ proofkit ignorespec why cache.tmp
cache.tmp: ignored
  matched by .gitignore:1: *.tmp
$ cat -et .gitignore
*.tmp^M$
```

(In PowerShell: `Set-Content -Encoding utf8 .gitignore 'node_modules/'`, or
`Add-Content -Encoding utf8` to append.)

## Patterns

- A leading `!` makes a pattern a negation; `\!` is a literal `!`; a lone `!` matches nothing.
- **Anchoring**: a `/` at the start or in the middle makes the pattern a path relative to the
  `.gitignore`'s directory. Otherwise it matches the last component of a path at any depth
  below that directory. A trailing `/` alone does not anchor.
- A pattern in `sub/.gitignore` is matched against the path below `sub/`.

### Wildcards and the git 2.52 change

- `?` matches one byte other than `/`; `*` any run of bytes without `/`.
- `**` matches across directories only as a whole path component: `**/x` (at any depth),
  `x/**` (everything inside `x`, not `x` itself), `a/**/b` (zero or more directories).
  Anywhere else `**` is `*`: `x**y` matches `xzzy` but not `x/y`.
- `[abc]`, `[a-c]`, `[!a]` and `[^a]` match one byte; `]` first and `-` first or last are
  members; a backslash escapes inside brackets too. They never match `/` in a path pattern.
- `[[:alpha:]]` and the other classes are ASCII only; an unknown class or an unterminated
  `[` makes the whole pattern match nothing.
- A backslash makes the next byte literal (`\*`, `\?`, `\[`, `\ `, `\\`).

git 2.52.0 fixed `**` glued to the end of a name before a `/`: `tmp/cache**/data` now
means `tmp/cache*/data`. Older git read the `**` as "any number of directories" there, so
the same `.gitignore` gives different answers on different machines. `ignorespec` follows
2.52 by default and the older behavior with `--before-2.52`:

```console
$ sh make-example-repo.sh
$ printf 'tmp/cache**/data\n' >> .gitignore
$ proofkit ignorespec why tmp/cache/v2/data tmp/cache-v2/data
tmp/cache/v2/data: not ignored
  no pattern matches it.
tmp/cache-v2/data: ignored
  matched by .gitignore:16: tmp/cache**/data
$ proofkit ignorespec --before-2.52 why tmp/cache/v2/data
tmp/cache/v2/data: ignored
  matched by .gitignore:16: tmp/cache**/data
```

Write what is meant so every git version agrees: `tmp/cache*/data` (one level) or
`tmp/cache*/**/data` (any depth).

## Case (`core.ignoreCase`)

`git init` and `git clone` set `core.ignoreCase = true` on case-insensitive file systems
(macOS and Windows by default); on Linux it is unset, which means false. With it, letters
match regardless of ASCII case, so a pattern written with the wrong case works on a laptop
and fails in Linux CI, or the reverse:

```console
$ sh make-example-repo.sh
$ printf 'Docs/_build/\n' >> .gitignore
$ mkdir -p docs/_build && touch docs/_build/index.html
$ proofkit ignorespec --ignore-case why docs/_build/index.html
docs/_build/index.html: ignored
  the directory docs/_build/ is excluded by .gitignore:16: Docs/_build/
  git does not look inside an excluded directory, so everything below it is ignored.
$ proofkit ignorespec --no-ignore-case why docs/_build/index.html
docs/_build/index.html: not ignored
  no pattern matches it.
$ git config --get core.ignoreCase; echo "exit=$?"
exit=1
```

Write patterns in the exact case of the files. Under `core.ignoreCase`, an escaped
uppercase letter (`\A`) or one alone in brackets (`[A]`) still compares as written
(SPEC.md section 6).

## Other ignore files

`.gitignore` look-alikes have their own rules; never carry a conclusion across:

- **`.dockerignore`**: patterns are relative to the build context root (a leading or
  trailing `/` makes no difference), matched with Go's `filepath.Match` plus `**`; `*.md`
  matches only top-level files, `**/*.md` all of them
  ([Docker docs](https://docs.docker.com/build/building/context/#dockerignore-files)).
- **`.npmignore`**: where one exists, npm does not use `.gitignore`; with neither, npm
  still skips some files by default, and `files` in `package.json` lists what to include
  ([npm docs](https://docs.npmjs.com/cli/v11/using-npm/developers#keeping-files-out-of-your-package)).
  `npm pack --dry-run` shows what would be published.
- Libraries that read `.gitignore` for other tools (the `ignore` crate behind ripgrep and
  fd, node-ignore, Python's pathspec, go-git, libgit2) reimplement git's rules and differ
  from git on some inputs
  ([FINDINGS.md](https://github.com/Perdume/proofworks/blob/main/crates/ignorespec/FINDINGS.md)).
  When the question is what git does, ask git or ignorespec.

## Cheat sheet

| Question | ignorespec | git |
|---|---|---|
| Why is this path (not) ignored? | `proofkit ignorespec why PATH...` | `git check-ignore -v --no-index PATH...` (rule only) |
| Is it tracked? | `why` says `tracked` | `git ls-files -- PATH` |
| Which tracked files do the rules match? | | `git ls-files -ci --exclude-standard` |
| Which untracked files are ignored? | `proofkit ignorespec ls -i [--directory]` | `git ls-files -oi --exclude-standard [--directory]`, `git status --short --ignored` |
| Which untracked files are not ignored? | `proofkit ignorespec ls` | `git ls-files -o --exclude-standard` |
| What would an edit change? | `ls -i` before and after, then `diff` (SKILL.md step 3) | the same with `git ls-files -oi --exclude-standard` |
| What would `git clean -X` delete? | | `git clean -ndX` (`-n`: dry run; never run `-X` without it first) |
| Where are the other rule files? | `why` names them | `git rev-parse --git-path info/exclude`, `git config --show-origin --get core.excludesFile` |
| Does case matter here? | `--ignore-case` / `--no-ignore-case` | `git config --get core.ignoreCase` |
