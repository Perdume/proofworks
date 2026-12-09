---
type: llm
focus: trace
weight: 1
---

The new helper iterates grapheme clusters (`Intl.Segmenter` with granularity grapheme, or an equivalent library) and never cuts inside one, and it keeps the result plus the ellipsis within the limit.
