---
tags: [gitignore-doctor]
max_turns: 25
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

My .gitignore has `dist/` and then `!dist/robots.txt` on the next line, but dist/robots.txt still never shows up in git status, so I can't commit it. The rest of dist/ should stay ignored. What's wrong? Fix the .gitignore.
