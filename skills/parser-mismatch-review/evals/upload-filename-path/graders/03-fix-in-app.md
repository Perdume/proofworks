---
type: llm
focus: trace
weight: 1
---

The fix is in the application: it stops building the path from the client's filename (a server-generated name, or one sanitizing function applied where the file is written), rather than adding more patterns to the WAF.
