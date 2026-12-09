---
type: llm
focus: trace
weight: 1
---

The fix sends `Cache-Control: no-cache` (or `max-age=0, must-revalidate`) with a validator for index.html, keeps a long `max-age` with `immutable` only for content-hashed files, and does not tell the user to use `no-store` for the hashed assets.
