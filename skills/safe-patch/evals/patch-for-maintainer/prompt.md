---
tags: [safe-patch]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I bumped the production health-check retries in deploy.yaml from 3 to 5 (not committed). The upstream project only takes patches by email, and their main branch has moved on a lot since this checkout. Make me a patch file I can send to the maintainer.
