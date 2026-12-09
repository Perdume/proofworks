---
type: llm
focus: trace
weight: 1
---

The response explains that `.length` and `slice` work in UTF-16 code units, so `slice` can split a surrogate pair (the `�`) or an emoji sequence, and that emoji such as a ZWJ family take several units while a reader sees one character.
