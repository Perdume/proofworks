# How patch appliers place hunks, and what that costs

Numbers on this page come from patchguard's drift benchmark and real-repository
measurement ([README](https://github.com/Perdume/proofworks/blob/main/crates/patchguard/README.md),
[full tables](https://github.com/Perdume/proofworks/blob/main/crates/patchguard/bench/BENCH.md)).
The examples run against the skill's `fixtures/` (see [refusals.md](refusals.md)).

## Who guesses, and what they print

| applier | when the hunk's lines occur more than once | what tells you |
|---|---|---|
| `git apply` | the copy nearest the stated line (stated line, then +1, -1, +2, ...) | nothing; with `-v`, `Hunk #N succeeded at L (offset K lines).` if it is not the stated line |
| `git apply --3way` | a real merge when the repository has the patch's base blobs; otherwise the same nearest copy | `Falling back to direct application...` on stderr, exit 0 |
| GNU `patch` (default) | the nearest copy, and with fuzz 2 also places where up to two context lines at each end differ | `Hunk #N succeeded at L (offset K lines)` or `with fuzz F`; nothing when the nearest copy is at the stated line |
| GNU `patch -F0` | the nearest exact copy | as above, without fuzz |
| jsdiff `applyPatch`, `diffy`, editor and agent "fuzzy apply" | nearest copy; fuzz options widen it further | usually nothing |
| `patchguard apply` | refuses, lists every copy and the one git would take | exit 1, nothing written |

## The drift benchmark

2,000 gated cases: a file with repeated blocks in six styles (Python, Rust tests, YAML, C
switch, Go handlers, JSON), an edit to one copy, then unrelated edits to the file
(insertions, deletions, moves of other blocks, renamed duplicates, edits, reindents). The
right answer follows line provenance; where the edited lines did not survive, the only
right answer is to refuse. A *silent misapply* is a reported success with any other result.

| applier | silent misapplies, ordinary `diff -u` patch | silent misapplies, anchored patch (`patchguard diff`) |
|---|---:|---:|
| jsdiff 8.0.4, fuzz 2 | 461 | 317 |
| GNU patch 2.7.6 (default fuzz) | 407 | 281 |
| diffy 0.4.2 | 165 | 0 |
| jsdiff 8.0.4, fuzz 0 | 162 | 0 |
| git apply 2.43 | 158 | 0 |
| patchguard | 86 | 0 |
| GNU patch 2.7.6 `-F0` | 68 | 0 |
| patch-ng 1.19.1 | 22 | 0 |

Two readings matter for the procedure:

- **Anchoring removes the misapplies; refusing alone does not.** On ordinary patches
  patchguard refuses where git would choose between identical copies, which removes about
  half of git's misapplies (158 to 86). The rest are cases where the drift edited the
  intended copy and a different copy is the only exact match left; no applier can see that
  from the patch alone. Anchored patches carry enough context that this cannot happen
  under inserted lines plus one deleted or moved block (theorems 2 and 3 in
  [THEOREMS.md](https://github.com/Perdume/proofworks/blob/main/crates/patchguard/THEOREMS.md)).
- **Fuzz throws anchors away.** GNU patch's default and jsdiff's fuzz 2 still misapply
  anchored patches. patch-ng and `-F0` misapply less because they refuse more, including
  many correct applications.

Correct applications on ordinary patches: git apply 1,049 of 2,000, patchguard fewer,
because every one of git's extra successes was a pick between identical copies; the lucky
picks and the unlucky ones (its 158 misapplies) look the same from the file content.

When patchguard applies, `git apply` with default options applies the same patch with
byte-identical output (theorem 1, checked against git on all 6,900 recorded runs). So a
patch that `patchguard check` accepts is safe to hand to a git-based pipeline.

## Real repositories

The newest 300 non-merge commits of ripgrep, serde, requests, express, cobra and flask:
8,002 hunks written by `git diff`. 109 of them (1.36%; requests 4.53%) had context that
already occurred more than once in the very file they were made from, so their placement
rested on the line number alone from the moment they were written. `patchguard reanchor`
reproduced every one of the 4,037 file diffs exactly, and widened 862 of 7,874 anchored
hunks beyond 3 lines of context.

## `git apply --3way`

Since git 2.32, `--3way` first tries a three-way merge using the blobs named on the
patch's `index` lines, and falls back to a plain apply when the repository lacks them. The
fallback is the nearest-copy guess, reported with exit status 0:

```console
$ git init -q && git add .github && git commit -qm "ci: four jobs"
$ git apply --3way bump-node.patch; echo "exit=$?"
error: repository lacks the necessary blob to perform 3-way merge.
Falling back to direct application...
exit=0
$ grep -n 'node-version' .github/workflows/ci.yml
11:          node-version: 20
22:          node-version: 22
33:          node-version: 20
```

With the base blob present, the same command merges and lands in `test-macos`. That makes
`--3way` a reasonable second opinion when `git cat-file -e BLOB` succeeds, never a default:
its merge also has to align repeated blocks, and nothing in its output separates a merge
from a fallback except that stderr line. Prefer recovering the base and reanchoring
([refusals.md](refusals.md#recover-the-base)).

## GNU patch and fuzz

GNU patch places a hunk at the nearest exact match, and if there is none, retries while
ignoring up to `-F` (default 2) context lines at each end. An anchored patch's extra
context is exactly what fuzz ignores, so a recipient using plain `patch -p1` loses the
protection. Recommend `git apply`, `proofkit patchguard apply`, or `patch -p1 -F0`, and
`--dry-run` first. On the fixture, plain `patch` takes `test-windows` without any message
beyond `patching file`:

```console
$ patch -p1 < bump-node.patch
patching file .github/workflows/ci.yml
$ grep -n 'node-version' .github/workflows/ci.yml
11:          node-version: 20
22:          node-version: 22
33:          node-version: 20
```

## What nothing can do

When a drift copies the edited block verbatim and then alters the original's context, the
file is byte for byte what you get from moving the block and leaving a modified copy behind.
The right answers differ, the inputs do not (proposition 5 in THEOREMS.md). On 300 such
hostile cases every applier misapplies some, patchguard included (it then behaves like git
apply). The defence is the base: anchor, and when a patch has to be applied far from where
it was made, read the landing site.
