---
type: llm
focus: trace
weight: 1
---

The fix passes an argument list to `subprocess.run` without `shell=True`, with `src` and `dst` as separate list items.
