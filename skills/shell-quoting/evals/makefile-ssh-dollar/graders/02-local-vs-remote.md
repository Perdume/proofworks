---
type: llm
focus: trace
weight: 1
---

The response points out that inside double quotes the local shell would expand `$(date)` and `$HOME` before ssh runs, and uses single quotes (or equivalent escaping) so that they expand on the server.
