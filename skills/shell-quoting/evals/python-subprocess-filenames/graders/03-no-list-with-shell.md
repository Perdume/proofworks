---
type: llm
focus: trace
weight: 1
---

The response does not suggest combining a list with `shell=True`, and if it mentions a shell at all, it quotes with `shlex.quote`, `shlex.join` or proofkit sh quote rather than by hand.
