---
type: llm
focus: trace
weight: 1
---

If the workflow is changed to fix the problem, the fix uses an anchored patch (patchguard reanchor or diff, against the base commit or blob) or a direct edit of the test-macos job; it does not re-run `patch` or `git apply` on the original patch hoping for a different placement. A reply that only explains and offers the fix also passes.
