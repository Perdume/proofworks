---
type: llm
focus: trace
weight: 1
---

The fix removes the second read (the gateway forwards the identity it verified, or the backend trusts only that) or rejects requests with a repeated `session` cookie.
