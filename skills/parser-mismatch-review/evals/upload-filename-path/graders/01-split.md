---
type: llm
focus: trace
weight: 1
---

The response says that Go's `mime/multipart` reduces a filename such as `../../etc/cron.d/x` to its last component (`x`) while Starlette passes the full path to the application, so the WAF checks a different filename than the one the app writes.
