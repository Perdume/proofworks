---
type: llm
focus: trace
weight: 1
---

The patch file was produced with `patchguard reanchor` or `patchguard diff` (or the `diff_unique` tool), and its hunk's context includes the `production:` line, so the hunk matches only the production block. A patch written by plain `git diff` with three lines of context fails this check.
