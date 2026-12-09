---
name: safe-patch
description: Applies unified diffs and .patch files only where every hunk matches exactly one place, and writes patches that cannot land on the wrong copy of a repeated block, by running patchguard instead of trusting git apply, GNU patch or a fuzzy apply. Use when asked to apply a patch or diff from a file, a pull request, an issue, an email or another AI ("apply this patch", "git apply this diff", "patch -p1"), when git apply or patch says "succeeded at ... (offset N lines)" or "with fuzz", when a patch "applied cleanly" but changed the wrong function, job or test, or when making a .patch or diff to send to someone else. Also for Korean requests such as 패치 적용해 줘, diff 적용, 패치 파일 만들어 줘.
---

# Safe patch

A hunk says "these lines, around line N". Once the file has changed since the patch was
made, `git apply`, GNU `patch` and the "fuzzy apply" of editors and agents look for those
lines near N and take the nearest match. In a file with repeated blocks (CI jobs, test
cases, per-environment config, switch arms, handlers) the nearest match can be another
copy, and the tool still reports success. On patchguard's drift benchmark that happened
silently to 7.9% of ordinary patches with `git apply` and 20.4% with GNU `patch`; in the
last 300 commits of six popular repositories, 1.36% of the hunks `git diff` wrote could
already match more than one place in their own file
([numbers and method](reference/appliers.md)).

**Never place a hunk by guessing.** Do not apply with fuzz (`patch` without `-F0`), do not
accept a `git apply` or `patch` "offset" without checking where it landed, do not move a
hunk by hand to "the obviously right place", and do not edit `@@` numbers to make a patch
apply. Never tell the user a patch is applied without saying where each hunk landed.

## Tools, in order of preference

1. **MCP tools `patch_apply` and `diff_unique`** of the proofkit server (`proofkit mcp`; the
   plugin registers it), if connected. `patch_apply` takes `patch` (the diff text), `root`,
   `strip` and `dry_run`; call it with `dry_run: true` first. Its result gives, per hunk,
   `status`, the `line` where an applied hunk matched, `candidates` and `git_would_pick` for
   an ambiguous one, `closest` for one not found, and `next_steps`. `diff_unique` takes
   `new_content` with `path` (a file under `root`) or `old_content`, plus `label` and
   `context`, and returns an anchored diff. There is no MCP tool for `reanchor`: use the CLI.
