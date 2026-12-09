---
tags: [shell-quoting]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Our deploy script has to add the line `10.0.0.5 db  # it's the primary` to /etc/hosts on web1. I wrote `ssh web1 "sudo echo '10.0.0.5 db  # it's the primary' >> /etc/hosts"` and it fails, and when I fiddle with the quotes it either says permission denied or writes only part of the line. Give me a command that works.
