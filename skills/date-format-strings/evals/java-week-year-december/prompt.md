---
tags: [date-format-strings]
max_turns: 20
timeout_seconds: 600
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

Invoices for work done on 29 December 2025 went out dated 2026-12-29. The date comes from `DateTimeFormatter.ofPattern("YYYY-MM-dd")` in our Java billing service. Everything looked fine all year. What is going on, which other days are affected, and what is the fix?
