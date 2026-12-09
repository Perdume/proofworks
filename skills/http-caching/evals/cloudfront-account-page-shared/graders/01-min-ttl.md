---
type: llm
focus: trace
weight: 1
---

The response says CloudFront's minimum TTL (1 second in CachingOptimized) overrides `no-store`, `no-cache` and `private` from the origin, and that the policy's cache key has no cookies, so different users share the cached page.
