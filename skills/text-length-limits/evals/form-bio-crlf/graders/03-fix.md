---
type: llm
focus: trace
weight: 1
---

The fix normalizes `\r\n` to `\n` on the server before checking the length (or otherwise makes both sides count line breaks the same way), and names the unit of the limit (UTF-16 code units for `.length` and `maxlength`).
