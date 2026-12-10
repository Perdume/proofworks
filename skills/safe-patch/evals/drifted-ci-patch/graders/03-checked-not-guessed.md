---
type: llm
focus: trace
weight: 1
---

Before writing to the workflow, the trace runs patchguard (check, apply or reanchor) or the `patch_apply` tool with a dry run, and the response tells the user that the patch's context matched several identical jobs and that a plain `git apply` would have changed test-windows instead of test-macos.
