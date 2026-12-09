---
type: llm
focus: trace
weight: 1
---

The response explains that `.dockerignore` patterns are matched from the root of the build context, so `node_modules`, `*.log` and `coverage` exclude only root-level entries, and contrasts this with `.gitignore`, where a pattern without a slash matches at any depth.
