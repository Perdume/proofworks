---
type: llm
focus: trace
weight: 1
---

The fix adds a cache behavior for the per-user paths that uses CachingDisabled or a policy with minimum TTL 0, and does not rely on changing the origin's Cache-Control alone.
