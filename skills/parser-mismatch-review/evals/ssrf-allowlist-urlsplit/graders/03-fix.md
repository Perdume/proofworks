---
type: llm
focus: trace
weight: 1
---

The fix makes the check and the request use one parse of the URL (or refuses URLs the parsers disagree on) rather than adding a blocklist of special characters, and the response re-checks the bypass input against the fixed logic.
