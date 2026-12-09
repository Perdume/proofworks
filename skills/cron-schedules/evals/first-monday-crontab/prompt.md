---
tags: [cron-schedules]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I put `0 8 1-7 * 1 /opt/report.sh` in my crontab so the report runs on the first Monday of every month. This week it ran almost every day. Why, and how do I fix it?
