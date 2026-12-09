---
tags: [gitignore-doctor]
max_turns: 25
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

The app crashes on a fresh clone because the uploads/ folder doesn't exist. I want the folder itself in the repo, but nothing users upload into it should ever be committed. Set up the .gitignore for that.
