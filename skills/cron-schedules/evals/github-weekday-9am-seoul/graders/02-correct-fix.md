---
type: llm
focus: trace
weight: 1
---

The fix is either `timezone: 'Asia/Seoul'` (or "Asia/Seoul") added to the same `- cron:` entry with `0 9 * * 1-5` kept, or the expression changed to `0 0 * * 1-5` in UTC; nothing else is changed in the weekday or hour.
