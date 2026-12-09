---
type: llm
focus: trace
weight: 1
---

The fix ignores the contents rather than the directory, for example `dist/*` followed by `!dist/config.json`, and does not rely on `git add -f` as the only solution.
