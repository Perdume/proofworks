---
tags: [cron-schedules]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our Kubernetes CronJob has `schedule: "30 2 * * *"` and `timeZone: "America/New_York"`. A customer says the daily report was missing on one Sunday in March. Is that possible? The report has to go out every single day.