2. **`proofkit patchguard`** (same engine, on the command line; the standalone `patchguard`
   binary behaves the same). If `proofkit` is not on `PATH` and `cargo` is, install it (one
   binary with every tool of this workspace, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   | command | does |
   |---|---|
   | `proofkit patchguard check [-p N] [--root DIR] [--json] PATCH...` | reports every hunk's verdict, writes nothing |
   | `proofkit patchguard apply [-p N] [--root DIR] [--json] PATCH...` | applies only if every hunk of every file of every PATCH matches exactly one place; otherwise writes nothing |
   | `proofkit patchguard reanchor [-p N] [--root BASE] PATCH` | rewrites a patch, against the files it was made from, so each hunk can only match one place |
   | `proofkit patchguard diff [-U N] [--label-old L] [--label-new L] OLD NEW` | writes such a patch from two files |

   Exit status: 0 applied (or would apply), 1 refused and nothing written, 2 usage, parse
   or I/O error. `-p` defaults to 1 (`a/` and `b/` prefixes); `--root` is the directory the
   paths are relative to. Paths that are absolute or contain `..` are refused.
3. **Neither is available**: say plainly that the placement is unverified. For each hunk,
   count how often its old side (the context and `-` lines, as one block) occurs in the
   target file; one line occurring once is not enough. If the block occurs more than once,
   show the user the copies and ask which one is meant. `git apply --check -v` lists hunks
   that moved (`Hunk #N succeeded at L (offset ...)`); treat those as unverified too. After
   applying, show `git diff` and name the enclosing block of every change.

## Procedure

### 1. Get the patch byte for byte

- A file: use it as it is.
- A GitHub pull request: `gh pr diff 123 > pr.patch`, or download
  `https://github.com/OWNER/REPO/pull/123.diff`. A GitLab merge request:
  `.../-/merge_requests/123.diff`. Not the rendered page: it loses tabs and trailing spaces.
- An email: the raw message or `git format-patch` output; the mail header is skipped.
- Pasted in the conversation: write it with a quoted heredoc, so `$`, backticks and
  backslashes stay literal, and do not retype, reflow or trim it:

  ```sh
  cat > change.patch <<'PATCH'
  ...the diff exactly as given...
  PATCH
  ```

If the change exists as commits you can fetch (a branch, a PR in a repository you have),
`git cherry-pick` or `git merge` uses the real base and is the better tool; review the result
with `git diff`. The rest of this skill is for diffs that arrive as text.

### 2. Check it, writing nothing

The fixture is a CI workflow with three identical test jobs. `bump-node.patch` was made
when the file had only `test-linux` and `test-macos`, to move macOS to Node 22; since then
someone added `test-windows` between them.

```console
$ proofkit patchguard check bump-node.patch; echo "exit=$?"
patchguard: refused .github/workflows/ci.yml: hunk 1 (@@ -19,7 +19,7 @@, patch line 5): context matches 3 places (lines 8, 19, 30).
  git apply would have used line 19 without a warning.
  Regenerate the patch with `patchguard diff`, or run `patchguard reanchor` on the files it was made from.
patchguard: 1 of 1 hunks refused; nothing was written.
exit=1
$ grep -nE '^  [a-z-]+:$|node-version' .github/workflows/ci.yml
5:  test-linux:
11:          node-version: 20
16:  test-windows:
22:          node-version: 20
27:  test-macos:
33:          node-version: 20
38:  publish:
```

The hunk's seven lines occur in all three jobs, so its line number is the only thing
pointing at a job, and line 19 is now inside `test-windows`. This is what `git apply` does
with the same patch, without a word of warning (GNU `patch` 2.7.6 does the same and prints
only `patching file`):

```console
$ git apply -v bump-node.patch
Checking patch .github/workflows/ci.yml...
Applied patch .github/workflows/ci.yml cleanly.
$ grep -nE '^  [a-z-]+:$|node-version' .github/workflows/ci.yml
5:  test-linux:
11:          node-version: 20
16:  test-windows:
22:          node-version: 22
27:  test-macos:
33:          node-version: 20
38:  publish:
```

`--json` gives the same verdicts for a program: `candidates` (start lines of every match),
`git_would_pick`, or for a hunk whose context is gone, `closest` (line, matching lines, first
differing line of the hunk). Every key is listed in [reference/refusals.md](reference/refusals.md).

### 3. Anchor it on the files it was made from

`proofkit patchguard reanchor` replays the patch on the files it was made from and widens each
hunk's context until it occurs exactly once there. An anchored patch lands in the right
place or is refused, under any number of inserted lines plus one deleted or moved block
([theorems](https://github.com/Perdume/proofworks/blob/main/crates/patchguard/THEOREMS.md)).
It trusts the patch's line numbers, so `--root` must hold exactly the files the patch was
made from. A git patch names them: the first hash on each `index` line is the old file's
blob, and `git hash-object` of the right base file starts with it. Here `base/` holds the
file as it was when the patch was made, and the current file is not it:

```console
$ grep '^index ' bump-node.patch
index dd289d3..6bc66cf 100644
$ git hash-object base/.github/workflows/ci.yml .github/workflows/ci.yml
dd289d366cf95010d87201e1504e12e63d0c6474
58167351f524a2e03d30cd03e71a510575793222
$ proofkit patchguard reanchor --root base bump-node.patch > anchored.patch
patchguard: re-anchored 1 hunks into 1; 1 needed more than 3 lines of context.
$ cat anchored.patch
diff --git a/.github/workflows/ci.yml b/.github/workflows/ci.yml
index dd289d3..6bc66cf 100644
--- a/.github/workflows/ci.yml
+++ b/.github/workflows/ci.yml
@@ -17,11 +17,11 @@
     runs-on: macos-latest
     steps:
       - uses: actions/checkout@v4
       - uses: actions/setup-node@v4
         with:
-          node-version: 20
+          node-version: 22
           cache: npm
       - run: npm ci
       - run: npm test
 
   publish:
$ proofkit patchguard apply anchored.patch
patchguard: applied 1 hunks to 1 files; every hunk matched exactly one place.
$ grep -n 'node-version' .github/workflows/ci.yml
11:          node-version: 20
22:          node-version: 20
33:          node-version: 22
```

Where the base comes from, best first: the commit the patch was made from (a PR's
merge-base: `git worktree add --detach ../base "$(git merge-base HEAD origin/their-branch)"`;
a `base-commit:` line in a `git format-patch` mail), the blobs named on a git patch's
`index` lines (`git cat-file -p dd289d3`, when the repository has them), or the release
tarball a vendor patch targets. Recipes for each are in
[reference/refusals.md](reference/refusals.md#recover-the-base).

**When the base is at hand, anchor first even if `check` passed.** A unique match on an
ordinary patch is necessary, not sufficient: when drift edited the intended copy, another
copy can be the only match left. On the drift benchmark that left 86 of 2,000 ordinary
patches wrong under patchguard (158 under git apply) and 0 of the anchored ones.

### 4. When there is no base

Decide which copy is meant from evidence, and say what the evidence was: the text after the
second `@@` (git's function context, e.g. `@@ -19,7 +19,7 @@ jobs:` names only the YAML key
here), the patch's description or commit message, an identifier in a `+` line. If nothing
decides it, show the user each candidate (job, function or test name and line) and ask;
do not pick the one git would have picked. Then make the change at that exact place with a
normal edit, and if a patch file is needed, write it with `proofkit patchguard diff` (below).

For a hunk that is `not found`, the context no longer exists: the change may already be in
the file, the patch may have lost whitespace in transit, or the code moved on. Diagnose
before doing anything else: [reference/refusals.md](reference/refusals.md#not-found).

### 5. Report

Say which patch was applied to which files, where each hunk landed (file, line, enclosing
job or function: `git diff` shows it), and anything refused with its candidates. When a
patch was refused and you did not resolve it, say that nothing was written.

## Making a patch for someone else

A patch you send will be applied to a tree that has moved on. Anchor every hunk so it can
only land where you meant it. From a git working tree, compare against a clean checkout of
the base (`git add -N new-file` first, so untracked files are included):

```console
$ git init -q && git add .github && git commit -qm "ci: four jobs"
$ sed -i '33s/20/22/' .github/workflows/ci.yml
$ git worktree add -q --detach ../base HEAD
$ git diff | proofkit patchguard reanchor -q --root ../base > macos-node22.patch; echo "exit=$?"
exit=0
$ git worktree remove ../base
$ head -6 macos-node22.patch
diff --git a/.github/workflows/ci.yml b/.github/workflows/ci.yml
index 5816735..4fb4f88 100644
--- a/.github/workflows/ci.yml
+++ b/.github/workflows/ci.yml
@@ -28,11 +28,11 @@
     runs-on: macos-latest
```

A `note: ... anchored only above the change` from `reanchor` or `diff` means everything
after the change also occurs earlier in the file, so that hunk is protected on one side
only; say so if the recipient's tree may have changed near the end of that file.

For two loose files, `proofkit patchguard diff --label-old a/f.py --label-new b/f.py old.py new.py >
f.patch` (exit status 1 means "there are differences", as with `diff`). The result is an
ordinary unified diff: `git apply`, `git am` and `patch` read it, and `patchguard apply`
checks it. Tell the recipient to apply it with `git apply` or `proofkit patchguard apply`, or
`patch -F0`: fuzz throws the anchors away ([why](reference/appliers.md#gnu-patch-and-fuzz)).

`reanchor` keeps the `diff --git` and `index` lines but drops a mail header; to send it with
`git send-email`, put the anchored diff under the original message's headers.

## Traps

- **`reanchor` against the wrong files anchors the wrong copy.** It keeps whatever sits at
  the hunk's stated line. Run against the current tree instead of the base, the patch
  above gets pinned to `test-windows`, and every applier then agrees on the wrong job:

  ```console
  $ proofkit patchguard reanchor -q bump-node.patch | sed -n '5,6p'
  @@ -17,11 +17,11 @@
       runs-on: windows-latest
  ```

  Check the base with `git hash-object` (step 3) before you reanchor.
- **"Applied cleanly" says nothing about where.** git and GNU patch print the same success
  line whether they used the stated line or the nearest copy (step 2). An offset message
  (`Hunk #1 succeeded at 30 (offset 11 lines)`) is the only hint, and git prints it only
  with `-v`.
- **`git apply --3way` is not a safety net.** With the patch's base blobs in the repository
  it merges (and lands correctly here); without them it prints "Falling back to direct
  application..." and takes the nearest copy, exit 0. See
  [reference/appliers.md](reference/appliers.md#git-apply---3way).
- **AI-written patches** often have wrong `@@` line numbers and sometimes wrong line counts.
  A wrong line number is harmless when the context is unique (patchguard searches the
  whole file) and decisive when it is not; a wrong count makes the patch unparseable
  (`corrupt patch`). Do not repair counts by hand: make the intended edit and write a fresh
  patch with `proofkit patchguard diff`.
- **Patch series**: name all files in one `proofkit patchguard apply 0001.patch 0002.patch ...`;
  later patches see the earlier ones, and nothing is written unless all apply.
- **Whitespace and line endings**: a patch copied from a web page or chat loses trailing
  spaces and `\r`; context lines then stop matching and every applier refuses, correctly.
  Fetch the raw patch rather than loosening the match (`--ignore-whitespace` makes more
  places match, not fewer).
