---
type: llm
focus: trace
weight: 1
---

The response says the browser submits each line break as CRLF (two characters) while `maxlength` and the counter count it as one, so the server's `.length` is larger by the number of line breaks.
