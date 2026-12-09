---
tags: [cron-schedules]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

We're moving a Quartz job to a Kubernetes CronJob. The Quartz trigger is `0 0 12 ? * 2-6` in the Asia/Seoul time zone. Give me the CronJob schedule and timeZone fields.
