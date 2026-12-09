---
type: llm
focus: trace
weight: 1
---

The response explains that Jest's matcher (picomatch) reads `[!_]` as a class containing `!` and `_` rather than a negated class, and that fast-glob behaves differently because it passes picomatch `posix: true`.
