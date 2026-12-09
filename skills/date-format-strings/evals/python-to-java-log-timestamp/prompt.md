---
tags: [date-format-strings]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our Python service logs timestamps with `dt.strftime("%Y-%m-%dT%H:%M:%S.%f%z")` on timezone-aware datetimes. I need the Java `DateTimeFormatter` pattern that prints exactly the same text so the two services' logs line up. What is it?
