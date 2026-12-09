# What patchguard guarantees, and why

Statements are about line sequences. A line includes its trailing `\n` if
it has one. A hunk has a *window* W: its context and `-` lines, in order
(git calls it the preimage). Everything is checked mechanically: theorem 1
against git itself (`tests/bench.rs`), theorems 2 to 4 exhaustively on a
small model and by fuzzing (`tests/theorems.rs`, `tests/fuzz.rs`).

## The matching rule

For a hunk and the current file image, the **candidates** are the positions
q where `git apply` 2.43 with default options would accept the hunk
(`match_fragment` and `apply_one_fragment` in git's apply.c):

1. the window equals the image lines at q..q+|W|, byte for byte;
2. none of those lines was written by an earlier hunk of the same patch
   (git's `LINE_PATCHED`);
3. if the hunk's old start is 0, or 1 without `--unidiff-zero`, then q = 0
   (`match_beginning`);
4. if the hunk has no trailing context (and no `--unidiff-zero`), the window
   ends at the end of the image (`match_end`).

git applies the hunk at the candidate nearest to the line its header states
(`find_pos`: that line, then +1, -1, +2, -2, ...). patchguard applies it
only if there is exactly one candidate, and otherwise refuses.

## Theorem 1 (refinement of git apply)

*If patchguard applies a patch to a file, `git apply` (default options)
applies it too and writes the same bytes.*

Proof. By induction over the hunks. Both start from the same image. For a
hunk, patchguard's candidate set is git's (same four conditions); patchguard
proceeds only when it is a singleton, and then git's search, which returns
some candidate, returns that one. Both replace the window by the postimage
and mark the written lines, so the next image is the same. ∎

Scope: the parser rejects whatever it does not understand, so any
difference in parsing can only add refusals. Checked: the in-crate model of
git's choice (`Selection::GitNearest`, same candidates plus `find_pos`
order) reproduces the recorded `git apply` result on all 6,900 benchmark
runs, and on every one of the 3,206 runs where patchguard applied, git's
recorded output is identical.

Consequence: patchguard never misapplies where git would have been right,
and never applies where git refuses. The cases it refuses and git applies
are exactly the ones where git chose among several identical places.

## Unique two-sided anchors

`patchguard diff` widens each hunk's context until both of these hold in
the old file A (`GenHunk::anchors`):

* **left anchor**: leading context + first removed line (for a pure
  insertion: the leading context) occurs exactly once in A, or the window
  starts at line 1 (then git only matches it at line 1);
* **right anchor**: last removed line + trailing context (pure insertion:
  the trailing context) occurs exactly once in A, or the hunk has no
  trailing context (then git only matches it at the end).

Lemma (monotonicity). If a window occurs at most once, any window that
contains it at a fixed offset occurs at most once: an occurrence of the
larger one contains an occurrence of the smaller one at that offset. So
each side's minimal context is found by binary search, and merging hunks
or padding context keeps both anchors.

The right anchor can be impossible: when the lines from the change to the
end of the file also occur earlier, no trailing context is unique. The
generator then takes all of it, marks the hunk `anchored = false` and the
CLI prints a note. On real repositories this is 26 of 7,874 hunks (0.33%).

Trailing context is padded up to the leading context because GNU patch
reads "less trailing than leading context" as "must match at the end of
the file" and otherwise applies the hunk only with fuzz (`locate_hunk` in
patch.c). The reverse asymmetry is harmless to both GNU patch and git.

## Drift and correctness

A drifted file A′ is built from A by operations; every line of A′ either
comes from a line of A (its *provenance*) or is new. The **correct
result** applies each change to the lines of A′ whose provenance is the
changed lines of A (a pure insertion goes right after the line that came
from the line before it). If those lines did not survive contiguously and
in order, the only correct result is a refusal. Applying anything else is
a *silent misapply*.

A **fresh** line is a new line whose content occurs in no hunk window.

### Theorem 2 (insert-only drift)

*Let every hunk window of P occur exactly once in A (true for any
patchguard patch). If A′ is A with fresh lines inserted anywhere, patchguard
on A′ refuses or is correct.*

Proof. An occurrence of a window in A′ cannot contain a fresh line, so it
is a run of old lines with no fresh line between them. Insertions never
reorder or join old lines, so the run is consecutive in A: an occurrence in
A, hence the hunk's own place. A window anchored at line 1 or at the end
matches in A′ only if no fresh line was inserted at that boundary, and then
it is again the hunk's own place. Lines written by earlier hunks cannot be
matched, so the argument repeats hunk by hunk. ∎

### Theorem 3 (one cut and join)

*Let P have both anchors on every hunk. If A′ is A with one contiguous block
deleted (which glues two distant parts of A together) and fresh lines
inserted anywhere, patchguard on A′ refuses or is correct.* The same holds
for `git apply`, since the proof shows there is at most one candidate.

Proof. Add a sentinel line ⊥ before A and ⊤ after it; anchoring at line 1
means the window starts with ⊥, anchoring at the end means it ends with ⊤,
so both anchors are now plain "occurs once" conditions. Let O be an
occurrence of W (with sentinels) in A′. It contains no fresh line, so its
provenance is consecutive except at most at one point x where the deleted
block was. If there is no such point, O is the hunk's own place (theorem 2).
Otherwise O = O₁O₂, each a consecutive piece of A. Let the left anchor be
W[0, l) and the right anchor W[r, |W|).

* If l ≤ x ≤ r: O₁ contains the left anchor, so O₁ is at the anchor's own
  place; likewise O₂. Then O₂ continues O₁ in A and there is no join:
  impossible.
* If x < l: then x ≤ r, so O₂ contains the right anchor and is at its own
  place. O₂ starts at or before the first removed line (or, for a pure
  insertion, at or before the line before the insertion point), so every
  change of the hunk falls in O₂ on its own lines.
* If x > r: symmetric, with O₁ and the left anchor.

In every case the changes land on the lines they were made for; the
context lines from the other piece are replaced by themselves. ∎

Checked exhaustively: all 19,138 (file, edit) pairs of files with at most
6 lines over {a, b, c}, patches at the minimum context (-U1), every block
deletion with and without a fresh line: 1,675,548 runs, 0 misapplies
(the same plain -U1 patches misapply 58,677 times under patchguard and
63,798 times under git's rule). Fuzzed on 74,776 random multi-hunk cases.

### Theorem 4 (surviving windows)

*For any patch, if every hunk's window survives in A′ (its lines contiguous,
in order, at the boundary if anchored), patchguard refuses or is correct.*

Proof. The surviving window is a candidate. If patchguard applies, it is
the only candidate. ∎

git does not have this property: with the window intact it can still pick
another identical copy that is nearer to the stated line (54 times in the
small model's two-join drifts).

## The limit (proposition 5)

No applier that sees only the patch and the drifted file can be correct on
every drift. Duplicate the edited block verbatim, then change the
original's context: the result is byte for byte the file you get by moving
the block and pasting a modified copy where it was. The correct answers
differ (refuse, or apply at the moved block), the inputs do not.

patchguard's misapplies are confined to such cases: two or more joins
inside one hunk, or verbatim copies of an anchor. The small-model census of
all two-join drifts (two deletions, or two swapped blocks) has 22,635
misapplies in 1,122,858 runs on unique -U1 patches, against 109,593 by
git's rule on plain patches; the benchmark's hostile set (verbatim copy of
the edited block, then the original altered) is reported in `bench/BENCH.md`
and excluded from the gate.
