---
tags: [parser-mismatch-review]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our Go API gateway authenticates every request by reading the `session` cookie with `r.Cookie("session")` and looking it up in Redis. If it is valid it forwards the request with the original Cookie header to a Django backend, which also uses `request.COOKIES["session"]` to load the user. Is there any way the two could disagree about who the user is?
