---
type: llm
focus: trace
weight: 1
---

The response shows at least one address that passes `includes("@corp.co.kr")` but is delivered to another domain (for example `x@corp.co.kr.evil.com` or `"x@corp.co.kr"@evil.com`), and replaces the substring test with a comparison of the whole domain.
