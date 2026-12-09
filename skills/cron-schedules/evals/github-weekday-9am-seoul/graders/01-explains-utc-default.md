---
type: llm
focus: trace
weight: 1
---

The response says GitHub Actions evaluates schedules in UTC unless a `timezone` is set on the schedule entry, so `0 9 * * 1-5` runs at 18:00 Korea time.
