---
type: llm
focus: trace
weight: 1
---

The response explains that `logging` formats `datefmt` with `time.strftime` (the C library's strftime), which has no `%f`, and gives a working fix such as `%(msecs)03d` in the format string with `%f` removed from `datefmt`.
