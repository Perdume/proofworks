---
tags: [cron-schedules]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our nightly GitHub Actions workflow is supposed to run at 9 AM Seoul time on weekdays. It has `cron: '0 9 * * 1-5'` under `on.schedule` and people say it fires in the evening. Fix the schedule and tell me when the next three runs will be.
