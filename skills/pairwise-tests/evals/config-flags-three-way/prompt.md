---
tags: [pairwise-tests]
max_turns: 25
timeout_seconds: 900
allowed_tools: [Read, Glob, Grep, Skill, Bash, Write, Edit]
---

I need a Go table-driven test for our service's startup config. Options: driver (postgres, mysql, sqlite), pool size (off, 5, 50), TLS (off, on, verify-full), cache (none, memory, redis), log level (error, info, debug), metrics (off, on), locale (en, ko). sqlite never uses TLS or a pool. Last quarter we had two outages that only happened with a specific driver + pool + TLS combination, so I'm nervous about those three together. Write config_matrix_test.go with the cases; keep the suite small.
