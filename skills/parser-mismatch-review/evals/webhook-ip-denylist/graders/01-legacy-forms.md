---
type: llm
focus: trace
weight: 1
---

The response names at least one IPv4 spelling (such as `0177.0.0.1`, `2130706433`, `127.1` or `0x7f.1`) that `ipaddress` rejects and that `getaddrinfo` (so `requests`) dials as `127.0.0.1`, and says this makes `is_internal` return False.
