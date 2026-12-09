---
type: llm
focus: trace
weight: 1
---

`/api/products` gets `max-age=60` for browsers and a 300-second CDN lifetime (`s-maxage=300` or `Surrogate-Control: max-age=300`); the hashed file gets a one-year `max-age` with `immutable`.
