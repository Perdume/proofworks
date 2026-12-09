# Reading and resolving patchguard refusals

Every example here runs against the skill's `fixtures/`: a CI workflow whose jobs
`test-linux`, `test-windows` and `test-macos` are identical apart from their names,
`bump-node.patch` (made when only `test-linux` and `test-macos` existed, to move macOS to
Node 22), and `base/`, the workflow as it was then.

## The report

`proofkit patchguard check` and `apply` print one line per refused hunk on stderr, then a summary.
With `--json` they print one object on stdout instead:

| key | meaning |
|---|---|
| `ok` | every hunk of every file matched exactly one place |
| `written` | files were changed (`false` with `check` or on any refusal) |
| `hunks`, `refused` | number of hunks in all patches, and how many were refused |
| `files[].file` | path, after `-p` stripping, relative to `--root` |
| `files[].status` | `ok` or `refused` |
| `files[].hunks[]` | refused hunks only: `hunk` (1-based), `header` (`@@ ... @@`), `patch_line` (line of the header in the patch file), `status` |
| `status: "ambiguous"` | `candidates`: start line of every place the hunk matches; `git_would_pick`: the one `git apply` would silently use |
| `status: "not_found"` | `closest`, when some place matches partly: `line`, `matching` (lines of the hunk that match there), `first_difference` (1-based line of the hunk's old side that differs) |

```console
$ proofkit patchguard check --json bump-node.patch
{"ok":false,"files":[{"file":".github/workflows/ci.yml","status":"refused","hunks":[{"hunk":1,"header":"@@ -19,7 +19,7 @@","patch_line":5,"status":"ambiguous","candidates":[8,19,30],"git_would_pick":19}]}],"hunks":1,"refused":1,"written":false}
```

A file that patchguard cannot read, a patch that does not parse, or a path outside the
tree is an error (exit 2), not a refusal.

## Ambiguous

The hunk's lines (context and `-` lines) occur at every listed line. Only the base the
patch was made from can say which copy was meant: recover it, check it, reanchor.

### Recover the base

**The commit the patch was made from.** For a branch or pull request, that is the
merge-base with your branch; `git format-patch --base` mails carry a `base-commit:` line.
Check it out next to the working tree, without touching it:

```sh
git worktree add --detach ../base "$(git merge-base HEAD origin/their-branch)"
proofkit patchguard reanchor --root ../base change.patch > anchored.patch
git worktree remove ../base
```

**The blobs on the `index` lines**, when the repository has them (it usually does when the
patch was made from an older commit of the same project). This works file by file, for
patches with any number of files. New files (`index 0000000..`) need no base. In this
example the history has the two-job workflow and then the commit that added Windows:

```console
$ mv .github/workflows/ci.yml current.yml && cp base/.github/workflows/ci.yml .github/workflows/
$ git init -q && git add .github && git commit -qm "ci: Linux and macOS"
$ mv current.yml .github/workflows/ci.yml && git commit -qam "ci: add Windows"
$ awk '/^diff --git /{path=substr($3, 3)} /^index /{split($2, b, "\\.\\."); if (b[1] !~ /^0+$/) print b[1], path}' bump-node.patch | \
  while read -r blob path; do \
    mkdir -p "../base/$(dirname "$path")" && git cat-file -p "$blob" > "../base/$path" || echo "missing blob $blob for $path"; \
  done
$ proofkit patchguard reanchor -q --root ../base bump-node.patch | proofkit patchguard apply
patchguard: applied 1 hunks to 1 files; every hunk matched exactly one place.
$ git diff --stat
 .github/workflows/ci.yml | 2 +-
 1 file changed, 1 insertion(+), 1 deletion(-)
$ git diff -U0 | grep '^@@'
@@ -33 +33 @@ jobs:
```

The awk line reads `a/` paths (`-p1`) without spaces; for anything else, read the
`diff --git` and `index` lines and run `git cat-file -p BLOB > base/PATH` by hand. A
`missing blob` line means the repository does not have that version: fetch the branch the
patch came from, or ask for the base.

**A release or vendor patch** (Debian, Yocto, a `patches/` directory): the base is the
upstream release the patch series names. Unpack that tarball and pass its directory as
`--root`, with the patch's `-p` level.

**Check the base before reanchoring.** `git hash-object FILE` must start with the old
hash on the patch's `index` line. A patch without `index` lines (`diff -u`) has nothing to
check against; then the base is only as good as its source.

### No base

Decide the copy from evidence, and tell the user which evidence: the text after the second
`@@` (git's function context), the commit message or PR description, names in `+` lines.
If nothing decides it, list the candidates with their enclosing job, function or test and
ask. Then make the edit at the chosen place and, if a patch file is needed, write it with
`proofkit patchguard diff` so the next person does not face the same question.

## Not found

No place in the file has the hunk's old lines. `closest` points at the best partial match.
Find out why before changing anything:

1. **Already applied?** `git apply -R --check PATCH` exits 0 when the patch's new side is
   what the file has now. Here the anchored patch was applied, and checking it again
   reports a near miss whose first difference is the `-` line:

   ```console
   $ proofkit patchguard reanchor -q --root base bump-node.patch > anchored.patch && proofkit patchguard apply -q anchored.patch
   $ proofkit patchguard check anchored.patch; echo "exit=$?"
   patchguard: refused .github/workflows/ci.yml: hunk 1 (@@ -17,11 +17,11 @@, patch line 5): context not found. Closest: line 28 (10 lines match, first difference at preimage line 6).
   patchguard: 1 of 1 hunks refused; nothing was written.
   exit=1
   $ git apply -R --check anchored.patch; echo "exit=$?"
   exit=0
   ```

2. **Damaged in transit?** Compare the hunk's lines with the file at `closest.line` with
   `cat -A` (shows tabs as `^I`, carriage returns as `^M`, line ends as `$`). Lost trailing
   spaces, tabs turned into spaces and dropped `\r` (files with CRLF line endings) all come
   from copying a patch out of a web page, chat or mail client. Fetch the raw patch again;
   do not loosen the match.
3. **The code moved on.** The lines the patch expects were edited since. Read the patch's
   intent, make the equivalent change to the current code by hand, and if a patch file is
   needed, write a new one with `proofkit patchguard diff`. Do not reach for fuzz: fuzz is exactly
   "apply where it almost matches".

## Moved (reanchor only)

`reanchor` requires each hunk to match at the line its header states, because that is what
"the files it was made from" means:

```console
$ sed 's/^@@ -19,7 +19,7 @@/@@ -20,7 +20,7 @@/' bump-node.patch > shifted.patch
$ proofkit patchguard reanchor --root base shifted.patch; echo "exit=$?"
patchguard: cannot re-anchor .github/workflows/ci.yml: hunk 1 (@@ -20,7 +20,7 @@, patch line 5): does not match at its stated line; it matches at line(s) 8, 19. The file changed since the patch was made.
patchguard: nothing written; the patch does not match the files it claims to be made from.
exit=1
```

Either `--root` is not the base, or the header numbers are wrong (common in hand- or
AI-written patches). Find the real base; if there is none, the patch's line numbers carry
no information and the copy has to be decided as in [No base](#no-base).

## Will not parse

`corrupt patch at line N`, `patch ends inside a hunk` and similar mean the hunk's line
counts in `@@ -a,b +c,d @@` disagree with its lines, a line lost its leading space,
`+`, `-` or `\`, or the text was rewrapped. Every applier rejects such a patch (git says
`corrupt patch`). Get the original again; if it was written by hand or by a model, make the
intended edit directly and produce a fresh patch with `proofkit patchguard diff`. Do not adjust the
counts until it parses: a parseable wrong patch is worse than an unparseable one.

## Options

- `-p N`: path components to strip, default 1 (`a/`, `b/`). A plain `diff -u old new`
  without prefixes needs `-p0`.
- `--root DIR`: apply relative to `DIR` instead of the current directory.
- `--unidiff-zero`: accept hunks without context (`diff -U0`), as `git apply` does with the
  same flag. Without context a hunk can only be placed by its line number, so these are
  refused far more often; ask for a patch with context instead when you can.
- Several patch files in one command apply in order to the result of the previous ones,
  all or nothing.
- Binary patches (`GIT binary patch`) are not supported: patchguard exits 2.
