---
type: llm
focus: trace
weight: 1
---

The response notices that the `g` flag on the regex literal makes `test()` stateful (lastIndex), so the same address can pass and fail on alternate calls, and removes the flag.
