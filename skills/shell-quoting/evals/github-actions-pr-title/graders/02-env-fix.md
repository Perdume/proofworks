---
type: llm
focus: trace
weight: 1
---

The fixed step passes the title through `env:` (for example `TITLE: ${{ github.event.pull_request.title }}`) and uses `"$TITLE"` in the script, instead of escaping the expression.
