---
type: llm
focus: trace
weight: 1
---

The proposed fix moves the run out of the DST transition hours (for example 03:30 or 04:00 local, or a UTC schedule with `timeZone: Etc/UTC`) so that it runs exactly once every day.
