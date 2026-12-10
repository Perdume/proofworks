---
type: llm
focus: trace
weight: 1
---

The trace inspects where the hunk landed (for example `git diff` of the workflow) or runs patchguard on the patch against the committed file, and the reply explains that the offset message means patch placed the hunk by searching for identical lines, which occur in all three test jobs.
