---
name: gitignore-doctor
description: Finds out why git ignores or does not ignore a file, and fixes .gitignore without guesswork, by running ignorespec (git's own matching rules) to get the deciding file, line and pattern, the rules git never applies, and whether the file is already tracked, and by previewing which files an edit newly ignores or un-ignores before writing it. Use when the user asks why a file is ignored or not ignored, says .gitignore is not working, a file still shows up in git status after being added to .gitignore, git add says a path is ignored, a !negation has no effect, or asks to write, fix or review a .gitignore, keep an empty folder in git, or ignore a folder except one file. Also for Korean requests such as 왜 무시돼, 왜 무시가 안 돼, gitignore가 안 먹어, .gitignore에 넣었는데 git status에 계속 나와, .gitignore 고쳐 줘.
---

# gitignore doctor

Most `.gitignore` questions are answered by one of five rules that people, and models,
routinely get wrong:

- **A tracked file is never ignored.** Adding it to `.gitignore` changes nothing until it is
  removed from the index (`git rm --cached`).
- **Nothing inside an excluded directory can be re-included.** With `build/` excluded,
  `!build/keep.txt` is never applied: git does not even look inside `build/`.
- **A `/` anywhere but at the end anchors the pattern** to the directory of its `.gitignore`.
  `config/local.json` does not match `packages/web/config/local.json`; `local.json` would.
- **Rules come from several files**: every `.gitignore` on the way down (deepest wins),
  `.git/info/exclude`, and a global file that git reads even when `core.excludesFile` is unset.
- **Bytes matter**: a trailing tab is part of the pattern (trailing spaces are not), and a
  `.gitignore` saved as UTF-16 matches nothing.

**Never decide by reading `.gitignore` in your head, and never conclude "not ignored" from a
silent `git check-ignore`.** Run the tool, then report the file, line and pattern it names.

## Tools, in order of preference

1. **MCP tools of the proofkit server** (`proofkit mcp`), if it is connected (the plugin registers it):
   `gitignore_check` (`paths`, optional `root`, `ignore_case`, `git_version`) returns for
   each path whether it is ignored, whether it is tracked, the deciding source, line and
   pattern, the rules that match but are never applied, and a fix; `gitignore_whatif`
   (`edits: [{file, append | replace}]`, optional `root`, `limit`) lists the files an edit
   would newly ignore or stop ignoring, the tracked files it cannot affect, and added rules
   git would never apply, without writing anything. Use it for step 3 instead of the
   snapshot-and-diff.
2. **`proofkit ignorespec`** (same engine, checked against git on 2,929 recorded cases and
   20,000 random ones). If `proofkit` is not on `PATH` and `cargo` is, install it (one binary
   with every tool of this workspace, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit ignorespec why [--json] PATH...` explains each path (exit 0 if some path is
   ignored, 1 if none); `proofkit ignorespec check -v [--no-index] PATH...` prints exactly what
   `git check-ignore` prints; `proofkit ignorespec ls [-i] [--directory]` lists untracked files
   (`-i`: the ignored ones) like `git ls-files -o [-i] --exclude-standard`. Global options go before the command:
   `-C DIR`, `--ignore-case` / `--no-ignore-case`, `--before-2.52` (see step 2).
3. **git alone**, when neither is available, and say that the explanation is partial:
   `git ls-files -- PATH` (prints it only if tracked), `git check-ignore -v --no-index PATH`
   (the deciding rule), `git ls-files -ci --exclude-standard` (tracked files the rules match),
   `git status --short --ignored`. git does not say that a `!` line is dead, cannot preview an
   edit, and without `--no-index` prints nothing at all for a tracked path.

## Procedure

The examples run in a copy of [fixtures/](fixtures/), a small project, after
`sh make-example-repo.sh` turns it into a repository: `.env` was committed before
`.gitignore` listed it and has changed since, `.git/info/exclude` holds `*.swp`, and
everything else is untracked. In a real repository, skip that line.

### 1. See what git sees, and check whether the path is tracked

```console
$ sh make-example-repo.sh
$ git status --short
 M .env
?? cache.tmp
?? logs/
?? packages/web/config/
$ git ls-files -- .env build/keep.txt packages/web/config/local.json
.env
```

Every path `git ls-files` prints is tracked: ignore rules do not apply to it, whatever
`.gitignore` says (see [Already tracked](#already-tracked-gitignore-does-not-apply)).

### 2. Ask which rule decides

Pass every path the user asked about, including the ones they expect to be ignored:

```console
$ sh make-example-repo.sh
$ proofkit ignorespec why .env build/keep.txt packages/web/config/local.json
.env: tracked (ignore rules do not apply)
  git tracks this path, so no ignore rule affects it.
  it would be ignored by .gitignore:7: .env; run `git rm --cached` to stop tracking it.
build/keep.txt: ignored
  the directory build/ is excluded by .gitignore:3: build/
  git does not look inside an excluded directory, so everything below it is ignored;
  these rules match the path but are never applied:
    .gitignore:4: !build/keep.txt
  to re-include something inside build/, exclude its contents instead of the directory:
    change `build/` to `build/*` (and re-include any subdirectory on the way down)
packages/web/config/local.json: not ignored
  no pattern matches it.
```

| `why` says | Go to |
|---|---|
| `tracked (ignore rules do not apply)` | [Already tracked](#already-tracked-gitignore-does-not-apply) |
| `the directory X/ is excluded` and `never applied` | [A `!` inside an excluded directory](#a--inside-an-excluded-directory-does-nothing) |
| `no pattern matches it` although a line looks like it should | [anchoring](#a-slash-in-the-middle-anchors-the-pattern), [invisible bytes](#invisible-bytes-trailing-tabs-and-utf-16), [case](reference/rules.md#case-coreignorecase) |
| `matched by` a file the user did not mention | [Rules from other files](#rules-from-other-files) |
| `re-included by` ... `overrides` | a later line or a deeper `.gitignore` won: the listed rules in order |

The default follows git 2.52 and later. If `git --version` is older, add `--before-2.52`;
the only difference is a `**` glued to a name, such as `a**/b`
([rules](reference/rules.md#wildcards-and-the-git-252-change)). On macOS and Windows,
`core.ignoreCase` is usually true and changes the answer; `ignorespec` reads it from the
repository, so run it where the user's clone is, or pass `--ignore-case`.

### 3. Change `.gitignore`: preview, edit, compare

Record what is ignored now, make the edit, and compare. Keep the snapshot inside `.git/` so
it never shows up as a file of the project:

```console
$ sh make-example-repo.sh
$ proofkit ignorespec ls -i > .git/ignored.before
$ perl -pi -e 's{^build/$}{build/*}; s{^config/local\.json$}{**/config/local.json}; s{[ \t]+$}{}' .gitignore
$ proofkit ignorespec ls -i | diff .git/ignored.before - | grep '^[<>]'
< build/keep.txt
> cache.tmp
> packages/web/config/local.json
```

`<` lines are no longer ignored (they now appear in `git status`, and `git add -A` would
commit them); `>` lines are newly ignored. In a large tree add `--directory` to both
`ls` runs so an ignored directory is one line. Then:

- re-run `proofkit ignorespec why` on the paths the user asked about;
- run `git ls-files -ci --exclude-standard`: tracked files that the new rules match stay
  tracked until someone runs `git rm --cached`;
- if a `<` or `>` line is a surprise, show it to the user before keeping the edit
  (`git checkout -- .gitignore` undoes it when `.gitignore` is committed).

### 4. Report

Name the file, line and pattern that decides each path, quote the tool output, give the
fix, and list the files whose status the fix changes. For a tracked file, also say what
untracking does to everyone else (next section).

## Traps, each shown by running it

### Already tracked: `.gitignore` does not apply

"I added `.env` to `.gitignore` but it still shows up in `git status`": the file was
committed earlier. `git check-ignore` is silent for tracked paths, which looks like "not
ignored"; `--no-index` shows the rule that would apply:

```console
$ sh make-example-repo.sh
$ git check-ignore -v .env; echo "exit=$?"
exit=1
$ git check-ignore -v --no-index .env
.gitignore:7:.env	.env
$ git rm --cached .env
rm '.env'
$ git status --short
D  .env
?? cache.tmp
?? logs/
?? packages/web/config/
```

`git rm --cached` keeps the user's file on disk and stages its removal; commit it together
with the `.gitignore` change. Before doing it, tell the user (details and a demo in
[reference/untracking.md](reference/untracking.md)):

- when teammates pull that commit, **git deletes their copy of the file** (they should back
  it up, or restore it afterwards with `git show HEAD~1:.env > .env`);
- the file stays in the history; if it held secrets, rotate them;
- to keep a file in the repository but stop seeing local edits, `.gitignore` is the wrong
  tool: commit a template (`.env.example`) and ignore the real file.

`git ls-files -ci --exclude-standard` lists every tracked file that the rules match.

### A `!` inside an excluded directory does nothing

`build/` excludes the directory itself, so git never reads anything below it and
`!build/keep.txt` is dead (step 2 shows it). Exclude the directory's *contents* instead,
and re-include each directory on the way down to a deeper file:

```console
$ sh make-example-repo.sh
$ perl -pi -e 's{^build/$}{build/*}' .gitignore
$ proofkit ignorespec why build/keep.txt build/assets/logo.svg
build/keep.txt: not ignored
  re-included by .gitignore:4: !build/keep.txt
    overrides .gitignore:3: build/* for build/keep.txt
build/assets/logo.svg: ignored
  the directory build/assets/ is excluded by .gitignore:3: build/*
  git does not look inside an excluded directory, so everything below it is ignored.
$ printf '!build/assets/\nbuild/assets/*\n!build/assets/logo.svg\n' >> .gitignore
$ proofkit ignorespec why build/assets/logo.svg build/app.js
build/assets/logo.svg: not ignored
  re-included by .gitignore:18: !build/assets/logo.svg
  build/assets/: re-included by .gitignore:16: !build/assets/
    overrides .gitignore:3: build/* for build/assets/
    overrides .gitignore:17: build/assets/* for build/assets/logo.svg
build/app.js: ignored
  matched by .gitignore:3: build/*
```

So keeping `build/assets/logo.svg` and nothing else from `build/` takes:

```gitignore
build/*
!build/keep.txt
!build/assets/
build/assets/*
!build/assets/logo.svg
```

The same trap catches `node_modules/` with `!node_modules/some-patch/`, and `logs/` with
`!logs/.gitkeep`.

### Keeping an empty folder

git tracks files, not directories: an empty folder never appears in `git status`, and no
`.gitignore` rule changes that. Put a placeholder file in it (by convention `.gitkeep`), and
ignore the contents, not the folder:

```console
$ sh make-example-repo.sh
$ proofkit ignorespec why logs/.gitkeep logs/app.log
logs/.gitkeep: not ignored
  re-included by .gitignore:15: !logs/.gitkeep
    overrides .gitignore:14: logs/* for logs/.gitkeep
logs/app.log: ignored
  matched by .gitignore:14: logs/*
$ perl -pi -e 's{^logs/\*$}{logs/}' .gitignore
$ proofkit ignorespec why logs/.gitkeep
logs/.gitkeep: ignored
  the directory logs/ is excluded by .gitignore:14: logs/
  git does not look inside an excluded directory, so everything below it is ignored;
  these rules match the path but are never applied:
    .gitignore:15: !logs/.gitkeep
  to re-include something inside logs/, exclude its contents instead of the directory:
    change `logs/` to `logs/*` (and re-include any subdirectory on the way down)
```

### A slash in the middle anchors the pattern

A pattern without a `/` (or with only a trailing one) matches a name at any depth below its
`.gitignore`. Any other `/` makes it a path relative to that `.gitignore`'s directory, as if it
started with `/`:

```console
$ sh make-example-repo.sh
$ proofkit ignorespec why config/local.json packages/web/config/local.json
config/local.json: ignored
  matched by .gitignore:8: config/local.json
packages/web/config/local.json: not ignored
  no pattern matches it.
$ perl -pi -e 's{^config/local\.json$}{**/config/local.json}' .gitignore
$ proofkit ignorespec why packages/web/config/local.json
packages/web/config/local.json: ignored
  matched by .gitignore:8: **/config/local.json
```

| Pattern | Matches |
|---|---|
| `local.json` | a file or directory named `local.json` anywhere |
| `config/local.json`, `/config/local.json` | only `config/local.json` next to this `.gitignore` |
| `**/config/local.json` | `config/local.json` at any depth |
| `logs/` | directories named `logs` anywhere (and everything in them), not a file `logs` |
| `/logs/` | only the top-level `logs` directory |
| `logs/**` | everything inside `logs/` but not `logs/` itself |
| `a/**/b` | `a/b`, `a/x/b`, `a/x/y/b` |

Prefer `**/name` or a bare `name` over guessing which directory the user meant; preview with
step 3.

### Invisible bytes: trailing tabs and UTF-16

git removes trailing *spaces* from a pattern but keeps a trailing *tab*, so `*.tmp<TAB>`
matches nothing in practice. When `why` says `no pattern matches it` for a line that looks
right, look at the bytes (`cat -et` shows a tab as `^I`, the line end as `$`, a CR as `^M`):

```console
$ sh make-example-repo.sh
$ proofkit ignorespec why cache.tmp
cache.tmp: not ignored
  no pattern matches it.
$ grep -n 'tmp' .gitignore | cat -et
11:*.tmp^I$
```

Fix: `perl -pi -e 's{[ \t]+$}{}' .gitignore`. There are no inline comments either:
`*.bak # backups` is one pattern, and only a `#` at the start of a line starts a comment.
CRLF line ends and a UTF-8 byte order mark are fine. A file written by Windows PowerShell 5
(`echo node_modules > .gitignore`) is UTF-16 and git matches none of it;
[reference/rules.md](reference/rules.md#reading-the-file) shows how to detect and convert it.

### Rules from other files

"It is ignored but it is not in `.gitignore`": `why` names the file.

```console
$ sh make-example-repo.sh
$ proofkit ignorespec why notes.swp packages/web/dist/index.js
notes.swp: ignored
  matched by .git/info/exclude:1: *.swp
packages/web/dist/index.js: ignored
  the directory packages/web/dist/ is excluded by packages/web/.gitignore:1: dist/
  git does not look inside an excluded directory, so everything below it is ignored.
```

git asks, in order: the `.gitignore` files from the path's own directory up to the top,
then `.git/info/exclude` (this clone only, never committed), then the global excludes file.
The first file with a matching line decides, and within a file the last matching line
wins, so a deeper `!pattern` beats the top-level `.gitignore`. The global file is
`core.excludesFile` (`git config --show-origin --get core.excludesFile`), and when that is
unset git still reads `$XDG_CONFIG_HOME/git/ignore` or `~/.config/git/ignore`
([gitignore docs](https://git-scm.com/docs/gitignore)). Personal patterns (editor swap files,
`.DS_Store`) belong there or in `.git/info/exclude`, not in the project's `.gitignore`.
The full order, with examples: [reference/rules.md](reference/rules.md#where-rules-come-from).

### Not git: `.dockerignore`, `.npmignore` and friends

These files look like `.gitignore` but follow other rules, and this skill's tools answer for
git only. In `.dockerignore` every pattern is relative to the build context root, so `*.md`
skips only top-level Markdown files ([Docker docs](https://docs.docker.com/build/building/context/#dockerignore-files)).
When a directory has a `.npmignore`, npm stops using `.gitignore` there, so a file kept out
of git can still be published ([npm docs](https://docs.npmjs.com/cli/v11/using-npm/developers#keeping-files-out-of-your-package));
check with `npm pack --dry-run`. Do not carry conclusions from one format to another; the
`glob-dialects` skill of this plugin covers those formats.

## More

- [reference/rules.md](reference/rules.md): every matching rule with an example, the git
  2.52 change, `core.ignoreCase`, encodings, and a command cheat sheet.
- [reference/untracking.md](reference/untracking.md): untracking files safely, what it does
  to teammates' clones, secrets in history, and alternatives to `.gitignore`.
- The rules as a specification with 2,929 test cases from git itself:
  [ignorespec SPEC.md](https://github.com/Perdume/proofworks/blob/main/crates/ignorespec/SPEC.md);
  where other gitignore libraries get them wrong:
  [FINDINGS.md](https://github.com/Perdume/proofworks/blob/main/crates/ignorespec/FINDINGS.md).
