---
tags: [glob-dialects]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

My .gitignore has `dist/` and on the next line `!dist/config.json`, but `git add dist/config.json` still says the path is ignored. Why doesn't the `!` line work, and how do I keep only that one file?
