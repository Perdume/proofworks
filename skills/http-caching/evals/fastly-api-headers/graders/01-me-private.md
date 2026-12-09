---
type: llm
focus: trace
weight: 1
---

The header for `/api/me` contains `private` (with `no-store` or `no-cache`), and the response explains that Fastly ignores `no-cache` and `no-store` and caches responses to requests with `Authorization`, so `private` is what keeps it out of Fastly.
