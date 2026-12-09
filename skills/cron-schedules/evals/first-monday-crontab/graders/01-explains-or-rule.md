---
type: llm
focus: trace
weight: 1
---

The response explains that when both the day-of-month and day-of-week fields are restricted, cron runs the job on days matching either field (OR), so `1-7` and `1` give days 1-7 plus every Monday.
